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
pub use crate::turn::{Mirror, Rotation};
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
    /// 没成。照 26.3：不算"已处理"，这只手接着走物品自己的使用。
    Fail,
    /// 没处理，交给后面的（物品自己的使用）。
    Pass,
    /// `use_item_on` 专用：交给空手处理（主手时接着调 `use_without_item`）。
    TryEmptyHand,
}

impl InteractionResult {
    /// 算不算"已处理"（26.3 `consumesAction`：只有 `Success` 覆盖成 true，`Fail` 用接口默认的 false）：是的话手里的
    /// 物品不再被使用。
    pub fn consumes_action(self) -> bool {
        matches!(self, Self::Success | Self::Consume)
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

/// 做这件事的玩家（26.3 `Player`，右键的两个方法用）。现在只有用到的。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Player {
    /// 蹲着（`isCrouching`）：右键时按着潜行。
    pub crouching: bool,
}

/// 只读的世界（`update_shape` 用，26.3 `LevelReader`）：先看这批还没写回的改动。
pub struct BlockView<'e> {
    pub(crate) v: &'e dyn View,
}

impl BlockView<'_> {
    pub fn get(&self, p: IVec3) -> BlockId {
        self.v.block(p)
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
    /// `getNearestLookingDirections` 的结果（建的时候按点到的格子能不能替换算好）。
    pub(crate) looking: [usize; 6],
}

impl PlaceCtx<'_> {
    /// 点到的面（`getClickedFace`）。
    pub fn clicked_face(&self) -> usize {
        self.hit.face
    }

    /// 玩家水平朝着哪边（`getHorizontalDirection`）。
    pub fn horizontal_direction(&self) -> usize {
        crate::place::from_yaw(self.yaw)
    }

    /// 玩家看的方向，从最近到最远（`getNearestLookingDirections`）。
    pub fn nearest_looking_directions(&self) -> [usize; 6] {
        self.looking
    }

    /// 点到的点（`getClickLocation`）。
    pub fn click_location(&self) -> DVec3 {
        self.hit.point
    }
}

/// 行为方法能动的世界（26.3 方法参数里的 `Level` / `ServerLevel`）。改动直接写进这批改动，后面读到的是改过的。
pub struct BlockCtx<'e, 'a> {
    pub(crate) e: &'e mut Edits<'a>,
}

impl BlockCtx<'_, '_> {
    /// 这一格现在是什么。
    pub fn get(&self, p: IVec3) -> BlockId {
        self.e.get(p)
    }

    /// 26.3 `Level.setBlock(pos, state, flags)`：标志位见本模块的 `UPDATE_*`。有 `UPDATE_NEIGHBORS` 时邻居收到
    /// 邻居变化；没有 `UPDATE_KNOWN_SHAPE` 时邻居收到形状更新。改了返回 true（原来就是这个状态返回 false）。
    pub fn set_block(&mut self, p: IVec3, state: BlockId, flags: u32) -> bool {
        if self.e.get(p) == state || !(0..world::WORLD_HEIGHT).contains(&p.y) {
            return false;
        }
        let keep = std::mem::replace(&mut self.e.set_flags, flags);
        if flags & UPDATE_KNOWN_SHAPE != 0 {
            let was = self.e.get(p);
            self.e.changed(p, was, state);
        } else {
            self.e.set(p, state);
        }
        self.e.set_flags = keep;
        true
    }

    /// 26.3 `setBlockAndUpdate`：`set_block(p, state, UPDATE_ALL)`。
    pub fn set(&mut self, p: IVec3, state: BlockId) -> bool {
        self.set_block(p, state, UPDATE_ALL)
    }

    /// 排一个计划刻（26.3 `scheduleTick(pos, block, delay)`）：`delay` 刻以后这一格还是同一个方块时调它的 `tick`。随存档。
    pub fn schedule(&mut self, p: IVec3, delay: u64) {
        let block = world::blocks::reg().state(self.e.get(p)).block;
        self.e.lv.schedule_by(p, delay, 0, false, block);
    }

