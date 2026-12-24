// 照抄 Macaw's Furniture 3.4.2（mc26.3 neoforge）com/mcwfurnitures/kikoz/objects/counters/Counter.java、StorageCounter.java、
// CupboardCounter.java，com/mcwfurnitures/kikoz/storage/StorageTileEntity.java（含内部类 $1 的开关计数器）
// 改动：createBlockStateDefinition / registerDefaultState 换成 BlockProps 的 prop / default_value；getShape、useItemOn、
// getStateForPlacement 换成 BlockBehaviour 的同名方法，形状按 1/16 换成 0..1；StorageTileEntity 换成一种 27 格的
// BlockEntityType（design.md D4），它的 ContainerOpenersCounter.onOpen / onClose 换成类型的开关回调；Level、BlockPos、
// Direction 换成 BlockCtx、IVec3、方向名。以 26.3 jar 的字节码（javap）为准

//! 柜台的三个方块类和共用的储物方块实体。
//!
//! 照原样（design.md D9，包括原模组没起作用的代码）：
//! - `StorageCounter.tick`、`CupboardCounter.tick` 的最后一个参数是 `java.util.Random`，对不上 26.3 `tick` 的签名，游戏从来不调，
//!   不移植，也不排计划刻。
//! - `setPlacedBy` 取了物品的名字但没有用，等于什么都没做，不移植。
//! - `StorageCounter.dropContents`、`CupboardCounter.dropContents` 不是原版的覆写，游戏不调；拆掉时的掉落走原版
//!   `BlockEntity.preRemoveSideEffects`（容器里的东西撒出来）。
//! - `StorageTileEntity$1.openerCountChanged` 是空的，开关不改方块状态。
//! - `useItemOn`：手里是这个方块自己的物品时返回 `PASS`（照常放置），否则打开界面、返回 `SUCCESS`（拿着别的柜台也打开）。
//! - `Counter.getStateForPlacement` 的 `facing` 用玩家朝向，不取反（父类 `FurnitureObject` 的 `getClockWise` 被覆写掉了）。
//!
//! 没移植：`hasAnalogOutputSignal` / `getAnalogOutputSignal`（比较器）、`StorageTileEntity` 的物品能力（漏斗）、
//! 战利品表填箱子、自定义名字（Non-Goals 6、7、8、9）。

use modapi::{BlockBehaviour, BlockCtx, BlockEntityType, BlockId, BlockKey, BlockProps, Box6, Hit, IVec3, Identifier, InteractionResult, PlaceCtx, Player, Property, Registrar, Rotation, Slot, StateView, reg};

/// `Direction` 的方向编号到名字（`sim::place` 的编号：东、西、上、下、南、北）。
const DIR_NAMES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];

/// `HorizontalDirectionalBlock.FACING`：取值按 `Direction` 的声明顺序过滤水平方向。
fn facing() -> Property {
    Property::of("facing", &["north", "south", "west", "east"])
}

/// `BlockStateProperties.DOOR_HINGE`（`DoorHingeSide`：left、right）。
fn hinge() -> Property {
    Property::of("hinge", &["left", "right"])
}

const fn bx(x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32) -> Box6 {
    [x0 / 16.0, y0 / 16.0, z0 / 16.0, x1 / 16.0, y1 / 16.0, z1 / 16.0]
}

/// `Counter.VNORTH`、`VEAST`、`VSOUTH`、`VWEST`（`Block.box`，单位 1/16）。
const VNORTH: Box6 = bx(0.0, 0.0, 0.0, 16.0, 16.0, 15.0);
const VEAST: Box6 = bx(1.0, 0.0, 0.0, 16.0, 16.0, 16.0);
const VSOUTH: Box6 = bx(0.0, 0.0, 1.0, 16.0, 16.0, 16.0);
const VWEST: Box6 = bx(0.0, 0.0, 0.0, 15.0, 16.0, 16.0);

/// 手里是不是这个方块自己的物品（`stack.getItem() == this.asItem()`）。
fn holding_self(stack: Slot, state: BlockId) -> bool {
    let r = reg();
    stack.is_some_and(|s| r.item_id(s.id).is_some() && r.item_id(s.id) == r.item_id(state))
}

/// `StorageTileEntity$1.onOpen` / `onClose`：`CupboardCounter` 放 cabinet 的声音，其余放 drawer 的；
/// `playSound(null, pos, sound, BLOCKS, 0.5F, random.nextFloat() * 0.1F + 0.9F)`。
fn play(c: &mut BlockCtx, pos: IVec3, open: bool) {
    let cupboard = reg().block_ident(c.get(pos)).as_str().ends_with("_cupboard_counter");
    let sound = match (cupboard, open) {
        (true, true) => "mcwfurnitures:block.cabinet_open",
        (true, false) => "mcwfurnitures:block.cabinet_close",
        (false, true) => "mcwfurnitures:block.drawer_open",
        (false, false) => "mcwfurnitures:block.drawer_close",
    };
    let pitch = c.random_float() * 0.1 + 0.9;
    c.sound(pos, Identifier::parse(sound).expect("声音名"), 0.5, pitch);
}

fn on_open(c: &mut BlockCtx, pos: IVec3) {
    play(c, pos, true);
}

fn on_close(c: &mut BlockCtx, pos: IVec3) {
    play(c, pos, false);
}

/// 柜台用的是哪个类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// `Counter`：只有朝向和形状。
    Counter,
    /// `StorageCounter`：抽屉柜台、双抽屉柜台。
    StorageCounter,
    /// `CupboardCounter`：橱柜柜台，多一个合页属性。
    CupboardCounter,
}

/// `StorageTileEntity.getDefaultName`。
pub const TITLE: &str = "mcwfurnitures.container.threerows";
/// `StorageTileEntity.getContainerSize`。
pub const SLOTS: u8 = 27;

