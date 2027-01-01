// 照抄原版 26.3 net/minecraft/world/entity/ai/goal/ 下的 WaterAvoidingRandomStrollGoal.java、RestrictSunGoal.java、FleeSunGoal.java、
// LeapAtTargetGoal.java、RangedBowAttackGoal.java，ai/util/LandRandomPos.java、RandomPos.java，
// ai/control/MoveControl.java 的 strafe，LivingEntity 的 startUsingItem、stopUsingItem、getTicksUsingItem
// 改动：写成 `GoalCtx` 的方法和 `GoalBehaviour`

//! 怪物的 Goal 和它们要的动作（openspec 变更 vanilla-extra-mobs，design.md D9）。

use super::ctx::{EntityRef, GoalCtx};
use super::{Act, Flags, GoalBehaviour, reduced_tick_delay};
use crate::gamerules::Difficulty;
use crate::hooks::Why;
use crate::item::Slot;
use crate::level::View;
use crate::mob::monster::{DifficultyInstance, EquipmentSlot, can_see_sky};
use crate::mob::types::Attribute;
use crate::mob::{GONE, Kind, Mob, flag, path, turn};
use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::{flag as block_flag, fluid, reg};

impl GoalCtx<'_> {
    pub fn mob_mut(&mut self) -> &mut Mob {
        self.m
    }

    // ---- 世界 ----

    /// `Level.getDifficulty`
    pub fn difficulty(&self) -> Difficulty {
        self.mobs.world.difficulty
    }

    /// `ServerLevel.getCurrentDifficultyAt(blockPosition())`
    pub fn current_difficulty(&self) -> DifficultyInstance {
        self.mobs.difficulty_at(self.m.pos)
    }

    /// 规则 `spawn_monsters` 和难度让不让生成怪物（`ServerLevel.isSpawningMonsters`）。
    pub fn is_spawning_monsters(&self) -> bool {
        self.mobs.world.spawns_monsters()
    }

    /// `Level.canSeeSky`
    pub fn can_see_sky(&self, p: IVec3) -> bool {
        can_see_sky(self.w.0, p)
    }

    /// `Level.isBrightOutside`
    pub fn is_bright_outside(&self) -> bool {
        self.mobs.is_bright_outside()
    }

    /// `getLightLevelDependentMagicValue`：眼睛那一格多亮，0..1。
    pub fn brightness(&self) -> f32 {
        self.mobs.magic_light(self.w.0, self.m.eye())
    }

    // ---- 动作 ----

    /// `getDeltaMovement`
    pub fn delta_movement(&self) -> DVec3 {
        self.m.vel
    }

    /// `setDeltaMovement`
    pub fn set_delta_movement(&mut self, v: DVec3) {
        self.m.vel = v;
    }

    /// `setAggressive`
    pub fn set_aggressive(&mut self, on: bool) {
        self.m.set(flag::AGGRESSIVE, on);
    }

    /// `getItemBySlot`
    pub fn item_by_slot(&self, s: EquipmentSlot) -> Slot {
        self.m.item_by_slot(s)
    }

    /// `startUsingItem`
    pub fn start_using_item(&mut self) {
        if !self.is_using_item() {
            self.m.set(flag::USING_ITEM, true);
            self.m.ext_mut().using = 0;
        }
    }

    /// `stopUsingItem`
    pub fn stop_using_item(&mut self) {
        self.m.set(flag::USING_ITEM, false);
    }

    /// `isUsingItem`
    pub fn is_using_item(&self) -> bool {
        self.m.has(flag::USING_ITEM)
    }

    /// `getTicksUsingItem`
    pub fn ticks_using_item(&self) -> u32 {
        if self.is_using_item() { self.m.ext.as_ref().map_or(0, |e| e.using) } else { 0 }
    }

    /// `MoveControl.strafe(forwards, right)`：这一刻照身子的朝向前后、左右挪，四分之一速度。那边站不住时改成往前。
    pub fn strafe(&mut self, forwards: f32, right: f32) {
        let speed = 0.25 * self.m.attribute_value(Attribute::MovementSpeed);
        let k = speed / (forwards.hypot(right) as f64).max(1.0);
        let (f, r) = (forwards as f64 * k, right as f64 * k);
        let (sin, cos) = (self.m.yaw as f64).to_radians().sin_cos();
        // 原版这里前后、左右写反了，照它
        let to = self.m.pos + DVec3::new(f * cos - r * sin, 0.0, r * cos + f * sin);
        let ok = path::stands(&self.w, self.m.kind, to.floor().as_ivec3());
        self.m.ext_mut().strafe = Some(if ok { [right, forwards] } else { [0.0, 1.0] });
    }

    /// `Mob.lookAt(target, 30, 30)`：身子这就转过去，一刻最多 30 度；头跟着看。
    pub fn turn_to(&mut self, p: DVec3) {
        let (yaw, _) = crate::mob::brain::facing(p - self.m.eye());
        self.m.yaw = turn(self.m.yaw, yaw, 30.0);
        self.look_at(p);
    }

    /// 射一支箭（`ProjectileUtil.getMobArrow` 加 `Projectile.spawnProjectileUsingShoot`）：从 `from` 朝 `dir`，
    /// `pow` 每刻几格，`uncertainty` 偏多少，`power` 是拉弓的力气（基础伤害照 `setBaseDamageFromMob`）。
    pub fn shoot_arrow(&mut self, from: DVec3, dir: DVec3, pow: f64, uncertainty: f64, power: f64) -> Option<u32> {
        let item = reg().item("minecraft:arrow")?;
        Some(self.mobs.shoot_arrow(self.m, item, from, dir, pow, uncertainty, power))
    }

    /// 紧跟在打 `e` 的那一下（[`GoalCtx::super_do_hurt_target`]）后面：点着它（`igniteForTicks`），玩家要真打伤了才着。
    pub fn ignite(&mut self, e: EntityRef, ticks: i32) {
        match e {
            EntityRef::Human(id) => {
                if let Some(i) = self.mobs.out.hits.iter().rposition(|h| h.3 == id) {
                    self.mobs.out.ignite.push((i, ticks));
                }
            }
            EntityRef::Mob(id) => {
                if let Some(o) = self.mobs.get_mut(id) {
                    o.ignite(ticks.clamp(0, i16::MAX as i32) as i16);
                }
            }
        }
    }

    /// 给射出去的箭加上效果（`Arrow.addEffect`）；`id` 是 [`Self::shoot_arrow`] 返回的。
    pub fn add_arrow_effect(&mut self, id: u32, effect: crate::effect::MobEffectInstance) {
        if let Some(a) = self.mobs.shots.iter_mut().find(|s| s.id == id).and_then(|s| s.arrow.as_mut()) {
            a.add_effect(effect);
        }
    }

    /// 不经过死，当刻没了（`discard`）。
    pub fn discard(&mut self) {
        self.m.death = GONE;
    }

    /// 自己炸开，没了（`Creeper.explodeCreeper`）：先炸，再留下 `cloud`，再是死时起作用的效果。
    pub fn blow_up(&mut self, power: f32, interaction: crate::hooks::ExplosionInteraction, cloud: Option<crate::cloud::Cloud>) {
        let m = &mut *self.m;
        let who = crate::effect::Removed { id: m.id, pos: m.pos, bbox: m.bbox(), player: false };
        let effects: Vec<_> = m.effects.iter().map(|x| (x.effect, x.amplifier)).collect();
        self.mobs.out.edits.push(Box::new(move |e| {
            e.explode_with(who.pos, power, 4.0, interaction, 0, true);
            e.lv.clouds.extend(cloud);
            e.mob_removed(&who, &effects);
        }));
        self.discard();
    }

    /// 试着在 `p` 放一只（`SpawnPlacements` 的两样检查、没有碰着东西、没有玩家在 `apart` 格以内），放下了返回编号，
    /// 已经调过 `finalizeSpawn`。
    pub fn try_spawn(&mut self, kind: Kind, p: IVec3, reason: Why, apart: f64) -> Option<u32> {
        let players = std::mem::take(&mut self.mobs.players);
        let id = self.mobs.try_spawn(self.w.0, kind, p, reason, apart, &players);
        self.mobs.players = players;
        id
    }

    /// `SpawnUtil.trySpawnMob(kind, …, 不看碰撞)`：在 `start` 横着 `xz`、上下 `y` 格以内试 `attempts` 次，从高处往下找头一格
    /// `on(脚下的方块, 上面的方块)` 说能站的，`free(self, 站的那一格)`（`checkSpawnObstruction`）说放得开就放。
    /// 放下了返回编号，已经调过 `finalizeSpawn`。
    pub fn try_spawn_mob(&mut self, kind: Kind, start: IVec3, attempts: u32, [xz, y]: [i32; 2], on: fn(BlockId, BlockId) -> bool, free: fn(&Self, IVec3) -> bool) -> Option<u32> {
        for _ in 0..attempts {
            let [dx, dz] = [0; 2].map(|_| self.random_int(2 * xz + 1) - xz);
            let top = start + IVec3::new(dx, y, dz);
            if !self.mobs.border.has_block(top) || !self.w.0.loaded(top.x >> 4, top.z >> 4) {
                continue;
            }
            let mut above = self.block(top);
            let found = (1..=2 * y + 1).find_map(|d| {
                let p = top - IVec3::Y * d;
                let below = self.block(p);
                let ok = on(below, above);
                above = below;
                ok.then_some(p + IVec3::Y)
            });
            if let Some(p) = found.filter(|&p| free(self, p)) {
                let id = self.mobs.spawn(kind, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), false, false);
                self.mobs.finalize_spawn(id, Why::Summoned, &mut None);
                return Some(id);
            }
        }
        None
    }

    /// `NaturalSpawner.isValidEmptySpawnBlock`：身子能占着这一格。
    pub fn valid_empty_spawn_block(&self, kind: Kind, p: IVec3) -> bool {
        crate::mob::natural::empty(kind, self.block(p))
    }

    /// 同上，不看那一格里的流体（给的是 `Fluids.EMPTY`）。
    pub fn valid_empty_spawn_block_dry(&self, kind: Kind, p: IVec3) -> bool {
        crate::mob::natural::empty_dry(kind, self.block(p))
    }

    /// `isUnobstructed`：`kind` 站在 `p` 这一格中间时不挨着别的活物，自己也算。
    pub fn unobstructed_by_entities(&self, kind: Kind, p: IVec3) -> bool {
        let [w, h] = kind.spec().size;
        let b = crate::collide::Aabb::at_feet(p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), w, h);
        !self.m.bbox().intersects(&b) && super::swim::free(&self.mobs.list, &self.mobs.players, &b)
    }

    /// 给别的一只定目标（`setTarget`）。
    pub fn set_target_of(&mut self, id: u32, t: EntityRef) {
        if let Some(m) = self.mobs.get_mut(id) {
            m.target = match t {
                EntityRef::Human(n) | EntityRef::Mob(n) => n,
            };
        }
    }

    /// 别的一只，要改它时用。
    pub fn other_mut(&mut self, id: u32) -> Option<&mut Mob> {
        self.mobs.get_mut(id)
    }

    // ---- 挑落脚点 ----

    /// `LandRandomPos.getPos`：先随机挑，在实心里的往上挪到出来，不要水里的；取落脚点最好的。
    pub fn land_random_pos(&mut self, horizontal: i32, vertical: i32) -> Option<DVec3> {
        self.land_random_pos_with(horizontal, vertical, None, |c, p| c.walk_target_value(p))
    }

    /// 同上：`away` 给了时只往离开那一点的方向挑，`weight` 是落脚点有多好。
    pub(super) fn land_random_pos_with(&mut self, horizontal: i32, vertical: i32, away: Option<DVec3>, weight: impl Fn(&Self, IVec3) -> f32) -> Option<DVec3> {
        let solid = |c: &Self, p: IVec3| !reg().collision(c.block(p)).is_empty();
        let mut best: Option<(f32, IVec3)> = None;
        for _ in 0..10 {
            let d = match away {
                None => DVec3::from_array([horizontal, vertical, horizontal].map(|n| (self.random_int(2 * n + 1) - n) as f64)),
                Some(from) => match self.random_direction_away(horizontal, vertical, from) {
                    Some(d) => d,
                    None => continue,
                },
            };
            let mut p = (self.m.pos + d).floor().as_ivec3();
            if !self.w.0.loaded(p.x >> 4, p.z >> 4) || !reg().state(self.block(p - IVec3::Y)).flag(block_flag::SOLID_RENDER) {
                continue;
            }
            let top = self.w.0.height().max_y();
            while p.y <= top && solid(self, p) {
                p.y += 1;
            }
            if reg().state(self.block(p)).fluid & fluid::WATER != 0 || !path::stands(&self.w, self.m.kind, p) {
                continue;
            }
            let v = weight(self, p);
            // 负无穷的不要（`RandomPos.generateRandomPos`）
            if v > best.map_or(f32::NEG_INFINITY, |b| b.0) {
                best = Some((v, p));
            }
        }
        best.map(|(_, p)| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
    }

    /// `GroundPathNavigation.setAvoidSun`
    pub(super) fn set_avoid_sun(&mut self, on: bool) {
        self.m.ext_mut().avoid_sun = on;
    }
}

