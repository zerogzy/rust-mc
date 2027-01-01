// 照抄原版 26.3 net/minecraft/world/entity/monster/Enderman.java（拿方块、放方块的判断，teleport 里的 levelEvent），
// net/minecraft/util/BlockUtil.java 的 clampedPackDifferenceInPosition
// 改动：写成 `GoalCtx` 的方法

//! 实体类改世界、看世界用的（openspec 变更 vanilla-extra-enderman，design.md D1）。

use super::Flags;
use super::ctx::{Dyn, EntityRef, GoalCtx};
use crate::Aabb;
use crate::collide;
use crate::hooks::Cmd;
use crate::item::Stack;
use crate::level::{Event, Level, View};
use crate::mob::{Env, Land, Mob, Mobs, types};
use crate::place::Edits;
use crate::vitals::Cause;
use glam::{DVec3, IVec3};
use world::BlockId;

impl GoalCtx<'_> {
    /// 这一格的群系是不是 `name`（群系名或 `#标签`）；没有群系的世界都不是。
    pub fn biome_is(&self, p: IVec3, name: &str) -> bool {
        self.w.0.is_biome(p, name) == Some(true)
    }

    /// 规则 `mob_griefing`。
    pub fn mob_griefing(&self) -> bool {
        self.mobs.world.griefing
    }

    /// 规则 `universal_anger`。
    pub fn universal_anger(&self) -> bool {
        self.mobs.world.universal_anger
    }

    /// 规则 `forgive_dead_players` 开着，`e` 是个死了、还没重生的玩家（`NeutralMob.playerDied`）。旁观的分不出来，一起算。
    pub fn forgives(&self, e: EntityRef) -> bool {
        self.mobs.world.forgive_dead_players && e.is_player() && self.entity(e).is_none() && self.mobs.player(e.id()).is_some()
    }

    /// 规则 `mob_drops`。
    pub fn mob_drops(&self) -> bool {
        self.mobs.world.drops
    }

    /// `setLastHurtByMob(null)`
    pub fn forget_last_hurt_by(&mut self) {
        self.m.ext_mut().last_hurt_by = None;
    }

    /// `BlockState.canSurvive`
    pub fn can_survive(&self, state: BlockId, p: IVec3) -> bool {
        // 只读方块，用一个空的 `Level` 垫着，改动不写回
        let mut lv = Level::new(0);
        Edits::new(self.w.0, &mut lv).survives(state, p)
    }

    /// 除了自己，这一格里一个实体也没有（`Level.getEntities(this, AABB.unitCubeFromLowerCorner(pos))`）。
    pub fn no_entities_in(&self, p: IVec3) -> bool {
        let cell = Aabb { min: p.as_dvec3(), max: p.as_dvec3() + DVec3::ONE };
        !self.mobs.players.iter().any(|q| q.seen && q.bbox.intersects(&cell)) && !self.mobs.list.iter().any(|o| o.id != self.m.id && o.alive() && o.bbox().intersects(&cell))
    }

    /// 从 `from` 到 `p` 中心的视线先碰着的是不是这一格（`ClipContext.Block.OUTLINE`）。
    pub fn block_reachable(&self, from: DVec3, p: IVec3) -> bool {
        let to = p.as_dvec3() + 0.5;
        // 原版没碰着东西时返回终点那一格，也算够得着
        collide::pick_block(&self.w, from, to - from, 1.0).is_none_or(|h| h.pos == p)
    }

    /// `spawnAtLocation`
    pub fn spawn_at_location(&mut self, stack: Stack) {
        self.mobs.out.events.push(Event::Throw { pos: self.m.pos, vel: DVec3::new(0.0, 0.2, 0.0), stack });
    }

    /// `levelEvent(2018)`：从 `from` 到现在站的地方撒一路传送门粒子。
    pub fn teleport_trail(&mut self, from: DVec3) {
        let (from, to) = (from.floor().as_ivec3(), self.m.pos.floor().as_ivec3());
        self.mobs.out.events.push(Event::TeleportTrail { from, to });
    }

    /// 在别处放一次自己的声音（`Level.playSound(null, x, y, z, …)`）。
    pub fn play_sound_at(&mut self, at: DVec3, name: &'static str, volume: f32, pitch: f32) {
        self.mobs.out.cry(at, name, volume, pitch);
    }

    /// `setBlockAndUpdate`
    pub fn set_block(&mut self, p: IVec3, state: BlockId) {
        self.cmd(Cmd::SetBlock(p, state));
    }

    /// `removeBlock(pos, false)`：不掉东西。
    pub fn remove_block(&mut self, p: IVec3) {
        self.cmd(Cmd::RemoveBlock(p));
    }
}