    /// 在格子中心播放声音（26.3 `playSound`，声音名是完整 id，例如 `minecraft:block.wooden_door.open`）。
    pub fn sound(&mut self, p: IVec3, name: Identifier, volume: f32, pitch: f32) {
        self.e.lv.sound(p, name.as_str(), volume, pitch);
    }

    /// 在格子里扔出一叠物品（26.3 `Block.popResource`）。
    pub fn drop(&mut self, p: IVec3, stack: Stack) {
        self.e.lv.events.push(crate::level::Event::Pop { pos: p, stack });
    }

    /// 世界走过的刻数（26.3 `getGameTime`）。
    pub fn game_time(&self) -> u64 {
        self.e.lv.time
    }

    /// 随机数 0..n（26.3 `RandomSource.nextInt(n)`）。
    pub fn random(&mut self, n: i32) -> i32 {
        self.e.lv.int(n)
    }

    /// 随机小数 0..1（26.3 `RandomSource.nextFloat()`）。
    pub fn random_float(&mut self) -> f32 {
        self.e.lv.float()
    }
}

/// 方块行为。方法名、参数、默认返回值照 26.3 `BlockBehaviour` / `Block`；方向是 `sim::place` 的方向编号。
pub trait BlockBehaviour: Send + Sync + 'static {
    /// 拿着东西右键（`useItemOn`）。默认交给空手处理。
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, player, hit);
        InteractionResult::TryEmptyHand
    }

    /// 空手右键（`useWithoutItem`），只在主手调。默认没处理。
    fn use_without_item(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, state, pos, player, hit);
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

    /// 比较器读不读这个状态（`hasAnalogOutputSignal`）。注册时每个状态调一次，写进状态表。
    fn has_analog_output_signal(&self, s: &StateView) -> bool {
        let _ = s;
        false
    }

    /// 比较器读到多少，0..=15（`getAnalogOutputSignal`），`direction` 是从这一格看比较器在哪边。只在
    /// [`Self::has_analog_output_signal`] 为真时调。
    fn get_analog_output_signal(&self, c: &crate::capability::ComparatorCtx, state: BlockId, pos: IVec3, direction: usize) -> u8 {
        let _ = (c, state, pos, direction);
        0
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

    /// 这个状态里的流体（`getFluidState`）。注册时每个状态调一次，写进状态表；之后流体的流动、拆掉后留下的水、
    /// 邻居变化时排的流体计划刻都走原版泡水方块的代码（design.md D6）。默认没有。
    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        let _ = s;
        FluidState::Empty
    }

    /// 转过去是哪个状态（`rotate`）。照 26.3 默认返回原状态：有 `facing` 也要自己写（mod-item-actions design.md D8）。
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        let _ = rotation;
        state
    }

    /// 镜像过去是哪个状态（`mirror`）。照 26.3 默认返回原状态。
    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        let _ = mirror;
        state
    }
}

/// 一个状态里的流体（26.3 `getFluidState` 的结果）。原版泡水方块用的就是静止的水源。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FluidState {
    #[default]
    Empty,
    /// 静止的水源（`Fluids.WATER.getSource(false)`）。
    Water,
    /// 静止的岩浆源。
    Lava,
}

impl FluidState {
    /// 写进 `world::blocks::State::fluid` 的值。
    pub fn bits(self) -> u8 {
        use world::blocks::fluid::{LAVA, SOURCE, WATER};
        match self {
            Self::Empty => 0,
            Self::Water => WATER | SOURCE | 8,
            Self::Lava => LAVA | SOURCE | 8,
        }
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
    let some = list.iter().any(Option::is_some);
    BEHAVIORS.set(list).map_err(|_| "方块行为表已经冻结：已经装过一次，不能再装".to_string())?;
    ANY.store(some, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

static ANY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 方块下标 `block` 的行为；不是模组方块、或者还没装时是 None。
pub fn of(block: u16) -> Option<&'static dyn BlockBehaviour> {
    BEHAVIORS.get()?.get(block as usize)?.as_deref()
}

/// 方块状态 `state` 的行为（[`of`] 按状态查）。
pub fn of_state(state: BlockId) -> Option<&'static dyn BlockBehaviour> {
    of(world::blocks::reg().state(state).block)
}

/// 装了模组方块没有（没有时各派发点的模组分支一次判断就跳过，不查表）。
#[inline]
pub fn any() -> bool {
    ANY.load(std::sync::atomic::Ordering::Relaxed)
}

// ---------------- 派发（design.md D6）：各派发点的 `Kind::Mod` 分支调到这里 ----------------

impl Edits<'_> {
    /// `Edits::update_shape` 的模组分支。
    // 不内联进 update_shape、changed：不装模组时它们在挖、放、爆炸的热路径上，要保持小
    #[inline(never)]
    pub(crate) fn mod_update_shape(&mut self, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
        match of_state(id) {
            Some(b) => b.update_shape(&BlockView { v: &*self }, id, p, d, n),
            None => id,
        }
    }