/// `WaterAvoidingRandomStrollGoal`
pub(super) struct WaterAvoidingRandomStroll {
    pub speed: f64,
    pub to: DVec3,
}

impl GoalBehaviour for WaterAvoidingRandomStroll {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if c.no_action_time() >= 100 || c.random_int(reduced_tick_delay(120)) != 0 {
            return false;
        }
        let found = if c.in_water() {
            c.land_random_pos(15, 7).or_else(|| c.random_pos(10, 7, None))
        } else if c.random_float() >= 0.001 {
            c.land_random_pos(10, 7)
        } else {
            c.random_pos(10, 7, None)
        };
        self.to = found.unwrap_or(self.to);
        found.is_some()
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.move_to(self.to, self.speed);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        c.stop_navigation();
    }
    fn act(&self) -> Act {
        Act::Stroll
    }
}

/// `RestrictSunGoal`
pub(super) struct RestrictSun;

impl GoalBehaviour for RestrictSun {
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.is_bright_outside() && c.item_by_slot(EquipmentSlot::Head).is_none()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.set_avoid_sun(true);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        c.set_avoid_sun(false);
    }
}

/// `FleeSunGoal`
pub(super) struct FleeSun {
    pub speed: f64,
    pub to: DVec3,
}

impl GoalBehaviour for FleeSun {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        let here = c.position().floor().as_ivec3();
        if c.target().is_some() || !c.is_bright_outside() || !c.mob().on_fire() || !c.can_see_sky(here) || c.item_by_slot(EquipmentSlot::Head).is_some() {
            return false;
        }
        // getHidePos
        for _ in 0..10 {
            let p = here + IVec3::new(c.random_int(20) - 10, c.random_int(6) - 3, c.random_int(20) - 10);
            if !c.can_see_sky(p) && c.walk_target_value(p) < 0.0 {
                self.to = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                return true;
            }
        }
        false
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.move_to(self.to, self.speed);
    }
    fn act(&self) -> Act {
        Act::Flee
    }
}

