// 照抄原版 26.3 net/minecraft/world/entity/LivingEntity.java（aiStep、travel 的次序）、Entity.java（moveRelative、move），
// net/minecraft/world/entity/ai/navigation/{PathNavigation,WaterBoundPathNavigation}.java、ai/behavior/BehaviorUtils.java
// 改动：写成 `GoalCtx`、`Mobs` 的方法；路点一刻最多过一个，不抄近路（`shouldTargetNextNodeInDirection`）

//! 水里游的、自己写怎么动的（openspec 变更 vanilla-extra-water-mobs，design.md D1、D2）。

use super::Flags;
use super::ctx::{Dyn, EntityRef, GoalCtx};
use crate::Aabb;
use crate::fluid;
use crate::level::View;
use crate::mob::types::{self, EntityClass};
use crate::mob::{Kind, Land, Mob, Mobs, flag};
use crate::vitals::Cause;
use glam::{DVec3, IVec3};
use world::blocks::reg;

fn class(kind: Kind) -> Option<&'static EntityClass> {
    types::get(kind).map(|t| &t.builder.class)
}

/// `createNavigation` 给的是 `WaterBoundPathNavigation`。
pub(in crate::mob) fn water_bound(kind: Kind) -> bool {
    class(kind).is_some_and(|c| c.water_bound)
}

impl Mobs {
    /// 实体类重写的移动控制和 `travel`；true = 这一刻已经挪过了，引擎的那一套不用走。
    pub(in crate::mob) fn class_travel(&mut self, w: &Land<impl View>, m: &mut Mob) -> bool {
        let Some(c) = class(m.kind).filter(|c| c.move_control.is_some() || c.travel.is_some()) else { return false };
        let Some(env) = self.players.first().copied() else { return false };
        m.wet = crate::mob::depth(w, m) > 0.0;
        if m.wet {
            m.fall = 0.0;
        }
        // LivingEntity.aiStep：太慢的当成停了
        m.vel = m.vel.to_array().map(|v| if v.abs() < 0.003 { 0.0 } else { v }).into();
        let wanted = if m.alive() { self.follow_the_path(m) } else { None };
        let view = Dyn(w.0);
        let mut ctx = GoalCtx { mobs: self, w: Land(&view), env: &env, m, disabled: Flags::NONE };
        if let Some(f) = c.move_control.filter(|_| ctx.m.alive()) {
            f(&mut ctx, wanted);
        }
        let done = c.travel.is_some_and(|f| f(&mut ctx));
        if done && let Some(e) = &mut m.ext {
            e.travel = None;
        }
        done
    }

    /// `PathNavigation.followThePath`：到了的路点划掉，返回下一个和速度倍数；走完了是 None。
    fn follow_the_path(&mut self, m: &mut Mob) -> Option<(DVec3, f64)> {
        if !water_bound(m.kind) {
            return None;
        }
        m.goal?;
        let width = m.width();
        let near = if width > 0.75 { width / 2.0 } else { 0.75 - width / 2.0 };
        if m.wet
            && let Some(p) = m.path.last()
        {
            let d = (m.pos - (p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))).abs();
            if d.x < near && d.z < near && d.y < 0.5 {
                m.path.pop();
                m.stuck = 0;
            }
        }
        // doStuckDetection：顶着东西过不去的换个地方
        m.stuck = if m.has(flag::BUMP) { m.stuck.saturating_add(1) } else { m.stuck };
        if m.stuck > 100 {
            m.stuck = 0;
            m.path.clear();
        }
        let Some(p) = m.path.last() else {
            m.stop();
            return None;
        };
        let half = (width + 1.0).floor() * 0.5;
        Some((p.as_dvec3() + DVec3::new(half, 0.0, half), m.pace as f64))
    }

    /// `WaterBoundPathNavigation.moveTo`：不在水里的不找路。
    pub(in crate::mob) fn swim_to(&mut self, w: &Land<impl View>, m: &mut Mob, to: DVec3) {
        m.stop();
        if !m.wet || self.finder.budget < 60 {
            return;
        }
        let b = m.bbox();
        let from = DVec3::new(b.min.x, b.min.y + 0.5, b.min.z).floor().as_ivec3();
        let size = [m.width(), m.height()].map(|s| (s + 1.0).floor() as i32);
        let mut path = std::mem::take(&mut m.path);
        if self.finder.swim(w, size, from, to.floor().as_ivec3(), &mut path) {
            m.goal = Some(path[0].as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        }
        (m.path, m.stuck) = (path, 0);
    }
}

