//! 远古城市用的方块，属性和行为对照 26.3 Blocks、SoulFireBlock、LanternBlock、MagmaBlock。

use modapi::dir::{DOWN, vec};
use modapi::{AIR, BlockBehaviour, BlockCtx, BlockId, BlockProps, BlockView, Box6, Cause, FluidState, IVec3, InsideCtx, InsideEntity, ItemProps, Property, Push, Registrar, SoundType, StateView, reg};

struct SoulFire;

impl BlockBehaviour for SoulFire {
    fn shape(&self, _: &StateView) -> Vec<Box6> {
        vec![[0.0, 0.0, 0.0, 1.0, 1.0 / 16.0, 1.0]]
    }

    fn can_survive(&self, v: &BlockView, _: BlockId, p: IVec3) -> bool {
        reg().tag(v.get(p + vec(DOWN)), "soul_fire_base_blocks")
    }

    fn update_shape(&self, v: &BlockView, state: BlockId, p: IVec3, _: usize, _: BlockId) -> BlockId {
        if self.can_survive(v, state, p) { state } else { AIR }
    }

    fn on_place(&self, c: &mut BlockCtx, state: BlockId, p: IVec3, old: BlockId) {
        if !reg().same_block(state, old) && !self.can_survive(&c.view(), state, p) {
            c.set(p, AIR);
        }
    }
}

fn soul_fire_inside(c: &mut InsideCtx) {
    // 玩家由自己的方块接触流程处理，包含负数着火计时。
    if !c.entity.is_player() && c.entity.ignite_for_ticks(160) {
        c.entity.hurt(Cause::InFire, 2.0);
    }
}

struct Lantern;

impl BlockBehaviour for Lantern {
    fn get_fluid_state(&self, state: &StateView) -> FluidState {
        if state.bool("waterlogged") { FluidState::Water } else { FluidState::Empty }
    }

    fn shape(&self, state: &StateView) -> Vec<Box6> {
        let y = if state.bool("hanging") { 1.0 } else { 0.0 };
        vec![
            [5.0, y, 5.0, 11.0, y + 7.0, 11.0].map(|n| n / 16.0),
            [6.0, y + 7.0, 6.0, 10.0, y + 9.0, 10.0].map(|n| n / 16.0),
        ]
    }
}

struct Basalt;
impl BlockBehaviour for Basalt {}

struct Magma;

impl BlockBehaviour for Magma {
    fn step_on(&self, entity: &mut dyn InsideEntity, _: BlockId, _: IVec3) {
        // 免火生物在受伤入口按伤害来源排除。
        if !entity.is_stepping_carefully() {
            entity.hurt(Cause::HotFloor, 1.0);
        }
    }
}

const LANTERN: SoundType = SoundType {
    break_sound: "block.lantern.break", step: "block.lantern.step", place: "block.lantern.place", hit: "block.lantern.hit", volume: 1.0, pitch: 1.0,
};
const BASALT: SoundType = SoundType {
    break_sound: "block.basalt.break", step: "block.basalt.step", place: "block.basalt.place", hit: "block.basalt.hit", volume: 1.0, pitch: 1.0,
};

pub fn register(r: &mut Registrar) {
    let fire = BlockProps::of().map_color(17).replaceable().no_collision().strength(0.0, 0.0).light_level(10).sound(SoundType::WOOL).push_reaction(Push::Pop);
    let fire = r.block("soul_fire", fire, SoulFire);
    r.entity_inside_block(fire, soul_fire_inside);
    let lantern = BlockProps::of()
        .map_color(6).strength(3.5, 3.5).sound(LANTERN).light_level(10).no_occlusion().push_reaction(Push::Pop)
        .engine_class("LanternBlock>Block>BlockBehaviour").prop(Property::bool("hanging")).prop(Property::bool("waterlogged"));
    let lantern = r.block("soul_lantern", lantern, Lantern);
    let item = r.block_item(lantern, ItemProps::of());
    r.vanilla_tab_accept("functional_blocks", item);

    let rock = || BlockProps::of().instrument("basedrum").requires_correct_tool_for_drops();
    let basalt = rock().map_color(29).strength(1.25, 4.2).sound(BASALT)
        .engine_class("RotatedPillarBlock>Block>BlockBehaviour").prop(Property::of("axis", &["x", "y", "z"])).default_value("axis", "y");
    let basalt = r.block("polished_basalt", basalt, Basalt);
    let item = r.block_item(basalt, ItemProps::of());
    r.vanilla_tab_accept("building_blocks", item);
    let magma = r.block("magma_block", rock().map_color(35).light_level(3).strength(0.5, 0.5), Magma);
    let item = r.block_item(magma, ItemProps::of());
    r.vanilla_tab_accept("natural_blocks", item);
    r.vanilla_tab_accept("functional_blocks", item);

    let charge = r.item("fire_charge", ItemProps::of());
    r.vanilla_tab_accept("tools_and_utilities", charge);
}
