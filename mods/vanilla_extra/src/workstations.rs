//! 村民的工作方块里底层没有的九种（openspec 变更 vanilla-extra-workstations）。
//!
//! 照抄原版 26.3 net/minecraft/world/level/block/{SmokerBlock,BlastFurnaceBlock,LoomBlock,GrindstoneBlock,LecternBlock,
//! BrewingStandBlock,SmithingTableBlock}.java，数值照 Blocks.java、Items.java
//! 改动：烟熏炉、高炉用引擎的熔炉（design.md D1）；没有界面的右键只算“处理了”（D5）；讲台放不了书，没有
//! 方块实体（debt.md）。酿造台的方块实体和菜单在 `brewing.rs`，制图台的右键和菜单在 `cartography.rs`，织布机的菜单在 `loom.rs`。

use modapi::dir::{DIR_NAMES, DOWN, UP, opposite, vec};
use modapi::{
    Animate, BlockBehaviour, BlockCtx, BlockId, BlockKey, BlockProps, Box6, ComparatorCtx, DVec3, Hit, IVec3, Identifier, InteractionResult, ItemProps, MenuKey, Mirror, PlaceCtx, Player,
    Property, Push, Registrar, Rotation, Slot, SoundType, StateView, reg,
};

/// 26.3 `MapColor` 的编号。
const METAL: u8 = 6;
const STONE: u8 = 11;
const WOOD: u8 = 13;

/// `cookingFuel(COOKING_TIME_WOOD_BLOCKS)`。
const WOOD_FUEL: u16 = 300;

fn facing(s: BlockId) -> &'static str {
    reg().get(s, "facing").unwrap_or("north")
}

fn turned(s: BlockId, r: Rotation) -> BlockId {
    reg().with(s, "facing", r.rotate(facing(s)))
}

fn mirrored(s: BlockId, m: Mirror) -> BlockId {
    turned(s, m.rotation_of(facing(s)))
}

/// `getHorizontalDirection().getOpposite()`。
fn facing_player(c: &PlaceCtx) -> BlockId {
    reg().with(c.default, "facing", DIR_NAMES[opposite(c.horizontal_direction())])
}

/// `Block.box`：单位是 1/16 格。
fn px(b: [f32; 6]) -> Box6 {
    b.map(|v| v / 16.0)
}

/// 朝北的形状转到 `facing`（`Shapes.rotateHorizontal`）。
fn rotate_horizontal(north: &[Box6], facing: Option<&str>) -> Vec<Box6> {
    let turn = |&[x0, y0, z0, x1, y1, z1]: &Box6| match facing {
        Some("east") => [1.0 - z1, y0, x0, 1.0 - z0, y1, x1],
        Some("south") => [1.0 - x1, y0, 1.0 - z1, 1.0 - x0, y1, 1.0 - z0],
        Some("west") => [z0, y0, 1.0 - x1, z1, y1, 1.0 - x0],
        _ => [x0, y0, z0, x1, y1, z1],
    };
    north.iter().map(turn).collect()
}

fn vanilla(name: &str) -> Identifier {
    Identifier::parse(name).expect("写死的名字")
}

// ---------------- 烟熏炉、高炉 ----------------

/// 引擎的熔炉（`AbstractFurnaceBlock`），这里只有亮度、冒烟和声音。
#[derive(Clone, Copy, PartialEq)]
enum Furnace {
    Smoker,
    Blast,
}

impl BlockBehaviour for Furnace {
    /// 读多少由引擎的熔炉算（按三格装了多满）。
    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        true
    }

    /// `litBlockEmission(13)`。
    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        Some(if s.bool("lit") { 13 } else { 0 })
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }

    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        mirrored(state, mirror)
    }

    fn animates(&self) -> bool {
        true
    }

    fn animate_tick(&self, a: &mut Animate, state: BlockId, pos: IVec3) {
        if !reg().is(state, "lit", "true") {
            return;
        }
        let at = pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let sound = if *self == Self::Smoker { "minecraft:block.smoker.smoke" } else { "minecraft:block.blastfurnace.fire_crackle" };
        if a.random_float() < 0.1 {
            a.play_local_sound(vanilla(sound), at, 1.0, 1.0);
        }
        let off = match self {
            Self::Smoker => DVec3::Y * 1.1,
            Self::Blast => {
                let front = vec(modapi::dir::facing_of(state)).as_dvec3();
                let side = a.random_float() as f64 * 0.6 - 0.3;
                let up = a.random_float() as f64 * 9.0 / 16.0;
                front * 0.52 + DVec3::new(front.z.abs() * side, up, front.x.abs() * side)
            }
        };
        a.add_particle(vanilla("minecraft:smoke"), at + off, DVec3::ZERO);
    }
}

// ---------------- 没有界面的 ----------------

/// 原版右键开界面的，界面还没做：右键只算处理了，手里的方块放不上去（design.md D5）。
struct Table;

impl BlockBehaviour for Table {
    fn use_without_item(&self, _: &mut BlockCtx, _: BlockId, _: IVec3, _: &Player, _: Hit) -> InteractionResult {
        InteractionResult::Consume
    }
}

