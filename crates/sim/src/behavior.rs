//! 模组方块的行为（openspec 变更 mod-registry，design.md D6）。
//!
//! 照 26.3 `BlockBehaviour` / `Block` 的同名方法（snake_case），默认返回值也照它。模组注册方块时给一个实现了
//! [`BlockBehaviour`] 的值：形状方法在建注册表时对每个状态调一次，结果写进形状表，冻结以后网格化、物理、光照只查表；
//! 其余方法在游戏里到点时调（右键、放置、邻居变化、放下和移除、随机刻、计划刻）。
//!
//! 派发：`level.rs` 的 [`crate::level::Kind::Mod`] 是模组方块的类，各派发点多一个 `Kind::Mod =>` 分支查 [`of`]。

use crate::item::{Slot, Stack};
use crate::level::View;
use crate::place::Edits;
use glam::{DVec3, IVec3};
use std::sync::OnceLock;
use world::BlockId;
use world::id::Identifier;
pub use world::blocks::{Box6, Shapes, StateView};

// ---------------- setBlock 的标志位（26.3 `Block`） ----------------

/// 邻居收到邻居变化（`neighbor_changed`）。
pub const UPDATE_NEIGHBORS: u32 = 1;
/// 通知客户端重画（这里没有服务端和客户端之分，只是照抄常量）。
pub const UPDATE_CLIENTS: u32 = 2;
pub const UPDATE_INVISIBLE: u32 = 4;
pub const UPDATE_IMMEDIATE: u32 = 8;
/// 有它时邻居不收形状更新（`update_shape`）。
pub const UPDATE_KNOWN_SHAPE: u32 = 16;
pub const UPDATE_SUPPRESS_DROPS: u32 = 32;
pub const UPDATE_MOVE_BY_PISTON: u32 = 64;
/// 不调新方块的 `on_place`。
pub const UPDATE_SKIP_ON_PLACE: u32 = 512;
/// `setBlockAndUpdate`：1 | 2。
pub const UPDATE_ALL: u32 = 3;

/// 26.3 `InteractionResult`：`Success`（含 `SUCCESS`、`SUCCESS_SERVER`、`CONSUME` 三个常量，这里分成 `Success` 和
/// `Consume`）、`Fail`、`Pass`、`TryEmptyHandInteraction`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionResult {
    /// 处理了，手臂挥一下。
    Success,
    /// 处理了，不挥手。
    Consume,
    /// 没成，后面也不再试。
    Fail,
    /// 没处理，交给后面的（物品自己的使用）。
    Pass,
    /// `use_item_on` 专用：交给空手处理（主手时接着调 `use_without_item`）。
    TryEmptyHand,
}

impl InteractionResult {
    /// 算不算"已处理"（26.3 `consumesAction`：`Success` 和 `Fail`）：是的话手里的物品不再被使用。
    pub fn consumes_action(self) -> bool {
        todo!("任务 7.3")
    }
}

/// 右键点到的地方（26.3 `BlockHitResult`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// 点到的格子。
    pub pos: IVec3,
    /// 点到的面（`sim::place` 的方向编号：E W UP DOWN S N）。
    pub face: usize,
    /// 点到的点（世界坐标）。
    pub point: DVec3,
    /// 准星在方块里面（`isInside`）。
    pub inside: bool,
}

/// 只读的世界（`update_shape` 用，26.3 `LevelReader`）：先看这批还没写回的改动。
pub struct BlockView<'e> {
    pub(crate) v: &'e dyn View,
}

impl BlockView<'_> {
    pub fn get(&self, p: IVec3) -> BlockId {
        let _ = p;
        todo!("任务 7.3")
    }
}

