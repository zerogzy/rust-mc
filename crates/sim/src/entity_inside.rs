//! 模组按标签去掉方块的实体碰撞，并登记"实体在这个方块里"的回调（openspec 变更 passable-foliage-mod，design.md D1、D2）。
//!
//! 照 26.3 `BlockBehaviour.entityInside`：每刻移动以后，对身子碰着的每一格调一次。去掉碰撞的方块带 [`flag::PASSABLE`]，
//! 碰撞形状表不变：雪、水、火把照样认它有形状。

use crate::collide::Aabb;
use crate::level::View;
use crate::mob::{Mob, Mobs};
use crate::player::Player;
use crate::vitals::Cause;
use crate::Blocks;
use glam::{DVec3, IVec3};
use std::sync::OnceLock;
use world::blocks::{Registry, flag, reg};
use world::{AIR, BlockId};

/// 在方块里的实体（方法名照 26.3 `Entity`、`LivingEntity`）。
pub trait InsideEntity {
    /// 实体类型：玩家是 `player`，生物是它的短名（`bat`）或模组的完整 id。
    fn type_name(&self) -> &str;
    fn is_player(&self) -> bool;
    /// 走过的刻数。
    fn tick_count(&self) -> u64;
    fn delta_movement(&self) -> DVec3;
    fn set_delta_movement(&mut self, v: DVec3);
    /// 正按着跳（`LivingEntity.jumping`）；生物没有这个状态，是假。
    fn jumping(&self) -> bool;
    fn fall_distance(&self) -> f32;
    fn set_fall_distance(&mut self, d: f32);
    /// 在自己的位置放声音，名字不写 `minecraft:`（`Entity.playSound`）。
    fn play_sound(&mut self, name: &'static str, volume: f32, pitch: f32);
    /// 按摔了 `distance` 格、伤害乘 `multiplier` 受一次摔伤（`LivingEntity.causeFallDamage`）。
    fn cause_fall_damage(&mut self, distance: f32, multiplier: f32);
    /// 碰撞箱（`getBoundingBox`）。
    fn bounding_box(&self) -> Aabb;
    /// 小心地踩（`isSteppingCarefully`）：玩家潜行着；生物总不是。
    fn is_stepping_carefully(&self) -> bool;
    /// 创造模式正飞着的玩家（`isCreative() && getAbilities().flying`）。
    fn is_creative_flying(&self) -> bool {
        false
    }
    /// 生物可被点着时延长着火时间，返回是否可以施加火焰接触效果。
    fn ignite_for_ticks(&mut self, _ticks: i16) -> bool {
        false
    }
    /// 受一次这种伤害，返回伤没伤着（`Entity.hurtServer(level, source, amount)`）。
    fn hurt(&mut self, cause: Cause, amount: f32) -> bool;
}

/// 回调的参数。
pub struct InsideCtx<'a> {
    /// 碰着的方块。
    pub state: BlockId,
    /// 它在哪一格。
    pub pos: IVec3,
    /// 这个实体这一刻碰着的第一格。
    pub first: bool,
    pub entity: &'a mut dyn InsideEntity,
}

pub type EntityInsideFn = fn(&mut InsideCtx);

/// 按方块下标的回调；没有模组登记时是空的。
static HANDLERS: OnceLock<Vec<Option<EntityInsideFn>>> = OnceLock::new();

/// 登记的是哪些方块。
pub(crate) enum Which {
    /// 标签里的。`passable` = 连碰撞也去掉。
    Tag { tag: String, passable: bool },
    /// 这一个（方块下标），碰撞不动。
    Block(u16),
}

/// 一次登记。
pub(crate) struct Entry {
    pub mod_id: &'static str,
    pub which: Which,
    pub f: EntityInsideFn,
}

