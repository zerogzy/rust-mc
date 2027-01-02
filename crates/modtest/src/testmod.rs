//! 测试模组 `rmc_test_a` 的方块（规格 block-behavior 里的 `toggle`、`keyhole`、`facing`、`picky`、`watcher`、
//! `needs_floor`、`ticker`、`delay`、`tall`，design.md D13；`shifty`、`fragile`、`meddler` 是审查后补的）。每个方法把调用记进本线程的记录 [`calls`]，供断言。
//! 记录按线程分：一个测试在自己的线程里跑，并行的测试互不干扰。

use sim::behavior::{BlockBehaviour, BlockCtx, BlockView, Box6, Hit, InteractionResult, PlaceCtx, Player, StateView};
use sim::hooks::{AttachKey, AttachmentType, Hooks, Registrar};
use sim::item::Slot;
use sim::place::{DOWN, UP};
use glam::IVec3;
use std::cell::{Cell, RefCell};
use world::blocks::{BlockProps, ItemProps, Property, reg};
use world::id::Identifier;
use world::{AIR, BlockId};

/// 测试方块的一次被调用。`block` 是方块的路径（`toggle`、`watcher`……）。
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    UseItemOn { block: &'static str, pos: IVec3, held: Slot },
    UseWithoutItem { block: &'static str, pos: IVec3 },
    /// `set_placed_by` 被调用时这一格的方块。
    SetPlacedBy { block: &'static str, pos: IVec3, state: BlockId },
    /// `dir`：邻居在哪边（`sim::place` 的方向编号），`neighbor`：邻居的新状态。
    UpdateShape { block: &'static str, pos: IVec3, dir: usize, neighbor: BlockId },
    IndirectShape { pos: IVec3, state: BlockId, current: BlockId, flags: u32, limit: u32 },
    FlipEnter { address: usize, limit: u32 },
    FlipExit,
    Destroyed(bool),
    NeighborChanged { block: &'static str, pos: IVec3, from: IVec3 },
    OnPlace { block: &'static str, pos: IVec3, old: BlockId },
    AffectNeighborsAfterRemoval { block: &'static str, pos: IVec3 },
    RandomTick { block: &'static str, pos: IVec3 },
    /// `time`：当时的世界刻（`game_time`）。
    Tick { block: &'static str, pos: IVec3, time: u64 },
}

thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    static TOGGLE_ALSO: Cell<Option<(IVec3, BlockId, u32, u32)>> = const { Cell::new(None) };
}

fn log(c: Call) {
    CALLS.with(|l| l.borrow_mut().push(c));
}

/// 本线程到现在为止的调用记录。
pub fn calls() -> Vec<Call> {
    CALLS.with(|l| l.borrow().clone())
}

/// 清空本线程的调用记录。
pub fn clear_calls() {
    CALLS.with(|l| l.borrow_mut().clear());
}

/// 本线程里 `toggle` 的 `use_without_item` 除了把 `on` 取反，还把 `at` 那一格换成 `state`（规格「改的方块邻居收到更新」）；
/// None = 不换（默认）。
pub fn toggle_also_sets(at: Option<(IVec3, BlockId)>) {
    toggle_set_with_limit(at.map(|(p, s)| (p, s, sim::behavior::UPDATE_ALL, 512)));
}

/// 额外写入的位置、状态、更新标志和形状更新深度。
pub fn toggle_set_with_limit(at: Option<(IVec3, BlockId, u32, u32)>) {
    TOGGLE_ALSO.with(|t| t.set(at));
}

const FULL: Box6 = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
/// `sim::place` 方向编号对应的名字（E W UP DOWN S N）。
const DIRS: [&str; 6] = ["east", "west", "up", "down", "south", "north"];

fn flip(state: BlockId, prop: &str) -> BlockId {
    let r = reg();
    r.with_bool(state, prop, !r.is(state, prop, "true"))
}

/// `toggle`：属性 `on`。空手右键把 `on` 取反、在这一格播放 `minecraft:block.wooden_door.open`，返回"已处理"；
/// `on` 为真时碰撞形状为空，轮廓是整格。
struct Toggle;

impl BlockBehaviour for Toggle {
    fn use_item_on(&self, _c: &mut BlockCtx, stack: Slot, _state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        log(Call::UseItemOn { block: "toggle", pos, held: stack });
        InteractionResult::TryEmptyHand
    }
    fn use_without_item(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        log(Call::UseWithoutItem { block: "toggle", pos });
        c.set(pos, flip(state, "on"));
        c.sound(pos, Identifier::parse("minecraft:block.wooden_door.open").unwrap(), 1.0, 1.0);
        if let Some((p, s, flags, limit)) = TOGGLE_ALSO.with(|t| t.get()) {
            c.set_block_with_limit(p, s, flags, limit);
        }
        InteractionResult::Success
    }
    fn affect_neighbors_after_removal(&self, _c: &mut BlockCtx, _state: BlockId, pos: IVec3) {
        log(Call::AffectNeighborsAfterRemoval { block: "toggle", pos });
    }
    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        if s.bool("on") { Vec::new() } else { vec![FULL] }
    }
}

/// `keyhole`：属性 `locked`。手里是钻石时 `use_item_on` 把 `locked` 取反、返回"已处理"，否则交给空手处理；
/// `use_without_item` 返回"没处理"。
struct Keyhole;

impl BlockBehaviour for Keyhole {
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        log(Call::UseItemOn { block: "keyhole", pos, held: stack.clone() });
        if stack.is_some_and(|s| Some(s.id) == reg().item("minecraft:diamond")) {
            c.set(pos, flip(state, "locked"));
            InteractionResult::Success
        } else {
            InteractionResult::TryEmptyHand
        }
    }
    fn use_without_item(&self, _c: &mut BlockCtx, _state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        log(Call::UseWithoutItem { block: "keyhole", pos });
        InteractionResult::Pass
    }
}

/// `facing`：属性 `facing`（六个方向），放置时取点到的面；`set_placed_by` 记下这一格当时的方块。
struct Facing;

impl BlockBehaviour for Facing {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(reg().with(c.default, "facing", DIRS[c.clicked_face()]))
    }
    fn set_placed_by(&self, c: &mut BlockCtx, pos: IVec3, _state: BlockId) {
        log(Call::SetPlacedBy { block: "facing", pos, state: c.get(pos) });
    }
}

/// `picky`：总是放不了。
struct Picky;

impl BlockBehaviour for Picky {
    fn get_state_for_placement(&self, _c: &PlaceCtx) -> Option<BlockId> {
        None
    }
}

/// `watcher`：属性 `covered`，注册为不遮挡相邻的面。上面一格不是空气时 `covered` 为真；记下 `update_shape`、
/// `neighbor_changed`、`on_place`、`random_tick`（它没标随机刻，不该被调）。
struct Watcher;

impl BlockBehaviour for Watcher {
    fn update_indirect_neighbor_shapes(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, flags: u32, limit: u32) {
        log(Call::IndirectShape { pos, state, current: c.get(pos), flags, limit });
    }
    fn update_shape(&self, _c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        log(Call::UpdateShape { block: "watcher", pos, dir, neighbor });
        if dir == UP { reg().with_bool(state, "covered", neighbor != AIR) } else { state }
    }
    fn neighbor_changed(&self, _c: &mut BlockCtx, _state: BlockId, pos: IVec3, from: IVec3) {
        log(Call::NeighborChanged { block: "watcher", pos, from });
    }
    fn on_place(&self, _c: &mut BlockCtx, _state: BlockId, pos: IVec3, old: BlockId) {
        log(Call::OnPlace { block: "watcher", pos, old });
    }
    fn random_tick(&self, _c: &mut BlockCtx, _state: BlockId, pos: IVec3) {
        log(Call::RandomTick { block: "watcher", pos });
    }
}

/// `needs_floor`：下面一格变成空气时 `update_shape` 返回空气（拆掉）。
struct NeedsFloor;

impl BlockBehaviour for NeedsFloor {
    fn update_shape(&self, _c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        log(Call::UpdateShape { block: "needs_floor", pos, dir, neighbor });
        if dir == DOWN && neighbor == AIR { AIR } else { state }
    }
}

/// `ticker`：注册时标了随机刻；记下 `random_tick`。
struct Ticker;

impl BlockBehaviour for Ticker {
    fn random_tick(&self, _c: &mut BlockCtx, _state: BlockId, pos: IVec3) {
        log(Call::RandomTick { block: "ticker", pos });
    }
}

/// `delay`：`on_place` 排下 5 刻后的计划刻；`tick` 记下当时的世界刻。
struct Delay;

impl BlockBehaviour for Delay {
    fn on_place(&self, c: &mut BlockCtx, _state: BlockId, pos: IVec3, old: BlockId) {
        log(Call::OnPlace { block: "delay", pos, old });
        c.schedule(pos, 5);
    }
    fn tick(&self, c: &mut BlockCtx, _state: BlockId, pos: IVec3) {
        log(Call::Tick { block: "delay", pos, time: c.game_time() });
    }
}

/// `shifty`：属性 `on`。`on_place` 时原来不是 `shifty` 就把自己改成 `on=true`（标志 2，像窗户模组的连体窗），记下
/// `on_place`（审查意见 S2：本格被 `on_place` 改掉后，外层不再通知邻居）。
struct Shifty;

impl BlockBehaviour for Shifty {
    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        log(Call::OnPlace { block: "shifty", pos, old });
        if !reg().same_block(old, state) {
            c.set_block(pos, reg().with_bool(state, "on", true), 2);
        }
    }
}

/// `fragile`：收到任何形状更新都返回空气（拆掉），记下 `affect_neighbors_after_removal`（审查意见 S5：形状更新里
/// 拆掉的方块照 26.3 `destroyBlock` 用标志 3）。
struct Fragile;

impl BlockBehaviour for Fragile {
    fn update_shape(&self, _c: &BlockView, _state: BlockId, _pos: IVec3, _dir: usize, _neighbor: BlockId) -> BlockId {
        AIR
    }
    fn affect_neighbors_after_removal(&self, _c: &mut BlockCtx, _state: BlockId, pos: IVec3) {
        log(Call::AffectNeighborsAfterRemoval { block: "fragile", pos });
    }
}

/// `meddler`：收到邻居变化时把发来变化的那一格改成泥土（标志 2|16，不再引起任何更新）（审查意见 S11：邻居在通知里改掉
/// 那一格以后，26.3 照样用原来要写的状态做形状更新）。
struct Meddler;

impl BlockBehaviour for Meddler {
    fn neighbor_changed(&self, c: &mut BlockCtx, _state: BlockId, _pos: IVec3, from: IVec3) {
        if let Some(dirt) = reg().default_of("minecraft:dirt") {
            c.set_block(from, dirt, 2 | 16);
        }
    }
}

/// `tall`：碰撞形状高 1.5 格（像栅栏），轮廓是整格。
struct Tall;

impl BlockBehaviour for Tall {
    fn collision_shape(&self, _s: &StateView) -> Vec<Box6> {
        vec![[0.0, 0.0, 0.0, 1.0, 1.5, 1.0]]
    }
}

/// 间接回调两次都翻转当前状态，分别走上下文和底层编辑入口。
struct Flipper;

impl BlockBehaviour for Flipper {
    fn update_indirect_neighbor_shapes(&self, c: &mut BlockCtx, _state: BlockId, pos: IVec3, _flags: u32, limit: u32) {
        let marker = 0u8;
        log(Call::FlipEnter { address: std::ptr::addr_of!(marker) as usize, limit });
        let next = flip(c.get(pos), "on");
        if reg().is(next, "raw", "true") {
            c.edits().set(pos, next);
        } else {
            assert!(c.set(pos, next));
        }
        log(Call::FlipExit);
    }
}

/// 只跟随西边同种方块的状态，逐格向东传播。
struct Follower;

impl BlockBehaviour for Follower {
    fn update_shape(&self, _c: &BlockView, state: BlockId, _pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        if dir == sim::place::W && reg().same_block(state, neighbor) { neighbor } else { state }
    }
}

/// 右键破坏自己，可在移除时用石头占回原位。
struct ReplaceOnRemoval;

impl BlockBehaviour for ReplaceOnRemoval {
    fn use_without_item(&self, c: &mut BlockCtx, _state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        log(Call::Destroyed(c.destroy_block(pos, false)));
        InteractionResult::Success
    }

    fn affect_neighbors_after_removal(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        if reg().is(state, "replace", "true") {
            c.set(pos, world::STONE);
        }
    }
}

/// 注册上面这些方块和它们的同名方块物品。
pub(crate) fn register(r: &mut Registrar) {
    let item = ItemProps::of;
    let b = r.block("toggle", BlockProps::of().prop(Property::bool("on")), Toggle);
    r.block_item(b, item());
    let b = r.block("keyhole", BlockProps::of().prop(Property::bool("locked")), Keyhole);
    r.block_item(b, item());
    let b = r.block("facing", BlockProps::of().prop(Property::of("facing", &DIRS)).default_value("facing", "north"), Facing);
    r.block_item(b, item());
    let b = r.block("picky", BlockProps::of(), Picky);
    r.block_item(b, item());
    let b = r.block("watcher", BlockProps::of().prop(Property::bool("covered")).no_occlusion(), Watcher);
    r.block_item(b, item());
    let b = r.block("needs_floor", BlockProps::of(), NeedsFloor);
    r.block_item(b, item());
    let b = r.block("ticker", BlockProps::of().random_ticks(), Ticker);
    r.block_item(b, item());
    let b = r.block("delay", BlockProps::of(), Delay);
    r.block_item(b, item());
    let b = r.block("tall", BlockProps::of(), Tall);
    r.block_item(b, item());
    let b = r.block("shifty", BlockProps::of().prop(Property::bool("on")), Shifty);
    r.block_item(b, item());
    let b = r.block("fragile", BlockProps::of(), Fragile);
    r.block_item(b, item());
    let b = r.block("meddler", BlockProps::of(), Meddler);
    r.block_item(b, item());
    r.block("flipper", BlockProps::of().prop(Property::bool("on")).prop(Property::bool("raw")), Flipper);
    r.block("follower", BlockProps::of().prop(Property::bool("on")), Follower);
    r.block("replace_on_removal", BlockProps::of().prop(Property::bool("replace")), ReplaceOnRemoval);
    r.attachment(COUNTER_PATH, AttachmentType::builder(|| 0u32).serialize().copy_on_death().build());
    r.attachment(SCRATCH_PATH, AttachmentType::builder(|| 0u32).build());
    r.attachment(SAVES_PATH, AttachmentType::builder(|| 0u32).serialize().build());
}

const SAVES_PATH: &str = "saves";

/// 附件类型 `rmc_test_a:saves`：`u32`，默认 0，随存档保存（规格 mod-events「世界保存事件」）。
pub const SAVES: &str = "rmc_test_a:saves";

/// 这份事件总线里的 [`SAVES`]。没装 `rmc_test_a` 时 panic。
pub fn saves(h: &Hooks) -> AttachKey<u32> {
    h.attachment(SAVES).expect("这份事件总线没装 rmc_test_a")
}

const COUNTER_PATH: &str = "counter";
const SCRATCH_PATH: &str = "scratch";

/// 附件类型 `rmc_test_a:counter`：`u32`，默认 0，随存档保存，玩家死后保留（规格 mod-attachments）。
pub const COUNTER: &str = "rmc_test_a:counter";
/// 附件类型 `rmc_test_a:scratch`：`u32`，默认 0，不存档，玩家死后不留。
pub const SCRATCH: &str = "rmc_test_a:scratch";

/// 这份事件总线里的 [`COUNTER`]（附件类型登记在每份 `Hooks` 里，换一份要重新取）。没装 `rmc_test_a` 时 panic。
pub fn counter(h: &Hooks) -> AttachKey<u32> {
    h.attachment(COUNTER).expect("这份事件总线没装 rmc_test_a")
}

/// 这份事件总线里的 [`SCRATCH`]。没装 `rmc_test_a` 时 panic。
pub fn scratch(h: &Hooks) -> AttachKey<u32> {
    h.attachment(SCRATCH).expect("这份事件总线没装 rmc_test_a")
}