/// 放置时的信息（26.3 `BlockPlaceContext`）。
pub struct PlaceCtx<'e> {
    /// 要放进去的格子（点到的格子能被替换时就是它，否则是点到的面外面那格）。
    pub pos: IVec3,
    /// 点到的格子和面、点。
    pub hit: Hit,
    /// 玩家的朝向（度）。
    pub yaw: f32,
    pub pitch: f32,
    /// 玩家在潜行（`isSecondaryUseActive`）。
    pub sneaking: bool,
    /// 这个方块的默认状态（`defaultBlockState()`）。
    pub default: BlockId,
    /// 放之前的世界。
    pub view: BlockView<'e>,
}

impl PlaceCtx<'_> {
    /// 点到的面（`getClickedFace`）。
    pub fn clicked_face(&self) -> usize {
        todo!("任务 7.3")
    }

    /// 玩家水平朝着哪边（`getHorizontalDirection`）。
    pub fn horizontal_direction(&self) -> usize {
        todo!("任务 7.3")
    }

    /// 玩家看的方向，从最近到最远（`getNearestLookingDirections`）。
    pub fn nearest_looking_directions(&self) -> [usize; 6] {
        todo!("任务 7.3")
    }

    /// 点到的点（`getClickLocation`）。
    pub fn click_location(&self) -> DVec3 {
        todo!("任务 7.3")
    }
}

/// 行为方法能动的世界（26.3 方法参数里的 `Level` / `ServerLevel`）。改动直接写进这批改动，后面读到的是改过的。
pub struct BlockCtx<'e, 'a> {
    pub(crate) e: &'e mut Edits<'a>,
}

impl BlockCtx<'_, '_> {
    /// 这一格现在是什么。
    pub fn get(&self, p: IVec3) -> BlockId {
        let _ = p;
        todo!("任务 7.3")
    }

    /// 26.3 `Level.setBlock(pos, state, flags)`：标志位见本模块的 `UPDATE_*`。有 `UPDATE_NEIGHBORS` 时邻居收到
    /// 邻居变化；没有 `UPDATE_KNOWN_SHAPE` 时邻居收到形状更新。改了返回 true（原来就是这个状态返回 false）。
    pub fn set_block(&mut self, p: IVec3, state: BlockId, flags: u32) -> bool {
        let _ = (p, state, flags);
        todo!("任务 7.3")
    }

    /// 26.3 `setBlockAndUpdate`：`set_block(p, state, UPDATE_ALL)`。
    pub fn set(&mut self, p: IVec3, state: BlockId) -> bool {
        let _ = (p, state);
        todo!("任务 7.3")
    }

    /// 排一个计划刻（26.3 `scheduleTick(pos, block, delay)`）：`delay` 刻以后这一格还是同一个方块时调它的 `tick`。随存档。
    pub fn schedule(&mut self, p: IVec3, delay: u64) {
        let _ = (p, delay);
        todo!("任务 7.3")
    }

    /// 在格子中心播放声音（26.3 `playSound`，声音名是完整 id，例如 `minecraft:block.wooden_door.open`）。
    pub fn sound(&mut self, p: IVec3, name: Identifier, volume: f32, pitch: f32) {
        let _ = (p, name, volume, pitch);
        todo!("任务 7.3")
    }

    /// 在格子里扔出一叠物品（26.3 `Block.popResource`）。
    pub fn drop(&mut self, p: IVec3, stack: Stack) {
        let _ = (p, stack);
        todo!("任务 7.3")
    }

    /// 世界走过的刻数（26.3 `getGameTime`）。
    pub fn game_time(&self) -> u64 {
        todo!("任务 7.3")
    }

    /// 随机数 0..n（26.3 `RandomSource.nextInt(n)`）。
    pub fn random(&mut self, n: i32) -> i32 {
        let _ = n;
        todo!("任务 7.3")
    }
}

