//! 霜冰：冰霜行者踩出来的（openspec 变更 enchantment-effects design.md D8）。没有物品。
//!
//! 照抄原版 26.3 net/minecraft/world/level/block/FrostedIceBlock.java，数值照 Blocks.java
//! 改动：挖掉以后变水由引擎按 `IceBlock` 做；没有下界，不看 `water_evaporates`。

use modapi::dir::vec;
use modapi::{BlockBehaviour, BlockCtx, BlockId, BlockProps, IVec3, Property, Registrar, SoundType, reg};

/// 26.3 `MapColor.ICE`。
const ICE: u8 = 5;

struct FrostedIce;

fn frosted(s: BlockId) -> bool {
    reg().block(s).name == "frosted_ice"
}

fn age(s: BlockId) -> i32 {
    reg().get(s, "age").and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// `Mth.nextInt`
fn between(c: &mut BlockCtx, min: i32, max: i32) -> u64 {
    (min + c.random(max - min + 1)) as u64
}

fn fewer_neighbours_than(c: &BlockCtx, p: IVec3, limit: usize) -> bool {
    (0..6).filter(|&d| frosted(c.get(p + vec(d)))).count() < limit
}

fn melt(c: &mut BlockCtx, p: IVec3) {
    c.set(p, reg().default_of("water").expect("引擎有水"));
}

/// 返回化没化掉。
fn slightly_melt(c: &mut BlockCtx, p: IVec3, s: BlockId) -> bool {
    let age = age(s);
    if age < 3 {
        // UPDATE_CLIENTS
        c.set_block(p, reg().with(s, "age", &(age + 1).to_string()), 2);
        return false;
    }
    melt(c, p);
    true
}

impl BlockBehaviour for FrostedIce {
    fn on_place(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, _: BlockId) {
        let delay = between(c, 60, 120);
        c.schedule(pos, delay);
    }

    fn tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        if c.random(3) == 0 || fewer_neighbours_than(c, pos, 4) {
            let dampening = reg().state(state).dampen as i32;
            if c.edits().light(pos) as i32 > 11 - age(state) - dampening && slightly_melt(c, pos, state) {
                for d in 0..6 {
                    let q = pos + vec(d);
                    let s = c.get(q);
                    if frosted(s) && !slightly_melt(c, q, s) {
                        let delay = between(c, 20, 40);
                        c.schedule(q, delay);
                    }
                }
                return;
            }
        }
        let delay = between(c, 20, 40);
        c.schedule(pos, delay);
    }

    /// 这块没了，旁边没几个邻居的霜冰跟着化掉。原版写在 `neighborChanged` 里，认变之前是不是霜冰；引擎的那个钩子不给变之前是什么。
    fn affect_neighbors_after_removal(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3) {
        for d in 0..6 {
            let q = pos + vec(d);
            if frosted(c.get(q)) && fewer_neighbours_than(c, q, 2) {
                melt(c, q);
            }
        }
    }
}

pub fn register(r: &mut Registrar) {
    let props = BlockProps::of().map_color(ICE).friction(0.98).strength(0.5, 0.5).sound(SoundType::GLASS).no_occlusion().never_conducts();
    let props = props.extends("FrostedIceBlock>IceBlock>HalfTransparentBlock>Block>BlockBehaviour").prop(Property::int("age", 0, 3)).default_value("age", "0");
    r.block("frosted_ice", props, FrostedIce);
}