    /// 放置的模组分支（`BlockItem.getPlacementState` → `getStateForPlacement`）。`id` 是方块的默认状态。
    pub(crate) fn mod_placement(&mut self, id: BlockId, c: &crate::place::Ctx) -> Option<BlockId> {
        let Some(b) = of_state(id) else { return Some(id) };
        let u = c.u;
        let looking = c.looking();
        let pc = PlaceCtx {
            pos: c.pos,
            hit: Hit { pos: u.pos, face: u.face, point: u.point, inside: u.inside },
            yaw: u.yaw,
            pitch: u.pitch,
            sneaking: u.shift,
            default: id,
            view: BlockView { v: &*self },
            looking,
        };
        b.get_state_for_placement(&pc)
    }

    /// 玩家放好以后（`Block.setPlacedBy`）。
    pub(crate) fn mod_placed_by(&mut self, p: IVec3) {
        let state = self.get(p);
        if let Some(b) = of_state(state) {
            b.set_placed_by(&mut BlockCtx { e: self }, p, state);
        }
    }

    /// 写进一格以后（`Edits::changed` 的最后，装了模组方块时才进来）：照 26.3 `LevelChunk.setBlockState` 和
    /// `Level.setBlock` 的顺序，换了方块时先调原来方块的 `affect_neighbors_after_removal`，再调新方块的 `on_place`，
    /// 这一格仍是新状态时再让六个邻居里的模组方块按 26.3 `NeighborUpdater.UPDATE_ORDER` 收到 `neighbor_changed`（有 `UPDATE_NEIGHBORS` 时）。形状更新在 `Edits::set` 里接着做。
    /// 返回 26.3 `Level.setBlock` 里 `newState == blockState` 那一刻（`on_place` 之后、通知邻居之前）这一格还是不是 `id`：
    /// 是才接着通知邻居和做形状更新；之后邻居在通知里怎么改这一格都不影响。
    #[inline(never)]
    pub(crate) fn mod_changed(&mut self, p: IVec3, was: BlockId, id: BlockId) -> bool {
        use crate::level::{Kind, kind};
        let r = world::blocks::reg();
        let flags = self.set_flags;
        if !r.same_block(was, id)
            && flags & (UPDATE_NEIGHBORS | UPDATE_MOVE_BY_PISTON) != 0
            && kind(was) == Kind::Mod
            && let Some(b) = of_state(was)
        {
            b.affect_neighbors_after_removal(&mut BlockCtx { e: self }, was, p);
        }
        // 26.3 `LevelChunk.setBlockState`：这一格已经不是新方块了（被上面改掉）就返回 null，onPlace 和后面的通知都没有
        if !r.same_block(self.get(p), id) {
            return false;
        }
        if flags & UPDATE_SKIP_ON_PLACE == 0
            && kind(id) == Kind::Mod
            && let Some(b) = of_state(id)
        {
            b.on_place(&mut BlockCtx { e: self }, id, p, was);
        }
        // 26.3 `Level.setBlock`：这一格已经不是刚写进去的状态（被 onPlace 改掉）就不通知邻居
        if self.get(p) != id {
            return false;
        }
        if flags & UPDATE_NEIGHBORS != 0 {
            // 26.3 `NeighborUpdater.UPDATE_ORDER`：W E DOWN UP N S
            use crate::place::{DOWN, E, N, S, UP, W};
            for d in [W, E, DOWN, UP, N, S] {
                let n = p + crate::place::vec(d);
                let s = self.get(n);
                if kind(s) == Kind::Mod
                    && let Some(b) = of_state(s)
                {
                    b.neighbor_changed(&mut BlockCtx { e: self }, s, n, p);
                }
            }
        }
        true
    }