impl GoalCtx<'_> {
    /// 别的一只（`Level.getEntity`）。
    pub fn other(&self, id: u32) -> Option<&Mob> {
        self.mobs.get(id)
    }

    /// `Level.getEntitiesOfClass(Mob.class, getBoundingBox().inflate(by))`：活着的，不算自己。
    pub fn mobs_near(&self, by: f64) -> Vec<(u32, Kind)> {
        let area = self.m.bbox().inflate(DVec3::splat(by));
        self.mobs.list.iter().filter(|o| o.id != self.m.id && o.alive() && o.bbox().intersects(&area)).map(|o| (o.id, o.kind)).collect()
    }

    /// 同上，找玩家：旁观的、创造的不算。
    pub fn players_near(&self, by: f64) -> Vec<EntityRef> {
        let area = self.m.bbox().inflate(DVec3::splat(by));
        self.mobs.players.iter().filter(|p| p.seen && p.prey && p.bbox.intersects(&area)).map(|p| EntityRef::Human(p.who)).collect()
    }

    /// 自己受伤（`hurt(damageSources().drown(), …)`）。
    pub fn hurt_self(&mut self, cause: Cause, damage: f32) {
        self.mobs.wound(self.w.0, self.m, cause, damage);
    }

    /// `makeSound`：照自己的音量和音调（`getSoundVolume`、`getVoicePitch`）。
    pub fn play_own_sound(&mut self, name: &'static str) {
        let (volume, pitch) = (self.m.voice().volume, self.mobs.voice_pitch(self.m));
        self.mobs.out.cry(self.m.pos, name, volume, pitch);
    }

    /// `setOnGround(false)`
    pub fn leave_ground(&mut self) {
        self.m.on_ground = false;
    }

    /// 身子一刻最多转 `max` 度，朝着 `yaw`（`MoveControl.rotlerp` 加 `yBodyRot`）。
    pub fn turn_body(&mut self, yaw: f32, max: f32) {
        self.m.yaw = crate::mob::turn(self.m.yaw, yaw, max);
    }

    /// `moveRelative(amount, (0, 0, forward))`：往身子朝着的方向加速。
    pub fn move_relative(&mut self, amount: f64, forward: f64) {
        let f = if forward.abs() > 1.0 { forward.signum() } else { forward };
        let (sin, cos) = (self.m.yaw as f64).to_radians().sin_cos();
        self.m.vel += DVec3::new(-sin, 0.0, cos) * f * amount;
    }

    /// `move(MoverType.SELF, getDeltaMovement())`
    pub fn move_self(&mut self) {
        let want = self.m.vel;
        let (mv, _) = self.mobs.slide(&self.w, self.m, want);
        self.m.pos += mv;
        let hit = |a: f64, b: f64| (a - b).abs() > 1e-5;
        let (x, z) = (hit(mv.x, want.x), hit(mv.z, want.z));
        self.m.set(flag::BUMP, x || z);
        if x {
            self.m.vel.x = 0.0;
        }
        if z {
            self.m.vel.z = 0.0;
        }
        if mv.y != want.y {
            self.m.vel.y = 0.0;
        }
        self.m.on_ground = want.y < 0.0 && mv.y > want.y + 1e-9;
    }

    /// 这一格是水（`getFluidState(pos).is(FluidTags.WATER)`）。
    pub fn is_water(&self, p: IVec3) -> bool {
        fluid::fluid_of(self.block(p)).is_some_and(|f| f.water())
    }

    /// `BehaviorUtils.getRandomSwimmablePos`：挑出来的不是水的再挑，最多 11 次，最后一次的不管是什么都要。
    pub fn random_swimmable_pos(&mut self, horizontal: i32, vertical: i32) -> Option<DVec3> {
        let mut to = self.random_pos(horizontal, vertical, None);
        for _ in 0..10 {
            match to {
                Some(p) if !self.is_water(p.floor().as_ivec3()) => to = self.random_pos(horizontal, vertical, None),
                _ => break,
            }
        }
        to
    }

    /// 落脚点行不行（`PathNavigation.isStableDestination`）。
    pub(super) fn stable(&self, p: IVec3) -> bool {
        if water_bound(self.m.kind) { !self.is_full_block(p) } else { crate::mob::path::stands(&self.w, self.m.kind, p) }
    }
}

/// `WaterAnimal.checkSpawnObstruction`：只要没挨着别的活物，在水里也行。
pub(in crate::mob) fn free(mobs: &[Mob], players: &[crate::mob::Env], b: &Aabb) -> bool {
    !mobs.iter().any(|m| m.alive() && m.bbox().intersects(b)) && !players.iter().any(|p| p.bbox.intersects(b))
}

/// 这一格能不能游过去，身子占 `wide`×`tall` 格（`SwimNodeEvaluator.getPathTypeOfMob`）。
pub(in crate::mob) fn swims(w: &Land<impl View>, p: IVec3, [wide, tall]: [i32; 2]) -> bool {
    (0..wide).all(|x| {
        (0..tall).all(|y| {
            (0..wide).all(|z| {
                let id = w.0.block(p + IVec3::new(x, y, z));
                fluid::fluid_of(id).is_some_and(|f| f.water()) && reg().collision(id).is_empty()
            })
        })
    })
}
