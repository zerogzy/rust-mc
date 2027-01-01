//! 自己写移动控制、自己裂开、会瞬移的那些要的（openspec 变更 vanilla-extra-slime-bat）。
//!
//! 照抄原版 26.3 `world/entity/ConversionType.java`（`SPLIT_ON_DEATH`）、`world/entity/LivingEntity.java`（`randomTeleport`、
//! `isLookingAtMe`、`jumpInLiquid`）、`world/entity/player/Player.java`（`aiStep` 里碰着实体的 `playerTouch`）、`world/entity/Mob.java`（`lookAt`）

use super::ctx::{Dyn, EntityRef, GoalCtx};
use super::{Env, Flags, Land, Mob, Mobs, types};
use crate::collide::{self, Ctx};
use crate::hooks::Why;
use crate::level::View;
use crate::mob::monster::SpawnFinish;
use crate::mob::types::Attribute;
use crate::mob::{flag, turn};
use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::{flag as block_flag, reg};

impl Mob {
    /// `snapTo(x, y, z, yRot, 0)`：直接放过去，画面上不滑。
    pub fn snap_to(&mut self, pos: DVec3, yaw: f32) {
        (self.pos, self.old) = (pos, pos);
        (self.yaw, self.yaw_o, self.head, self.head_o) = (yaw, yaw, yaw, yaw);
        (self.pitch, self.pitch_o) = (0.0, 0.0);
    }
}

