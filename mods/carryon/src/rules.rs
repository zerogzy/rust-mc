//! 什么搬得动、搬着多慢、放下时哪些状态照旧（openspec 变更 carryon-logic，design.md D6）。
//!
//! 照 Carry On 2.12.4 的 `tschipp/carryon/common/carry/PickupHandler`、`PlacementHandler`、`CarryOnCommon#potionLevel`。
//! 改动：黑名单、白名单这些还没有效果（mod-config-commands design.md D5 的清单），"占几格的搬不动"按方块的类判断；
//! 方块有多重原件看 NBT 有多长，这里按里面有几格东西估；缓慢效果换成移动速度的修饰符，每级 15%。

use crate::data::Carry;
use modapi::{BlockId, Mob, has_block_entity, reg};

/// 搬运的数值，从 `carryon-common.toml` 读（[`crate::config::Common::rules`]）。
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// 离多近才抱得动（格，量到脚底）。
    pub max_distance: f64,
    /// 生存模式抱得动的动物最宽、最高多少。
    pub max_entity_width: f64,
    pub max_entity_height: f64,
    pub block_slowness_multiplier: f64,
    pub entity_slowness_multiplier: f64,
    /// 最多摞几只。
    pub max_entity_stack_limit: usize,
    /// 里面的东西越多越慢；关掉时固定 1 级。
    pub heavy_tiles: bool,
    /// 没有方块实体的也能搬。
    pub pickup_all_blocks: bool,
    pub slowness_in_creative: bool,
    /// 越大越慢；关掉时固定 1 级。
    pub heavy_entities: bool,
    pub stackable_entities: bool,
    /// 大的不能摞在小的上面。
    pub entity_size_matters_stacking: bool,
    pub pickup_unbreakable_blocks: bool,
}

/// 搬着它，移动速度加几成（负的）；没搬东西是 0。
pub fn slowness(carry: &Carry, r: &Rules, creative: bool) -> f32 {
    if creative && !r.slowness_in_creative {
        return 0.0;
    }
    let (level, times) = match carry {
        Carry::None => return 0.0,
        // 原版看 NBT 有多长，差不多十一格东西一级
        Carry::Block(b) if r.heavy_tiles => (b.entity.as_ref().map_or(0, |b| b.items.iter().flatten().count() * 45 / 500), r.block_slowness_multiplier),
        Carry::Block(_) => (1, r.block_slowness_multiplier),
        Carry::Entity(m) if r.heavy_entities => ((m.0.width() * m.0.height()) as usize, r.entity_slowness_multiplier),
        Carry::Entity(_) => (1, r.entity_slowness_multiplier),
    };
    let level = ((level as f64 * times) as usize).min(4);
    -0.15 * (level + 1) as f32
}

/// 这种方块抱不抱得动：存着东西的才行；门、床这种一件占几格的不行。
pub fn movable(id: BlockId, creative: bool, r: &Rules) -> bool {
    let b = reg().block(id);
    let many = b.is("AbstractBedBlock") || b.is("DoorBlock") || b.is("DoublePlantBlock") || b.is("MovingPistonBlock") || b.has("half") && !b.is("TrapDoorBlock") || reg().tag(id, "carryon:block_blacklist");
    (r.pickup_all_blocks || b.is("BaseEntityBlock") || has_block_entity(id)) && !many && (creative || b.hardness >= 0.0 || r.pickup_unbreakable_blocks)
}

/// 多大的动物抱得动（创造不限）。
pub fn light_enough(m: &Mob, creative: bool, r: &Rules) -> bool {
    creative || m.width() <= r.max_entity_width && m.height() <= r.max_entity_height
}

/// 放下时照新位置来的属性，别的（亮着没、蜜有多满、塞了几本书）照旧。
const FRESH: [&str; 21] = [
    "facing", "axis", "type", "face", "rotation", "waterlogged", "north", "east", "south", "west", "up", "down", "attachment", "attached", "hanging", "half", "shape", "bottom", "distance", "enabled", "orientation",
];

/// 放下去是什么状态：`fresh` 是照新位置算出来的，`old` 是搬起来时的。
pub fn placed_state(old: BlockId, fresh: BlockId) -> BlockId {
    let r = reg();
    if r.block(fresh).name != r.block(old).name {
        return fresh;
    }
    let keep = r.block(old).props.iter().filter(|q| !FRESH.contains(&q.name));
    keep.fold(fresh, |to, q| r.get(old, q.name).map_or(to, |v| r.with(to, q.name, v)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use modapi::{BlockSnapshot, Stack};
    use std::sync::Arc;

    fn defaults() -> Rules {
        Rules {
            max_distance: 2.5,
            max_entity_width: 1.5,
            max_entity_height: 2.5,
            block_slowness_multiplier: 1.0,
            entity_slowness_multiplier: 1.0,
            max_entity_stack_limit: 10,
            heavy_tiles: true,
            pickup_all_blocks: false,
            slowness_in_creative: true,
            heavy_entities: true,
            stackable_entities: true,
            entity_size_matters_stacking: true,
            pickup_unbreakable_blocks: false,
        }
    }

    #[test]
    fn what_can_be_carried() {
        let d = |n: &str| reg().default_of(n).expect(n);
        for n in ["chest", "furnace", "barrel", "hopper", "beehive", "oak_sign", "shulker_box", "dispenser", "campfire"] {
            assert!(movable(d(n), false, &defaults()), "{n}");
        }
        for n in ["stone", "red_bed", "oak_door", "oak_log", "grass_block", "moving_piston"] {
            assert!(!movable(d(n), false, &defaults()), "{n}");
        }
        // pickupAllBlocks、pickupUnbreakableBlocks；占几格的照旧不行
        let all = Rules { pickup_all_blocks: true, ..defaults() };
        assert!(movable(d("stone"), false, &all) && !movable(d("oak_door"), false, &all) && !movable(d("bedrock"), false, &all));
        assert!(movable(d("bedrock"), true, &all) && movable(d("bedrock"), false, &Rules { pickup_unbreakable_blocks: true, ..all }));
        let full = modapi::BlockEntity { items: vec![Stack::named("stone", 64); 27], ..Default::default() };
        let light = slowness(&Carry::Block(BlockSnapshot { state: d("chest"), entity: None }), &defaults(), false);
        let full = Carry::Block(BlockSnapshot { state: d("chest"), entity: Some(Arc::new(full)) });
        let heavy = slowness(&full, &defaults(), false);
        assert!((light + 0.15).abs() < 1e-5 && (heavy + 0.45).abs() < 1e-5);
        // heavyTiles 关了固定 1 级（慢 0.30），倍数照样乘，最多 4 级（慢 0.75）
        let flat = Rules { heavy_tiles: false, ..defaults() };
        assert!((slowness(&full, &flat, false) + 0.30).abs() < 1e-5);
        assert!((slowness(&full, &Rules { block_slowness_multiplier: 100.0, ..flat }, false) + 0.75).abs() < 1e-5);
    }

    /// 亮着的熔炉朝向照新的，亮着照旧。
    #[test]
    fn facing_is_fresh_and_lit_is_kept() {
        let r = reg();
        let new = r.with(r.default_of("furnace").unwrap(), "facing", "west");
        let old = r.with(r.with(new, "facing", "east"), "lit", "true");
        let to = placed_state(old, new);
        assert_eq!((r.get(to, "facing"), r.get(to, "lit")), (Some("west"), Some("true")));
    }
}