/// 用类 `class` 的状态定义和行为注册方块 `mcwfurnitures:<path>`。
pub fn register(r: &mut Registrar, path: &str, props: BlockProps, class: Class) -> BlockKey {
    // registerDefaultState：facing=north（CupboardCounter 另加 hinge=left）
    let props = props.prop(facing()).default_value("facing", "north");
    match class {
        Class::Counter => r.block(path, props, Counter),
        Class::StorageCounter => r.block(path, props, StorageCounter),
        Class::CupboardCounter => r.block(path, props.prop(hinge()).default_value("hinge", "left"), CupboardCounter),
    }
}

/// `BlockEntityInit.FURNITURE_STORAGE`：带储物的 72 个柜台共用的 27 格方块实体（`StorageTileEntity`），开关回调照
/// `StorageTileEntity$1.onOpen` / `onClose` 放声音。
pub fn storage_type(blocks: Vec<BlockKey>) -> BlockEntityType {
    BlockEntityType::new(blocks, SLOTS, TITLE).opened(on_open).closed(on_close)
}

/// `Counter`。
pub struct Counter;

impl BlockBehaviour for Counter {
    /// `setValue(FACING, rotation.rotate(getValue(FACING)))`；`mirror` 没写，镜像时不变。
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        reg().with(state, "facing", rotation.rotate(reg().get(state, "facing").unwrap_or("north")))
    }

    /// `defaultBlockState().setValue(FACING, getHorizontalDirection())`。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(reg().with(c.default, "facing", DIR_NAMES[c.horizontal_direction()]))
    }

    /// `getShape`：按 facing 取四个形状之一（取不到 facing 时同 north）。
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        vec![match s.get("facing").unwrap_or("north") {
            "east" => VEAST,
            "south" => VSOUTH,
            "west" => VWEST,
            _ => VNORTH,
        }]
    }
}

/// `StorageCounter`。
pub struct StorageCounter;

impl BlockBehaviour for StorageCounter {
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        Counter.rotate(state, rotation)
    }

    /// 手里是这个方块自己的物品时 `PASS`（照常放置）；否则打开这一格的容器（`openMenu`），`SUCCESS`。
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        if holding_self(stack, state) {
            return InteractionResult::Pass;
        }
        c.open_container(pos);
        InteractionResult::Success
    }

    /// `hasAnalogOutputSignal` 返回真。jar 的 `getAnalogOutputSignal` 只有三个参数，盖不住 26.3 四个参数的方法，所以读数是
    /// 默认的 0（mod-menus design.md D9，照 jar 不修）。
    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        true
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Counter.get_state_for_placement(c)
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        Counter.shape(s)
    }
}

/// `CupboardCounter`。
pub struct CupboardCounter;

impl BlockBehaviour for CupboardCounter {
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        Counter.rotate(state, rotation)
    }

    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        StorageCounter.use_item_on(c, stack, state, pos, player, hit)
    }

    fn has_analog_output_signal(&self, s: &StateView) -> bool {
        StorageCounter.has_analog_output_signal(s)
    }

    /// `defaultBlockState().setValue(HINGE, getHinge(ctx)).setValue(FACING, getHorizontalDirection())`。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let f = DIR_NAMES[c.horizontal_direction()];
        let s = reg().with(c.default, "hinge", hinge_of(f, c.pos, c.hit.point));
        Some(reg().with(s, "facing", f))
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        Counter.shape(s)
    }
}

/// `CupboardCounter.getHinge`：`dx`、`dz` 是点击位置减去 `getClickedPos`（要放进去的那一格）。
fn hinge_of(facing: &str, pos: IVec3, point: modapi::DVec3) -> &'static str {
    let (sx, sz) = match facing {
        "north" => (0, -1),
        "south" => (0, 1),
        "east" => (1, 0),
        _ => (-1, 0),
    };
    let dx = point.x - pos.x as f64;
    let dz = point.z - pos.z as f64;
    let right = sx < 0 && dz < 0.5 || sx > 0 && dz > 0.5 || sz < 0 && dx > 0.5 || sz > 0 && dx < 0.5;
    if right { "right" } else { "left" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use modapi::DVec3;

    #[test]
    fn 合页按点击位置() {
        let p = IVec3::new(10, 64, -3);
        let at = |dx: f64, dz: f64| DVec3::new(10.0 + dx, 64.0, -3.0 + dz);
        assert_eq!(hinge_of("west", p, at(0.5, 0.2)), "right");
        assert_eq!(hinge_of("west", p, at(0.5, 0.7)), "left");
        assert_eq!(hinge_of("east", p, at(0.5, 0.7)), "right");
        assert_eq!(hinge_of("east", p, at(0.5, 0.2)), "left");
        assert_eq!(hinge_of("north", p, at(0.7, 0.5)), "right");
        assert_eq!(hinge_of("north", p, at(0.2, 0.5)), "left");
        assert_eq!(hinge_of("south", p, at(0.2, 0.5)), "right");
        assert_eq!(hinge_of("south", p, at(0.7, 0.5)), "left");
        // 正好 0.5 都不满足严格比较
        assert_eq!(hinge_of("north", p, at(0.5, 0.5)), "left");
    }

    #[test]
    fn 形状按朝向() {
        assert_eq!(VNORTH, [0.0, 0.0, 0.0, 1.0, 1.0, 15.0 / 16.0]);
        assert_eq!(VEAST, [1.0 / 16.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        assert_eq!(VSOUTH, [0.0, 0.0, 1.0 / 16.0, 1.0, 1.0, 1.0]);
        assert_eq!(VWEST, [0.0, 0.0, 0.0, 15.0 / 16.0, 1.0, 1.0]);
    }
}