    /// 右键的模组分支（26.3 `ServerPlayerGameMode#useItemOn` 里方块那一段）：先 `use_item_on`；交给空手处理而且是
    /// 主手时再 `use_without_item`。"已处理"（`consumes_action`）时手里的物品不再使用。
    pub(crate) fn mod_use(&mut self, u: &crate::place::Use, h: &mut crate::uses::Hand, id: BlockId) -> crate::uses::Did {
        use crate::uses::Did;
        let Some(b) = of_state(id) else { return Did::Pass };
        let hit = Hit { pos: u.pos, face: u.face, point: u.point, inside: u.inside };
        let player = Player { crouching: u.shift };
        self.open_menu = None;
        let mut c = BlockCtx { e: self };
        let mut r = b.use_item_on(&mut c, *h.held, id, u.pos, &player, hit);
        // 主手才有快捷栏（Hand::hotbar）
        if r == InteractionResult::TryEmptyHand && h.hotbar.is_some() {
            r = b.use_without_item(&mut c, id, u.pos, &player, hit);
        }
        // 行为调了 open_container、open_menu（Player.openMenu）
        if let Some(m) = self.open_menu.take() {
            return Did::Open(m);
        }
        if r.consumes_action() { Did::Done } else { Did::Pass }
    }

    /// 随机刻的模组分支（注册时标了 `random_ticks` 的才有 RANDOM_TICK，才走到这里）。
    pub(crate) fn mod_random_tick(&mut self, p: IVec3, id: BlockId) {
        if let Some(b) = of_state(id) {
            b.random_tick(&mut BlockCtx { e: self }, id, p);
        }
    }

    /// 计划刻到点的模组分支。`owner` 是排刻的方块，排刻方块不是这一格的已经在 `block_tick` 里滤掉了；原版方块排的
    /// （[`crate::level::TICK_VANILLA`]，到点前这一格换成了模组方块）不调（26.3 `state.is(tick.type())`）；旧存档读进来、
    /// 不知道是谁排的（[`crate::level::TICK_UNKNOWN`]）调。
    pub(crate) fn mod_tick(&mut self, p: IVec3, id: BlockId, owner: u16) {
        if owner == crate::level::TICK_VANILLA {
            return;
        }
        let block = world::blocks::reg().state(id).block;
        if let Some(b) = of(block) {
            b.tick(&mut BlockCtx { e: self }, id, p);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// 原版和老模块的方块走不到 `Kind::Mod` 分支，也查不到行为（sim 的单元测试不装模组）。
    #[test]
    fn vanilla_never_mod() {
        let r = world::blocks::reg();
        for (i, b) in r.blocks.iter().enumerate() {
            assert_ne!(crate::level::kind(b.base), crate::level::Kind::Mod, "{}", b.name);
            assert!(of(i as u16).is_none(), "{}", b.name);
        }
        assert!(!any());
    }

    /// 水源和原版泡水方块带的水一样：水、静止的源、量 8。
    #[test]
    fn fluid_state_bits() {
        use world::blocks::fluid::{LAVA, SOURCE, WATER};
        assert_eq!(FluidState::Empty.bits(), 0);
        assert_eq!(FluidState::Water.bits(), WATER | SOURCE | 8);
        assert_eq!(FluidState::Lava.bits(), LAVA | SOURCE | 8);
    }

    #[test]
    fn consumes_action_like_26_3() {
        use InteractionResult::*;
        assert!(Success.consumes_action() && Consume.consumes_action());
        assert!(!Fail.consumes_action() && !Pass.consumes_action() && !TryEmptyHand.consumes_action());
    }
}