/// `FLETCHING_TABLE` 在原版里就是普通的 `Block`。
struct FletchingTable;

impl BlockBehaviour for FletchingTable {}

/// `LoomBlock`。
struct Loom(MenuKey);

impl BlockBehaviour for Loom {
    fn use_without_item(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, _: &Player, _: Hit) -> InteractionResult {
        c.open_menu(pos, self.0);
        InteractionResult::Success
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(facing_player(c))
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }

    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        mirrored(state, mirror)
    }
}

/// `GrindstoneBlock`。`canSurvive` 恒真，所以哪儿都放得下，贴着的方块没了也不掉。
struct Grindstone;

impl Grindstone {
    /// 贴墙朝北的：轮子、左右两条腿。
    const NORTH: [[f32; 6]; 5] = [
        [4.0, 2.0, 0.0, 12.0, 14.0, 12.0],
        [2.0, 6.0, 7.0, 4.0, 10.0, 16.0],
        [2.0, 5.0, 3.0, 4.0, 11.0, 9.0],
        [12.0, 6.0, 7.0, 14.0, 10.0, 16.0],
        [12.0, 5.0, 3.0, 14.0, 11.0, 9.0],
    ];
}

impl BlockBehaviour for Grindstone {
    fn use_without_item(&self, _: &mut BlockCtx, _: BlockId, _: IVec3, _: &Player, _: Hit) -> InteractionResult {
        InteractionResult::Consume
    }

    /// `FaceAttachedHorizontalDirectionalBlock.getStateForPlacement`：最靠近视线的方向就站得住。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let look = c.nearest_looking_directions()[0];
        let (face, facing) = match look {
            UP => ("ceiling", c.horizontal_direction()),
            DOWN => ("floor", c.horizontal_direction()),
            d => ("wall", opposite(d)),
        };
        Some(reg().with(reg().with(c.default, "face", face), "facing", DIR_NAMES[facing]))
    }

    /// `Shapes.rotateAttachFace`。
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        let north = Self::NORTH.map(px).map(|[x0, y0, z0, x1, y1, z1]| match s.get("face") {
            // BLOCK_ROT_X_270：腿（z = 1 那头）朝下
            Some("floor") => [x0, 1.0 - z1, y0, x1, 1.0 - z0, y1],
            // BLOCK_ROT_X_90 再 BLOCK_ROT_Y_180：腿朝上
            Some("ceiling") => [1.0 - x1, z0, y0, 1.0 - x0, z1, y1],
            _ => [x0, y0, z0, x1, y1, z1],
        });
        rotate_horizontal(&north, s.get("facing"))
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }

    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        mirrored(state, mirror)
    }
}

/// `BrewingStandBlock`。
struct BrewingStand {
    menu: MenuKey,
}

impl BlockBehaviour for BrewingStand {
    fn use_without_item(&self, c: &mut BlockCtx, _: BlockId, p: IVec3, _: &Player, _: Hit) -> InteractionResult {
        c.open_menu(p, self.menu);
        InteractionResult::Success
    }

    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        true
    }

    fn get_analog_output_signal(&self, c: &ComparatorCtx, _: BlockId, p: IVec3, _: usize) -> u8 {
        c.signal_from_container(p)
    }

    fn shape(&self, _: &StateView) -> Vec<Box6> {
        vec![px([7.0, 2.0, 7.0, 9.0, 14.0, 9.0]), px([1.0, 0.0, 1.0, 15.0, 2.0, 15.0])]
    }

    fn animates(&self) -> bool {
        true
    }

    fn animate_tick(&self, a: &mut Animate, _: BlockId, pos: IVec3) {
        let x = 0.4 + a.random_float() as f64 * 0.2;
        let y = 0.7 + a.random_float() as f64 * 0.3;
        let z = 0.4 + a.random_float() as f64 * 0.2;
        a.add_particle(vanilla("minecraft:smoke"), pos.as_dvec3() + DVec3::new(x, y, z), DVec3::ZERO);
    }
}

// ---------------- 讲台 ----------------

/// `LecternBlock`，还放不了书。
struct Lectern;

impl Lectern {
    fn powered(state: BlockId) -> u8 {
        if reg().is(state, "powered", "true") { 15 } else { 0 }
    }
}

impl BlockBehaviour for Lectern {
    /// 主手空着时不算处理，轮到副手；别的交给空手处理。
    fn use_item_on(&self, _: &mut BlockCtx, stack: Slot, _: BlockId, _: IVec3, _: &Player, _: Hit) -> InteractionResult {
        // 副手空着时引擎不来问
        if stack.is_none() { InteractionResult::Pass } else { InteractionResult::TryEmptyHand }
    }

    fn use_shape_for_light_occlusion(&self, _: &StateView) -> bool {
        true
    }