/// 登记的 → 按方块下标的表，并给去掉碰撞的方块的状态加上 [`flag::PASSABLE`]。同一个方块后登记的说了算。
pub(crate) fn table(list: &[Entry], r: &mut Registry) -> Result<Vec<Option<EntityInsideFn>>, String> {
    if list.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = vec![None; r.blocks.len()];
    let mut flags = vec![0; r.blocks.len()];
    for Entry { mod_id: id, which, f } in list {
        let (tag, passable) = match which {
            Which::Tag { tag, passable } => (tag, passable),
            Which::Block(b) => {
                // 别的模组去掉的碰撞不动
                out[*b as usize] = Some(*f);
                flags[*b as usize] |= flag::INSIDE;
                continue;
            }
        };
        if !r.has_tag(tag) {
            return Err(format!("模组 {id} 登记没有碰撞的方块：没有标签 {tag}"));
        }
        for (i, slot) in out.iter_mut().enumerate() {
            if r.tag(r.blocks[i].base, tag) {
                *slot = Some(*f);
                flags[i] = if *passable { flag::PASSABLE } else { 0 };
            }
        }
    }
    for s in &mut r.states {
        s.flags |= flags[s.block as usize];
    }
    Ok(out)
}

/// 有没有模组按方块登记过。
static BY_BLOCK: OnceLock<bool> = OnceLock::new();

#[inline]
pub(crate) fn by_block() -> bool {
    BY_BLOCK.get() == Some(&true)
}

/// 在全局注册表装好以后调。
pub(crate) fn install(t: Vec<Option<EntityInsideFn>>) -> Result<(), String> {
    let by_block = !t.is_empty() && reg().states.iter().any(|s| s.flag(flag::INSIDE));
    HANDLERS.set(t).map_err(|_| "实体在方块里的回调已经冻结：已经装过一次，不能再装".to_string())?;
    let _ = BY_BLOCK.set(by_block);
    Ok(())
}

/// 对盒子 `b` 碰着的每一格调它的回调。
pub(crate) fn run(w: &impl Blocks, b: &Aabb, entity: &mut dyn InsideEntity) {
    each(w, b, entity, false);
}

/// 同 [`run`]，只管按方块登记的：生物身边没有能穿过去的方块、或者站着不动时用，按标签登记的在这两种时候照旧不调。
pub(crate) fn run_blocks(w: &impl Blocks, b: &Aabb, entity: &mut dyn InsideEntity) {
    each(w, b, entity, true);
}

fn each(w: &impl Blocks, b: &Aabb, entity: &mut dyn InsideEntity, only_blocks: bool) {
    let Some(table) = HANDLERS.get().filter(|t| !t.is_empty()) else { return };
    let b = b.deflate(1.0e-5);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    let mut first = true;
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                let state = w.block(x, y, z);
                if state == AIR {
                    continue;
                }
                let s = reg().state(state);
                if only_blocks && !s.flag(flag::INSIDE) {
                    continue;
                }
                if let Some(f) = table[s.block as usize] {
                    f(&mut InsideCtx { state, pos: IVec3::new(x, y, z), first, entity });
                    first = false;
                }
            }
        }
    }
}

/// 玩家，带着它所在的世界。
pub(crate) struct PlayerInside<'a, W: Blocks> {
    pub p: &'a mut Player,
    pub w: &'a W,
}

impl<W: Blocks> InsideEntity for PlayerInside<'_, W> {
    fn type_name(&self) -> &str {
        "player"
    }
    fn is_player(&self) -> bool {
        true
    }
    fn tick_count(&self) -> u64 {
        self.p.tick_count as u64
    }
    fn delta_movement(&self) -> DVec3 {
        self.p.delta
    }
    fn set_delta_movement(&mut self, v: DVec3) {
        self.p.delta = v;
    }
    fn jumping(&self) -> bool {
        self.p.jumping()
    }
    fn fall_distance(&self) -> f32 {
        self.p.fall_distance as f32
    }
    fn set_fall_distance(&mut self, d: f32) {
        self.p.fall_distance = d as f64;
    }
    fn play_sound(&mut self, name: &'static str, volume: f32, pitch: f32) {
        self.p.sound(name, volume, pitch, 0.0);
    }
    fn cause_fall_damage(&mut self, distance: f32, multiplier: f32) {
        self.p.cause_fall_damage(self.w, distance as f64, multiplier as f64, Cause::Fall);
    }
    fn bounding_box(&self) -> Aabb {
        self.p.bbox()
    }
    fn is_stepping_carefully(&self) -> bool {
        self.p.keys.shift
    }
    fn is_creative_flying(&self) -> bool {
        self.p.flying && self.p.mode == crate::player::GameMode::Creative
    }
    fn hurt(&mut self, cause: Cause, amount: f32) -> bool {
        self.p.harm(self.w, cause, amount)
    }
}