/// `LeapAtTargetGoal`
pub(super) struct LeapAtTarget {
    pub yd: f64,
    pub to: DVec3,
}

impl GoalBehaviour for LeapAtTarget {
    fn flags(&self) -> Flags {
        Flags::JUMP | Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        let Some(v) = c.target().and_then(|t| c.entity(t)) else { return false };
        self.to = v.pos;
        (4.0..=16.0).contains(&v.pos.distance_squared(c.position())) && c.mob().on_ground && c.random_int(reduced_tick_delay(5)) == 0
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.mob().on_ground
    }
    fn start(&mut self, c: &mut GoalCtx) {
        let mut d = (self.to - c.position()).with_y(0.0);
        if d.length_squared() > 1.0e-7 {
            d = d.normalize() * 0.4 + c.delta_movement() * 0.2;
        }
        c.set_delta_movement(d.with_y(self.yd));
        c.mob_mut().on_ground = false;
    }
    fn act(&self) -> Act {
        Act::Fight
    }
}

/// `RangedBowAttackGoal`。射箭那一下（`performRangedAttack`）由实体类给：参数是目标和拉弓的力气（0..1）。
pub struct RangedBowAttackGoal {
    speed: f64,
    interval: fn(&GoalCtx) -> i32,
    radius_sqr: f64,
    shoot: fn(&mut GoalCtx, EntityRef, f32),
    attack_time: i32,
    see_time: i32,
    clockwise: bool,
    backwards: bool,
    strafing: i32,
}