    /// 空讲台：`InteractionResult.CONSUME`。
    fn use_without_item(&self, _: &mut BlockCtx, _: BlockId, _: IVec3, _: &Player, _: Hit) -> InteractionResult {
        InteractionResult::Consume
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(facing_player(c))
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        let top = [
            [0.0, 10.0, 1.0, 16.0, 14.0, 5.333_333],
            [0.0, 12.0, 5.333_333, 16.0, 16.0, 9.666_667],
            [0.0, 14.0, 9.666_667, 16.0, 18.0, 14.0],
        ];
        let mut out = rotate_horizontal(&top.map(px), s.get("facing"));
        out.extend(self.collision_shape(s));
        out
    }

    fn collision_shape(&self, _: &StateView) -> Vec<Box6> {
        vec![px([0.0, 0.0, 0.0, 16.0, 2.0, 16.0]), px([4.0, 2.0, 4.0, 12.0, 14.0, 12.0])]
    }

    fn occlusion_shape(&self, s: &StateView) -> Vec<Box6> {
        self.collision_shape(s)
    }

    /// 没有书时比较器读到 0（方法的默认值），不会去读弱信号。
    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        true
    }

    fn is_signal_source(&self, _: &StateView) -> bool {
        true
    }

    fn get_signal(&self, _: &ComparatorCtx, state: BlockId, _: IVec3, _: usize) -> u8 {
        Self::powered(state)
    }

    /// 只有下面那一格（从它看讲台在上面）。
    fn get_direct_signal(&self, _: &ComparatorCtx, state: BlockId, _: IVec3, direction: usize) -> u8 {
        if direction == UP { Self::powered(state) } else { 0 }
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }

    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        mirrored(state, mirror)
    }
}

// ---------------- 登记 ----------------

fn horizontal() -> Property {
    Property::of("facing", &["north", "south", "west", "east"])
}

/// 默认是 false 的布尔属性。
fn off(p: BlockProps, name: &'static str) -> BlockProps {
    p.prop(Property::bool(name)).default_value(name, "false")
}

/// 木头的五种。
fn wooden() -> BlockProps {
    BlockProps::of().map_color(WOOD).instrument("bass").strength(2.5, 2.5).sound(SoundType::WOOD).ignited_by_lava()
}

fn furnace(class: &'static str) -> BlockProps {
    let p = BlockProps::of().map_color(STONE).instrument("basedrum").requires_correct_tool_for_drops().strength(3.5, 3.5).push_reaction(Push::Block);
    off(p.engine_class(class).prop(horizontal()), "lit")
}

/// 次序照 `CreativeModeTabs` 的功能方块页。
pub fn register(r: &mut Registrar) {
    let add = |r: &mut Registrar, block: BlockKey, fuel: u16| {
        let props = if fuel > 0 { ItemProps::of().cooking_fuel(fuel) } else { ItemProps::of() };
        let item = r.block_item(block, props);
        r.vanilla_tab_accept("functional_blocks", item);
        item
    };
    let menu = crate::cartography::menu(r);
    crate::client::cartography::register(r, menu);
    let b = r.block("cartography_table", wooden(), crate::cartography::CartographyTable(menu));
    add(r, b, WOOD_FUEL);
    let b = r.block("fletching_table", wooden(), FletchingTable);
    add(r, b, WOOD_FUEL);
    let b = r.block("smithing_table", wooden(), Table);
    add(r, b, WOOD_FUEL);
    let props = BlockProps::of().map_color(METAL).strength(2.0, 6.0).sound(SoundType::STONE).requires_correct_tool_for_drops().push_reaction(Push::Block);
    let b = r.block("grindstone", props.prop(Property::of("face", &["floor", "wall", "ceiling"])).default_value("face", "wall").prop(horizontal()), Grindstone);
    add(r, b, 0);
    let menu = crate::loom::menu(r);
    crate::client::loom::register(r, menu);
    let b = r.block("loom", wooden().prop(horizontal()), Loom(menu));
    add(r, b, WOOD_FUEL);
    let b = r.block("smoker", furnace("SmokerBlock>AbstractFurnaceBlock>BaseEntityBlock>Block>BlockBehaviour"), Furnace::Smoker);
    add(r, b, 0);
    let b = r.block("blast_furnace", furnace("BlastFurnaceBlock>AbstractFurnaceBlock>BaseEntityBlock>Block>BlockBehaviour"), Furnace::Blast);
    add(r, b, 0);
    let props = BlockProps::of().map_color(METAL).strength(0.5, 0.5).light_level(1).no_occlusion().push_reaction(Push::Block);
    let menu = crate::brewing::register(r);
    crate::client::brewing::register(r, menu);
    let b = r.block("brewing_stand", ["has_bottle_0", "has_bottle_1", "has_bottle_2"].into_iter().fold(props, off), BrewingStand { menu });
    crate::brewing::register_entity(r, b);
    add(r, b, 0);
    let lectern = wooden().flammable(30, 20).push_reaction(Push::Block).prop(horizontal());
    let b = r.block("lectern", off(off(lectern, "has_book"), "powered"), Lectern);
    let item = add(r, b, WOOD_FUEL);
    r.vanilla_tab_accept("redstone_blocks", item);
}
