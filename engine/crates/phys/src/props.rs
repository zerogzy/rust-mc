//! 方块的物理属性：质量、浮力体积、摩擦、弹性。
//!
//! 数值照 Sable 的 `data/sable/physics_block_properties/*.json` 和它的方块标签：
//! - 质量（单位：1 = 一格水的质量）：普通 1.0、轻（木头）0.5、超轻（羊毛、树叶、栅栏门窗等）0.25、
//!   重（石头类）2.0、超重（金属块、铁砧）4.0、基岩 1000；双层台阶质量翻倍。
//! - 浮力体积：台阶、楼梯 0.5；栅栏、门、活板门、地毯、梯子、灯笼等 0.25；双层台阶 1.0；其余 1.0。
//! - 摩擦（乘数）：冰 0.0、泥 0.25、砂轮 0.05、灵魂沙/蜂蜜块/仙人掌 1.65，其余 1.0。
//! - 弹性：黏液块 0.5，其余 0。
//!
//! 和 Sable 的不同：项目的方块表只有原版标签（不带 `c:` 通用标签），石头类、金属块按名字认。
//! 没有碰撞箱的方块（花、火把、铁轨）质量取 0.05、浮力体积 0，免得一船装饰拉低手感。

use std::sync::LazyLock;
use world::blocks::reg;
use world::{AIR, BlockId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockPhys {
    pub mass: f32,
    /// 排开水的体积（格³），浮力用。
    pub volume: f32,
    pub friction: f32,
    pub restitution: f32,
}

impl BlockPhys {
    pub const NONE: Self = Self { mass: 0.0, volume: 0.0, friction: 1.0, restitution: 0.0 };

    /// 这一格算不算物体的一部分（有质量）。
    #[inline]
    pub fn solid(&self) -> bool {
        self.mass > 0.0
    }
}

static TABLE: LazyLock<Vec<BlockPhys>> = LazyLock::new(|| (0..reg().states.len() as BlockId).map(compute).collect());

static WATER: LazyLock<Vec<u8>> = LazyLock::new(|| {
    (0..reg().states.len() as BlockId)
        .map(|id| {
            let st = reg().state(id);
            if st.water() { st.fluid_amount().clamp(1, 8) } else { 0 }
        })
        .collect()
});

/// 方块里的水量（0 = 没有水；1～8，静止水源和含水方块是 8）。水面高出格子底 量/9 格，上面还有水时是满格。
#[inline]
pub fn water(id: BlockId) -> u8 {
    WATER.get(id as usize).copied().unwrap_or(0)
}

/// 查一个方块状态的物理属性。
#[inline]
pub fn of(id: BlockId) -> BlockPhys {
    TABLE.get(id as usize).copied().unwrap_or_else(|| compute(id))
}

const HEAVY_NAMES: &[&str] = &[
    "stone", "granite", "diorite", "andesite", "deepslate", "cobbled_deepslate", "tuff", "calcite", "cobblestone",
    "mossy_cobblestone", "blackstone", "basalt", "smooth_basalt", "polished_basalt", "obsidian", "crying_obsidian",
];

const SUPER_HEAVY_NAMES: &[&str] = &[
    "iron_block", "gold_block", "diamond_block", "emerald_block", "lapis_block", "redstone_block", "coal_block",
    "netherite_block", "raw_iron_block", "raw_gold_block", "raw_copper_block", "amethyst_block", "quartz_block",
    "heavy_core",
];

const SUPER_LIGHT_TAGS: &[&str] = &[
    "wool", "wooden_slabs", "wooden_stairs", "fences", "fence_gates", "trapdoors", "doors", "wool_carpets", "leaves",
    "saplings", "candles",
];

const SUPER_LIGHT_NAMES: &[&str] = &[
    "ladder", "iron_bars", "chain", "iron_chain", "cocoa", "lily_pad", "big_dripleaf", "turtle_egg", "moss_carpet",
    "snow", "bamboo", "sea_pickle", "lightning_rod", "flower_pot", "end_rod", "lantern", "soul_lantern", "repeater",
    "comparator",
];

/// Sable 的 `normal_slabs`：这些石质台阶按普通（1.0）算，不跟着 `slabs` 标签变轻。
const NORMAL_SLABS: &[&str] = &[
    "stone_slab", "cobblestone_slab", "mossy_cobblestone_slab", "granite_slab", "diorite_slab", "andesite_slab",
    "cobbled_deepslate_slab", "tuff_slab", "blackstone_slab",
];

const LIGHT_TAGS: &[&str] = &["planks", "logs", "slabs", "stairs", "bamboo_blocks"];
const LIGHT_NAMES: &[&str] = &["piston_head", "barrel", "chest", "trapped_chest"];

const QUARTER_TAGS: &[&str] = &["fences", "fence_gates", "trapdoors", "doors", "wool_carpets", "candles"];
const QUARTER_NAMES: &[&str] = &[
    "ladder", "iron_bars", "cocoa", "moss_carpet", "bamboo", "sea_pickle", "chain", "iron_chain", "lightning_rod",
    "flower_pot", "end_rod", "lantern", "soul_lantern", "repeater", "comparator",
];

fn compute(id: BlockId) -> BlockPhys {
    if id == AIR {
        return BlockPhys::NONE;
    }
    let r = reg();
    let st = r.state(id);
    if st.fluid_amount() > 0 && r.collision(id).is_empty() {
        // 纯流体（水、岩浆）不是物体的一部分。含水方块照常算。
        return BlockPhys::NONE;
    }
    let block = r.block(id);
    let name = block.name.strip_prefix("").unwrap_or(block.name);
    let tag = |t: &str| r.tag(id, t);
    let pane = name.ends_with("glass_pane") || name == "glass_pane";

    let double = r.get(id, "type") == Some("double");
    let collides = !r.collision(id).is_empty();

    let class_mass = if name == "bedrock" {
        1000.0
    } else if tag("anvil") || SUPER_HEAVY_NAMES.contains(&name) {
        4.0
    } else if SUPER_LIGHT_TAGS.iter().any(|t| tag(t)) || SUPER_LIGHT_NAMES.contains(&name) || pane {
        // Sable 的超轻优先级最高（priority 1001），木台阶、木楼梯在这里。
        0.25
    } else if NORMAL_SLABS.contains(&name) {
        1.0
    } else if HEAVY_NAMES.contains(&name) {
        2.0
    } else if LIGHT_TAGS.iter().any(|t| tag(t)) || LIGHT_NAMES.contains(&name) {
        0.5
    } else {
        1.0
    };

    let volume = if !collides {
        0.0
    } else if double {
        1.0
    } else if tag("slabs") || tag("stairs") {
        0.5
    } else if QUARTER_TAGS.iter().any(|t| tag(t)) || QUARTER_NAMES.contains(&name) || pane {
        0.25
    } else {
        1.0
    };

    let mass = if !collides { 0.05 } else if double { class_mass * 2.0 } else { class_mass };

    let friction = if tag("ice") {
        0.0
    } else if name == "mud" {
        0.25
    } else if name == "grindstone" {
        0.05
    } else if matches!(name, "soul_sand" | "soul_soil" | "honey_block" | "cactus") {
        1.65
    } else {
        1.0
    };

    let restitution = if name == "slime_block" { 0.5 } else { 0.0 };

    BlockPhys { mass, volume, friction, restitution }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> BlockPhys {
        of(world::id_of(name).unwrap_or_else(|| panic!("没有方块 {name}")))
    }

    #[test]
    fn presets() {
        assert_eq!(p("air"), BlockPhys::NONE);
        assert_eq!(p("water"), BlockPhys::NONE);
        assert_eq!(p("dirt").mass, 1.0);
        assert_eq!(p("oak_planks").mass, 0.5);
        assert_eq!(p("oak_log").mass, 0.5);
        assert_eq!(p("stone").mass, 2.0);
        assert_eq!(p("iron_block").mass, 4.0);
        assert_eq!(p("white_wool").mass, 0.25);
        assert_eq!(p("oak_slab").mass, 0.25);
        assert_eq!(p("oak_slab").volume, 0.5);
        assert_eq!(p("stone_slab").mass, 1.0);
        assert_eq!(p("stone_slab[type=double]").mass, 2.0);
        assert_eq!(p("stone_slab[type=double]").volume, 1.0);
        assert_eq!(p("oak_fence").volume, 0.25);
        assert_eq!(p("ice").friction, 0.0);
        assert_eq!(p("slime_block").restitution, 0.5);
        assert_eq!(p("poppy").volume, 0.0);
        assert!(p("poppy").solid());
    }
}
