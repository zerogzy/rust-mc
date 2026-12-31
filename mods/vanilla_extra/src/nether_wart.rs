//! 地狱疣和它要种在上面的灵魂沙（openspec 变更 vanilla-extra-brewing，design.md D7），灵魂土（vanilla-extra-soul-soil，D1）。
//!
//! 照抄原版 26.3 net/minecraft/world/level/block/NetherWartBlock.java、SoulSandBlock.java，数值照 Blocks.java

use modapi::dir::{DOWN, vec};
use modapi::{AIR, BlockBehaviour, BlockCtx, BlockId, BlockProps, BlockView, Box6, IVec3, ItemKey, ItemProps, Property, Push, Registrar, SoundType, StateView, UPDATE_CLIENTS, reg};

const MAX_AGE: u8 = 3;
/// `MapColor.COLOR_RED`。
const RED: u8 = 28;
/// `MapColor.COLOR_BROWN`。
const BROWN: u8 = 26;

struct NetherWart;

fn age(s: Option<&str>) -> u8 {
    s.and_then(|a| a.parse().ok()).unwrap_or(0)
}

impl BlockBehaviour for NetherWart {
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        vec![[0.0, 0.0, 0.0, 1.0, f32::from(5 + age(s.get("age")) * 3) / 16.0, 1.0]]
    }

    fn can_survive(&self, v: &BlockView, _: BlockId, p: IVec3) -> bool {
        reg().tag(v.get(p + vec(DOWN)), "supports_nether_wart")
    }

    fn update_shape(&self, v: &BlockView, id: BlockId, p: IVec3, _: usize, _: BlockId) -> BlockId {
        if self.can_survive(v, id, p) { id } else { AIR }
    }

    fn random_tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        let age = age(reg().get(id, "age"));
        if age < MAX_AGE && c.random(10) == 0 {
            c.set_block(p, reg().with(id, "age", ["1", "2", "3"][age as usize]), UPDATE_CLIENTS);
        }
    }
}

/// 碰撞箱 14/16 高，轮廓是整格。
struct SoulSand;

impl BlockBehaviour for SoulSand {
    fn collision_shape(&self, _: &StateView) -> Vec<Box6> {
        vec![[0.0, 0.0, 0.0, 1.0, 14.0 / 16.0, 1.0]]
    }
}

struct SoulSoil;

impl BlockBehaviour for SoulSoil {}

/// 登记这三种方块，返回地狱疣的物品。地狱疣的物品就是种子，名字仍是物品的（`createBlockItemWithCustomItemName`）。
pub fn register(r: &mut Registrar) -> ItemKey {
    let sand = BlockProps::of().map_color(BROWN).instrument("cow_bell").strength(0.5, 0.5).speed_factor(0.4).sound(SoundType::SOUL_SAND).full_support();
    let sand = r.block("soul_sand", sand, SoulSand);
    let sand = r.block_item(sand, ItemProps::of());
    r.vanilla_tab_insert_before("natural_blocks", "minecraft:bone_block", sand);
    let soil = r.block("soul_soil", BlockProps::of().map_color(BROWN).strength(0.5, 0.5).sound(SoundType::SOUL_SOIL).full_support(), SoulSoil);
    let soil = r.block_item(soil, ItemProps::of());
    r.vanilla_tab_insert_before("natural_blocks", "minecraft:bone_block", soil);
    let props = BlockProps::of().map_color(RED).no_collision().random_ticks().sound(SoundType::NETHER_WART).push_reaction(Push::Pop);
    let block = r.block("nether_wart", props.prop(Property::of("age", &["0", "1", "2", "3"])), NetherWart);
    let item = r.block_item(block, ItemProps::of().compostable(0.65));
    r.vanilla_tab_insert_before("natural_blocks", "minecraft:lily_pad", item);
    item
}