impl RangedBowAttackGoal {
    /// `interval` 是最少隔几刻射一箭（`setMinAttackInterval`），每次用到时问。
    pub fn new(speed: f64, interval: fn(&GoalCtx) -> i32, radius: f32, shoot: fn(&mut GoalCtx, EntityRef, f32)) -> Self {
        Self { speed, interval, radius_sqr: (radius * radius) as f64, shoot, attack_time: -1, see_time: 0, clockwise: false, backwards: false, strafing: -1 }
    }
}

/// `BowItem.getPowerForTime`：拉了 `ticks` 刻的弓有多大力气，0..1。
pub fn bow_power_for_time(ticks: i32) -> f32 {
    let p = ticks as f32 / 20.0;
    ((p * p + p * 2.0) / 3.0).min(1.0)
}

impl GoalBehaviour for RangedBowAttackGoal {
    fn flags(&self) -> Flags {
        Flags::MOVE | Flags::LOOK
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.target().is_some() && c.mob().is_holding("bow")
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        (self.can_use(c) || !c.navigation_done()) && c.mob().is_holding("bow")
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.set_aggressive(true);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        c.set_aggressive(false);
        (self.see_time, self.attack_time) = (0, -1);
        c.stop_using_item();
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        let Some((t, v)) = c.target().and_then(|t| Some((t, c.entity(t)?))) else { return };
        let d = v.pos.distance_squared(c.position());
        let sees = c.has_line_of_sight(t);
        if sees != (self.see_time > 0) {
            self.see_time = 0;
        }
        self.see_time += if sees { 1 } else { -1 };
        if d <= self.radius_sqr && self.see_time >= 20 {
            c.stop_navigation();
            self.strafing += 1;
        } else {
            c.move_to(v.pos, self.speed);
            self.strafing = -1;
        }
        if self.strafing >= 20 {
            if (c.random_float() as f64) < 0.3 {
                self.clockwise = !self.clockwise;
            }
            if (c.random_float() as f64) < 0.3 {
                self.backwards = !self.backwards;
            }
            self.strafing = 0;
        }
        if self.strafing > -1 {
            if d > self.radius_sqr * 0.75 {
                self.backwards = false;
            } else if d < self.radius_sqr * 0.25 {
                self.backwards = true;
            }
            c.strafe(if self.backwards { -0.5 } else { 0.5 }, if self.clockwise { 0.5 } else { -0.5 });
            c.turn_to(v.eye);
        } else {
            c.look_at(v.eye);
        }
        if c.is_using_item() {
            if !sees && self.see_time < -60 {
                c.stop_using_item();
            } else if sees {
                let pull = c.ticks_using_item() as i32;
                if pull >= 20 {
                    c.stop_using_item();
                    (self.shoot)(c, t, bow_power_for_time(pull));
                    self.attack_time = (self.interval)(c);
                }
            }
        } else {
            self.attack_time -= 1;
            if self.attack_time <= 0 && self.see_time >= -60 {
                c.start_using_item();
            }
        }
    }
    fn act(&self) -> Act {
        Act::Fight
    }
}

/// 出手的是谁（受伤的回调里认）；没有是 None。
pub(in crate::mob) fn attacker(by: u32) -> Option<EntityRef> {
    EntityRef::from_id(by)
}

#[cfg(test)]
mod tests {
    #[test]
    fn bow_power() {
        let p = super::bow_power_for_time;
        assert_eq!((p(0), p(20), p(72)), (0.0, 1.0, 1.0));
        assert!((p(10) - 1.25 / 3.0).abs() < 1e-6);
    }
}