/// 方块行为。方法名、参数、默认返回值照 26.3 `BlockBehaviour` / `Block`；方向是 `sim::place` 的方向编号。
pub trait BlockBehaviour: Send + Sync + 'static {
    /// 拿着东西右键（`useItemOn`）。默认交给空手处理。
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, hit);
        InteractionResult::TryEmptyHand
    }

    /// 空手右键（`useWithoutItem`），只在主手调。默认没处理。
    fn use_without_item(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, hit: Hit) -> InteractionResult {
        let _ = (c, state, pos, hit);
        InteractionResult::Pass
    }

    /// 放成什么状态（`getStateForPlacement`）。None = 放不了。默认是默认状态。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(c.default)
    }

    /// 玩家放好以后（`setPlacedBy`）。
    fn set_placed_by(&self, c: &mut BlockCtx, pos: IVec3, state: BlockId) {
        let _ = (c, pos, state);
    }

    /// 邻居变了，这一格变成什么（`updateShape`）：`dir` 是邻居在哪边，`neighbor` 是邻居的新状态。返回空气就拆掉。
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, pos, dir, neighbor);
        state
    }

    /// 邻居变化（`neighborChanged`）：`from` 是变的那一格。
    fn neighbor_changed(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, from: IVec3) {
        let _ = (c, state, pos, from);
    }

    /// 写进世界以后（`onPlace`），`old` 是这一格原来的状态。
    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        let _ = (c, state, pos, old);
    }

    /// 这一格换成别的方块以后（`affectNeighborsAfterRemoval`），`state` 是原来的状态。
    fn affect_neighbors_after_removal(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        let _ = (c, state, pos);
    }

    /// 随机刻（`randomTick`），注册时标了 `random_ticks` 才调。
    fn random_tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        let _ = (c, state, pos);
    }

    /// 计划刻到点（`tick`）。
    fn tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        let _ = (c, state, pos);
    }

    /// 轮廓（选中框，`getShape`）。默认是整格。注册时每个状态调一次。
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        let _ = s;
        vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
    }

    /// 碰撞形状，默认和轮廓一样（`getCollisionShape`；`noCollision` 的方块注册时另算成空）。
    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        self.shape(s)
    }

    /// 遮挡形状，默认和轮廓一样（`getOcclusionShape`）。
    fn occlusion_shape(&self, s: &StateView) -> Vec<Box6> {
        self.shape(s)
    }

    /// 挡光多少（`getLightDampening`，0..=15）。None = 照 26.3 `BlockBehaviour` 的默认算法按形状和遮挡算（任务 7.4）。
    /// 注册时每个状态调一次。
    fn get_light_dampening(&self, s: &StateView) -> Option<u8> {
        let _ = s;
        None
    }
}

/// 什么也不做的行为：整格方块。
pub struct Plain;

impl BlockBehaviour for Plain {}

/// 把行为的三个形状方法合成一个状态的 [`Shapes`]。
pub fn shapes_of(b: &dyn BlockBehaviour, s: &StateView) -> Shapes {
    Shapes { outline: b.shape(s), collision: b.collision_shape(s), occlusion: b.occlusion_shape(s) }
}

/// 按方块下标的行为表，随注册表一起装（design.md D6）。原版和老模块的是 None。
static BEHAVIORS: OnceLock<Vec<Option<Box<dyn BlockBehaviour>>>> = OnceLock::new();

/// 装行为表，只能一次；`hooks::Built::install` 装好注册表以后调。
pub(crate) fn install(list: Vec<Option<Box<dyn BlockBehaviour>>>) -> Result<(), String> {
    BEHAVIORS.set(list).map_err(|_| "方块行为表已经冻结：已经装过一次，不能再装".to_string())
}

/// 方块下标 `block` 的行为；不是模组方块、或者还没装时是 None。
pub fn of(block: u16) -> Option<&'static dyn BlockBehaviour> {
    BEHAVIORS.get()?.get(block as usize)?.as_deref()
}

/// 方块状态 `state` 的行为（[`of`] 按状态查）。
pub fn of_state(state: BlockId) -> Option<&'static dyn BlockBehaviour> {
    let _ = state;
    todo!("任务 7.3")
}

/// 装了模组方块没有（没有时各派发点的模组分支一次判断就跳过，不查表）。
#[inline]
pub fn any() -> bool {
    todo!("任务 7.3")
}