impl GoalCtx<'_> {
    /// `setYRot`、`yHeadRot`、`yBodyRot` 一起换。
    pub fn set_rot(&mut self, yaw: f32) {
        (self.m.yaw, self.m.head) = (yaw, yaw);
    }

    /// `setYHeadRot`
    pub fn set_head_rot(&mut self, yaw: f32) {
        self.m.head = yaw;
    }

    /// `setPos`
    pub fn set_position(&mut self, p: DVec3) {
        self.m.pos = p;
    }

    /// `Level.getMinY`
    pub fn min_y(&self) -> i32 {
        self.w.0.height().min_y()
    }

    /// 这一刻的速度（`setSpeed`）和往前的输入（`zza`）。每刻都要给，不给的那一刻不使劲。
    pub fn set_travel(&mut self, speed: f32, forward: f32) {
        self.m.ext_mut().travel = Some([speed, forward]);
    }

    /// `jumpFromGround`：往上一蹬；这一刻还算踩着地。
    pub fn jump_from_ground(&mut self) {
        self.m.vel.y = 0.42;
    }

    /// `jumpInLiquid`
    pub fn jump_in_liquid(&mut self) {
        self.m.vel.y += 0.04;
    }

    /// `Mob.lookAt(target, max, max)`：身子和头一刻最多转 `max` 度。
    pub fn face_entity(&mut self, e: EntityRef, max: f32) {
        let Some(v) = self.entity(e) else { return };
        let (yaw, _) = crate::mob::brain::facing(v.eye - self.m.eye());
        self.set_rot(turn(self.m.yaw, yaw, max));
    }

    /// 碰着它的玩家（`Player.touch`：玩家的碰撞箱水平外扩 1 格、上下半格），旁观的不算。
    pub fn touching_players(&self) -> Vec<EntityRef> {
        let b = self.m.bbox();
        self.mobs.players.iter().filter(|p| p.seen && p.bbox.inflate(DVec3::new(1.0, 0.5, 1.0)).intersects(&b)).map(|p| EntityRef::Human(p.who)).collect()
    }

    /// `range` 格以内有没有不旁观的玩家（`getNearestPlayer(TargetingConditions.forNonCombat().range(…))`，潜行打八折）。
    pub fn player_within(&self, range: f64) -> bool {
        self.nearest_player(|_, v| self.targeting(v, range, true)).is_some()
    }

    /// 紧跟在打 `e` 的那一下（[`GoalCtx::super_do_hurt_target`]）后面：真打伤了才在自己这里放声音。
    pub fn play_sound_if_hurt(&mut self, e: EntityRef, name: &'static str, volume: f32, pitch: f32) {
        let at = self.m.pos;
        match e {
            EntityRef::Human(id) => {
                if let Some(i) = self.mobs.out.hits.iter().rposition(|h| h.3 == id) {
                    self.mobs.out.hit_sounds.push((i, crate::level::Event::Cry { pos: at, name, volume, pitch }));
                }
            }
            EntityRef::Mob(_) => self.mobs.out.cry(at, name, volume, pitch),
        }
    }

    /// 紧跟在打 `e` 的那一下（[`GoalCtx::hurt_entity`]，打中了才调）后面：往上抛 `up`，按它的击退抗性打折。玩家等真受了伤才抛。
    pub fn throw_up(&mut self, e: EntityRef, up: f64) {
        match e {
            EntityRef::Human(id) => {
                if let Some(i) = self.mobs.out.hits.iter().rposition(|h| h.3 == id) {
                    self.mobs.out.hit_lifts.push((i, up));
                }
            }
            EntityRef::Mob(id) => {
                if let Some(o) = self.mobs.get_mut(id) {
                    o.vel.y += up * (1.0 - o.attribute_value(Attribute::KnockbackResistance)).max(0.0);
                }
            }
        }
    }

    /// `convertTo(getType(), SPLIT_ON_DEATH, …)`：裂出一只同类，药水效果、不消失带过去，装备不带。
    pub fn split_on_death(&mut self, after: impl FnOnce(&mut SpawnFinish)) -> Option<u32> {
        let id = self.mobs.spawn(self.m.kind, self.m.pos, false, false);
        let i = self.mobs.find(id)?;
        let mut new = self.mobs.take_shell(i);
        new.effects.clone_from(&self.m.effects);
        (new.vel, new.fire) = (self.m.vel, self.m.fire);
        new.set(flag::KEEP, self.m.has(flag::KEEP));
        self.m.leash = None;
        let difficulty = self.mobs.difficulty_at(new.pos);
        after(&mut SpawnFinish::new(self.mobs, &mut new, difficulty, Why::Triggered, &mut None));
        self.mobs.list[i] = new;
        Some(id)
    }

    /// 这个玩家是不是正盯着它的眼睛看（`isLookingAtMe(player, cone, true, false, getEyeY())`），中间没有方块挡着。
    pub fn is_looking_at_me(&self, e: EntityRef, cone: f64) -> bool {
        let EntityRef::Human(id) = e else { return false };
        let Some(p) = self.mobs.player(id) else { return false };
        let d = self.m.eye() - p.eye;
        p.look.dot(d.normalize_or_zero()) > 1.0 - cone / d.length() && self.mobs.sees(&self.w, self.m, p.eye)
    }

    /// 玩家头上戴着什么（短名）；不是玩家、没戴的是 None。
    pub fn helmet_of(&self, e: EntityRef) -> Option<&'static str> {
        let EntityRef::Human(id) = e else { return None };
        self.mobs.player(id)?.worn[3]
    }

    /// `randomTeleport`：从 `to` 往下找到第一格站得住的，那里宽敞、没有水和岩浆、没有 `bad` 的方块、脚下不是 `bad` 就过去。
    pub fn random_teleport(&mut self, to: DVec3, bad: &dyn Fn(BlockId) -> bool) -> bool {
        let v = self.w.0;
        let (mut p, mut y) = (to.floor().as_ivec3(), to.y);
        if !v.loaded(p.x >> 4, p.z >> 4) || !self.mobs.border.has_block(p) {
            return false;
        }
        let low = v.height().min_y();
        p.y = p.y.min(v.height().max_y() + 1);
        while p.y > low {
            p.y -= 1;
            let id = v.block(p);
            if reg().tag(id, "entities_can_teleport_to") {
                let at = DVec3::new(to.x, y, to.z);
                let b = crate::Aabb::at_feet(at, self.m.width(), self.m.height());
                let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
                let mut inside = (lo.x..=hi.x).flat_map(|x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z)))).map(|p| v.block(p));
                if bad(id) || !collide::no_collision(&self.w, &b, Ctx::default()) || inside.any(|id| reg().state(id).fluid != 0 || bad(id)) {
                    return false;
                }
                (self.m.pos, self.m.old, self.m.fall) = (at, at, 0.0);
                self.stop_navigation();
                return true;
            }
            y -= 1.0;
        }
        false
    }

    /// `isCollisionShapeFullBlock`
    pub fn is_full_block(&self, p: IVec3) -> bool {
        reg().state(self.block(p)).flag(block_flag::COLLISION_FULL)
    }

    /// `isRedstoneConductor`
    pub fn is_redstone_conductor(&self, p: IVec3) -> bool {
        reg().state(self.block(p)).flag(block_flag::CONDUCTOR)
    }
}

impl Mobs {
    /// 实体类重写的 `customServerAiStep`。
    pub(super) fn class_custom_step(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob) {
        if let Some(f) = types::get(m.kind).and_then(|t| t.builder.class.custom_server_ai_step) {
            let view = Dyn(w.0);
            f(&mut GoalCtx { mobs: self, w: Land(&view), env, m, disabled: Flags::NONE });
        }
    }

    /// 死透了：实体类重写的 `remove`。
    pub(in crate::mob) fn class_removed(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob) {
        if let Some(f) = types::get(m.kind).and_then(|t| t.builder.class.on_removed) {
            let view = Dyn(w.0);
            f(&mut GoalCtx { mobs: self, w: Land(&view), env, m, disabled: Flags::NONE });
        }
    }
}