/// 生物，从 [`Mobs`] 里拿出来正在更新的那一只。
pub(crate) struct MobInside<'a> {
    pub mobs: &'a mut Mobs,
    pub v: &'a dyn View,
    pub m: &'a mut Mob,
    pub predicting: bool,
}

impl InsideEntity for MobInside<'_> {
    fn type_name(&self) -> &str {
        self.m.kind.spec().name
    }
    fn is_player(&self) -> bool {
        false
    }
    fn tick_count(&self) -> u64 {
        self.mobs.tick_count()
    }
    fn delta_movement(&self) -> DVec3 {
        self.m.vel
    }
    fn set_delta_movement(&mut self, v: DVec3) {
        self.m.vel = v;
    }
    fn jumping(&self) -> bool {
        false
    }
    fn fall_distance(&self) -> f32 {
        self.m.fall
    }
    fn set_fall_distance(&mut self, d: f32) {
        self.m.fall = d;
    }
    fn play_sound(&mut self, name: &'static str, volume: f32, pitch: f32) {
        self.mobs.out.cry(self.m.pos, name, volume, pitch);
    }
    fn cause_fall_damage(&mut self, distance: f32, multiplier: f32) {
        self.mobs.fall_damage(self.v, self.m, distance, multiplier);
    }
    fn bounding_box(&self) -> Aabb {
        self.m.bbox()
    }
    fn is_stepping_carefully(&self) -> bool {
        false
    }
    fn ignite_for_ticks(&mut self, ticks: i16) -> bool {
        if self.predicting || !self.m.alive() || self.m.fire_immune() {
            return false;
        }
        self.m.ignite(ticks);
        true
    }
    fn hurt(&mut self, cause: Cause, amount: f32) -> bool {
        // 真的受了的都会重新开始无敌时间，伤害改成 0 的也一样
        let (health, invul) = (self.m.health, self.m.invul);
        self.mobs.wound(self.v, self.m, cause, amount);
        self.m.health < health || self.m.invul > invul
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(_: &mut InsideCtx) {}
    fn b(_: &mut InsideCtx) {}

    /// 按方块登记的只换那一个方块的回调，别的模组按标签去掉的碰撞不动（openspec 变更 bridge-hooks，design.md D9）。
    #[test]
    fn one_block_after_a_tag() {
        let mut r = world::blocks::Builder::vanilla().finish().unwrap();
        let index = |r: &Registry, n: &str| r.blocks.iter().position(|b| b.name == n).unwrap();
        let (white, red, stone) = (index(&r, "white_wool"), index(&r, "red_wool"), index(&r, "stone"));
        let list = [
            Entry { mod_id: "x", which: Which::Tag { tag: "minecraft:wool".into(), passable: true }, f: a },
            Entry { mod_id: "y", which: Which::Block(white as u16), f: b },
        ];
        let t = table(&list, &mut r).unwrap();
        let is = |i: usize, f: EntityInsideFn| t[i].is_some_and(|g| std::ptr::fn_addr_eq(g, f));
        assert!(is(white, b) && is(red, a) && t[stone].is_none());
        let has = |i: usize, f: u32| r.states[r.blocks[i].base as usize].flag(f);
        assert!(has(white, flag::PASSABLE) && has(red, flag::PASSABLE));
        assert!(has(white, flag::INSIDE) && !has(red, flag::INSIDE), "按标签登记的不带 INSIDE，生物照原来的时候调");
        assert!(table(&[], &mut r).unwrap().is_empty(), "没有登记时表是空的，每刻不用查");
    }
}