impl Mobs {
    /// 实体类重写的 `hurtServer` 里 `super` 之前的那一段：false = 这一下不算。`m` 是拿出来单独算的那只。
    pub(in crate::mob) fn class_incoming(&mut self, v: &dyn View, m: &mut Mob, cause: Cause) -> bool {
        let Some(f) = types::get(m.kind).and_then(|t| t.builder.class.incoming_hurt) else { return true };
        let Some(env) = self.players.first().copied() else { return true };
        let view = Dyn(v);
        f(&mut GoalCtx { mobs: self, w: Land(&view), env: &env, m, disabled: Flags::NONE }, cause)
    }

    /// 同上，第 `i` 只。
    pub(in crate::mob) fn class_incoming_at(&mut self, v: &dyn View, i: usize, cause: Cause) -> bool {
        if types::get(self.list[i].kind).is_none_or(|t| t.builder.class.incoming_hurt.is_none()) {
            return true;
        }
        let mut m = self.take_shell(i);
        let taken = self.class_incoming(v, &mut m, cause);
        self.list[i] = m;
        taken
    }

    /// 实体类重写的 `hurtServer` 里伤第 `i` 只的是扔出来的药水的那一段；没重写的什么都不做。
    pub(in crate::mob) fn class_potion_hurt(&mut self, v: &dyn View, i: usize) {
        let Some(f) = types::get(self.list[i].kind).and_then(|t| t.builder.class.potion_hurt).filter(|_| self.list[i].alive()) else { return };
        let Some(env) = self.players.first().copied() else { return };
        let mut m = self.take_shell(i);
        let view = Dyn(v);
        f(&mut GoalCtx { mobs: self, w: Land(&view), env: &env, m: &mut m, disabled: Flags::NONE });
        self.list[i] = m;
    }

    /// 实体类重写的 `hurtServer` 里 `super` 之后的那一段。
    pub(in crate::mob) fn class_after_hurt(&mut self, v: &dyn View, m: &mut Mob, cause: Cause, by: u32) {
        let Some(f) = types::get(m.kind).and_then(|t| t.builder.class.after_hurt) else { return };
        let Some(env) = self.players.first().copied() else { return };
        let view = Dyn(v);
        f(&mut GoalCtx { mobs: self, w: Land(&view), env: &env, m, disabled: Flags::NONE }, cause, EntityRef::from_id(by));
    }

    /// 同上，第 `i` 只。
    pub(in crate::mob) fn class_after_hurt_at(&mut self, v: &dyn View, i: usize, cause: Cause, by: u32) {
        if types::get(self.list[i].kind).is_none_or(|t| t.builder.class.after_hurt.is_none()) {
            return;
        }
        let mut m = self.take_shell(i);
        self.class_after_hurt(v, &mut m, cause, by);
        self.list[i] = m;
    }

    /// 第 `i` 只刚被 `by` 亲手打死：问打的那一方（`killedEntity`）。返回假 = 不掉东西。
    pub(in crate::mob) fn class_killed(&mut self, v: &dyn View, i: usize, cause: Cause, by: u32) -> bool {
        // 打的那只正拿在外面单独算，种类从伤害的原因里看
        let Cause::Mob(kind) = cause else { return true };
        let Some(f) = types::get(kind).and_then(|t| t.builder.class.killed_entity) else { return true };
        let Some(by) = EntityRef::from_id(by) else { return true };
        let env = self.players.first().copied().unwrap_or_else(|| Env::nobody(&self.hs.world, self.list[i].pos));
        let view = Dyn(v);
        let mut m = self.take_shell(i);
        let drops = f(&mut GoalCtx { mobs: self, w: Land(&view), env: &env, m: &mut m, disabled: Flags::NONE }, by);
        self.list[i] = m;
        drops
    }
}

/// `BlockUtil.clampedPackDifferenceInPosition(from, to, 127, 127, 127)`
pub fn pack_difference(from: IVec3, to: IVec3) -> u32 {
    let d = (to - from).clamp(IVec3::splat(-127), IVec3::splat(127)) + 127;
    (d.x << 16 | d.y << 8 | d.z) as u32
}

/// `BlockUtil.unpackDifferenceInPosition`
pub fn unpack_difference(from: IVec3, packed: u32) -> IVec3 {
    let part = |n: u32| (packed >> n & 0xFF) as i32 - 127;
    from + IVec3::new(part(16), part(8), part(0))
}
