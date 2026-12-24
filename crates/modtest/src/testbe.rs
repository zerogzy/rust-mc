//! 测试模组 `rmc_test_a` 里规格 block-entity 用的方块和方块实体类型（openspec 变更 mod-item-blockentity，任务 4.2），
//! 以及三个注册会失败的测试模组。
//!
//! - `crate`：属性 `facing`（north/east/south/west，默认 north），带 27 格的方块实体 `rmc_test_a:crate`（标题键
//!   `container.rmc_test_a.crate`）；空手右键（或拿着东西右键时交给空手处理）打开这一格的容器，返回"已处理"。
//!   "打开"回调在这一格放 `rmc_test_a:block.crate_open`（音量 0.5，音高 1.0），"关上"回调放
//!   `rmc_test_a:block.crate_close`（音量 0.5，音高 1.0）；两个回调都记进本线程的 [`openers`]。
//! - `crate_small`、`crate_big`：同 `crate` 的右键，带 9 格的 `rmc_test_a:crate_small`、54 格的 `rmc_test_a:crate_big`
//!   （标题键 `container.rmc_test_a.crate_small`、`container.rmc_test_a.crate_big`），没有开关回调。
//! - `crate_locked`：带 27 格的方块实体 `rmc_test_a:crate_locked`，右键返回"没处理"（不打开）。
//! - `plain`：不属于任何方块实体类型的整格方块。
//! - 物品 `snack`：规格「存下再读回来一样」用的物品，注册在 `testfood.rs`（第 2 组，带食物数值）。
//!
//! 每个方块都有同名的方块物品。

use glam::IVec3;
use sim::behavior::{BlockBehaviour, BlockCtx, Hit, InteractionResult, Player};
use sim::block_entity::BlockEntityType;
use sim::hooks::{BlockKey, ModDef, Registrar};
use std::cell::RefCell;
use world::BlockId;
use world::blocks::{BlockProps, ItemProps, Property};
use world::id::Identifier;

/// 开关回调的一次调用：(`"open"` 或 `"close"`, 方块实体所在的格子)。
pub type Opener = (&'static str, IVec3);

thread_local! {
    static OPENERS: RefCell<Vec<Opener>> = const { RefCell::new(Vec::new()) };
}

/// 本线程到现在为止 `crate` 的开关回调记录（先后顺序就是调用顺序）。
pub fn openers() -> Vec<Opener> {
    OPENERS.with(|l| l.borrow().clone())
}

/// 清空本线程的开关回调记录。
pub fn clear_openers() {
    OPENERS.with(|l| l.borrow_mut().clear());
}

/// 只记一笔、不放声音的开关回调（`testmenu` 的 `bin` 用）。
pub(crate) fn note_open(_: &mut BlockCtx, pos: IVec3) {
    OPENERS.with(|l| l.borrow_mut().push(("open", pos)));
}

pub(crate) fn note_close(_: &mut BlockCtx, pos: IVec3) {
    OPENERS.with(|l| l.borrow_mut().push(("close", pos)));
}

fn crate_open(c: &mut BlockCtx, pos: IVec3) {
    OPENERS.with(|l| l.borrow_mut().push(("open", pos)));
    c.sound(pos, Identifier::parse("rmc_test_a:block.crate_open").unwrap(), 0.5, 1.0);
}

fn crate_close(c: &mut BlockCtx, pos: IVec3) {
    OPENERS.with(|l| l.borrow_mut().push(("close", pos)));
    c.sound(pos, Identifier::parse("rmc_test_a:block.crate_close").unwrap(), 0.5, 1.0);
}

/// 右键打开这一格的容器。
struct Crate;

impl BlockBehaviour for Crate {
    fn use_without_item(&self, c: &mut BlockCtx, _state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        c.open_container(pos);
        InteractionResult::Success
    }
}

const HORIZONTAL: [&str; 4] = ["north", "east", "south", "west"];

fn item_of(r: &mut Registrar, b: BlockKey) {
    r.block_item(b, ItemProps::of());
}

pub(crate) fn register(r: &mut Registrar) {
    let c = r.block("crate", BlockProps::of().prop(Property::of("facing", &HORIZONTAL)).default_value("facing", "north"), Crate);
    item_of(r, c);
    let small = r.block("crate_small", BlockProps::of(), Crate);
    item_of(r, small);
    let big = r.block("crate_big", BlockProps::of(), Crate);
    item_of(r, big);
    let locked = r.block("crate_locked", BlockProps::of(), sim::behavior::Plain);
    item_of(r, locked);
    let plain = r.block("plain", BlockProps::of(), sim::behavior::Plain);
    item_of(r, plain);
    // 物品 `snack` 在 testfood.rs（第 2 组，带食物数值）注册，这里不再注册
    r.block_entity("crate", BlockEntityType::new(vec![c], 27, "container.rmc_test_a.crate").opened(crate_open).closed(crate_close));
    r.block_entity("crate_small", BlockEntityType::new(vec![small], 9, "container.rmc_test_a.crate_small"));
    r.block_entity("crate_big", BlockEntityType::new(vec![big], 54, "container.rmc_test_a.crate_big"));
    r.block_entity("crate_locked", BlockEntityType::new(vec![locked], 27, "container.rmc_test_a.crate_locked"));
}

// ---------------- 注册会失败的测试模组（规格「注册方块实体类型」） ----------------
// 模组 id 都是 `rmc_test_a`，不能和 [`crate::TEST_A`] 放进同一个模组列表；单独 `build` / `build_all`。

/// 注册方块实体类型 `rmc_test_a:bad`，格子数写 10（不是 9 的倍数）。
pub static BAD_SLOTS: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_bad_slots };

/// 注册方块 `rmc_test_a:crate`，再注册 `rmc_test_a:crate` 和 `rmc_test_a:crate2` 两种类型，方块列表里都有它。
pub static TWO_TYPES: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_two_types };

/// 注册方块实体类型 `rmc_test_a:ghost`，方块列表里写了没注册过的 `rmc_test_a:nothing`。
pub static GHOST: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_ghost };

fn init_bad_slots(r: &mut Registrar) {
    let b = r.block("bad_box", BlockProps::of(), sim::behavior::Plain);
    r.block_entity("bad", BlockEntityType::new(vec![b], 10, "container.rmc_test_a.bad"));
}

fn init_two_types(r: &mut Registrar) {
    let b = r.block("crate", BlockProps::of(), sim::behavior::Plain);
    r.block_entity("crate", BlockEntityType::new(vec![b], 27, "container.rmc_test_a.crate"));
    r.block_entity("crate2", BlockEntityType::new(vec![b], 27, "container.rmc_test_a.crate2"));
}

fn init_ghost(r: &mut Registrar) {
    let nothing = BlockKey { id: Identifier::parse("rmc_test_a:nothing").unwrap(), block: 0, default: world::AIR };
    r.block_entity("ghost", BlockEntityType::new(vec![nothing], 27, "container.rmc_test_a.ghost"));
}
