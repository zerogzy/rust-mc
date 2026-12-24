//! 测试模组 `rmc_test_a` 里规格 mod-menus 后半、mod-capabilities 用的东西（openspec 变更 mod-menus）。
//!
//! - [`BinData`]：方块实体 `rmc_test_a:bin` 自己的数据（存档里的键 `ticks`、`label`）；`bin` 的每刻回调把 `ticks` 加 1，
//!   并记进本线程的 [`bin_ticks`]。`bin` 的掉落写明带名字（`copies_name`），比较器按容器算。
//!   `bin` 还注册了方块实体渲染器：每调一次记进 [`rendered`]，第 0 格有东西就画在方块上面。
//! - `vault`：27 格的方块实体，不是容器。先后登记两个物品能力：第一个只在下面返回"只能抽"的处理器，第二个每个面都返回
//!   能放能抽的。比较器按处理器算。
//! - `sealed`：27 格的方块实体，不是容器，也没登记物品能力。
//! - `shredder`：没有方块实体，按方块登记了物品能力：1 格，永远是空的，放进去的东西直接消失。
//!
//! 每个方块都有同名的方块物品。另有注册会失败的 [`NOWHERE`]。

use glam::{IVec3, Mat4, Vec3};
use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRendererRegistrar};
use modapi::client::render::{ItemDisplayContext, WorldGraphics};
use sim::behavior::{BlockBehaviour, BlockCtx, Plain};
use sim::block_entity::{BlockEntityData, BlockEntityType, Tag};
use sim::capability::{ComparatorCtx, HandlerCtx, HandlerView, ItemHandler, ItemStacksHandler};
use sim::hooks::{ModDef, Registrar};
use sim::item::{Slot, Stack};
use sim::place::DOWN;
use std::cell::RefCell;
use world::BlockId;
use world::blocks::{BlockProps, ItemProps, StateView};

/// `bin` 的方块实体自己的数据。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BinData {
    /// 每刻回调调了几次。
    pub ticks: i64,
    pub label: String,
}

impl BlockEntityData for BinData {
    fn load_additional(&mut self, input: &Tag) {
        self.ticks = input.get("ticks").and_then(|v| v.as_i64()).unwrap_or(0);
        self.label = input.get("label").and_then(|v| v.as_str()).unwrap_or("").to_owned();
    }

    fn save_additional(&self, output: &mut Tag) {
        output.insert("ticks".into(), self.ticks.into());
        output.insert("label".into(), self.label.clone().into());
    }
}

thread_local! {
    static TICKS: RefCell<Vec<IVec3>> = const { RefCell::new(Vec::new()) };
}

/// 本线程到现在为止 `bin` 的每刻回调记录：每调一次记一个位置。
pub fn bin_ticks() -> Vec<IVec3> {
    TICKS.with(|l| l.borrow().clone())
}

/// 清空本线程的每刻回调记录。
pub fn clear_bin_ticks() {
    TICKS.with(|l| l.borrow_mut().clear());
}

pub(crate) fn tick_bin(c: &mut BlockCtx, pos: IVec3, _state: BlockId) {
    TICKS.with(|l| l.borrow_mut().push(pos));
    if let Some(d) = c.data::<BinData>(pos) {
        d.ticks += 1;
    }
}

/// 只能抽、不能放。
struct ExtractOnly;

impl ItemHandler for ExtractOnly {
    fn is_valid(&self, _: &HandlerView, _: usize, _: &Stack) -> bool {
        false
    }
}

/// 放进去的东西直接消失。
struct Shred;

impl ItemHandler for Shred {
    fn size(&self, _: &HandlerView) -> usize {
        1
    }
    fn get(&self, _: &HandlerView, _: usize) -> Slot {
        None
    }
    fn insert(&self, _: &mut HandlerCtx, _: usize, _: &Stack, amount: u32) -> u32 {
        amount
    }
    fn extract(&self, _: &mut HandlerCtx, _: usize, _: &Stack, _: u32) -> u32 {
        0
    }
}

/// 比较器按处理器算。
struct Vault;

impl BlockBehaviour for Vault {
    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        true
    }
    fn get_analog_output_signal(&self, c: &ComparatorCtx, _: BlockId, pos: IVec3, direction: usize) -> u8 {
        c.signal_from_handler(pos, Some(direction))
    }
}

thread_local! {
    static RENDERED: RefCell<Vec<IVec3>> = const { RefCell::new(Vec::new()) };
}

/// 本线程到现在为止 `bin` 的渲染器被调时的位置（先后顺序不定）。
pub fn rendered() -> Vec<IVec3> {
    RENDERED.with(|l| l.borrow().clone())
}

/// 清空本线程的渲染器记录。
pub fn clear_rendered() {
    RENDERED.with(|l| l.borrow_mut().clear());
}

/// `bin` 的渲染器：把第 0 格的东西画在方块上面。
fn render_bin(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    RENDERED.with(|l| l.borrow_mut().push(c.pos));
    if let Some(s) = c.items.first().copied().flatten() {
        g.item(&s, ItemDisplayContext::Ground, c.pose * Mat4::from_translation(Vec3::new(0.5, 1.25, 0.5)), c.light);
    }
}

pub(crate) fn register(r: &mut Registrar) {
    r.register_block_entity_renderer("rmc_test_a:bin", render_bin);
    let vault = r.block("vault", BlockProps::of(), Vault);
    r.block_item(vault, ItemProps::of());
    r.block_entity("vault", BlockEntityType::new(vec![vault], 27, "container.rmc_test_a.vault").not_container());
    r.item_handler_block_entity("rmc_test_a:vault", |_, side| if side == Some(DOWN) { Some(&ExtractOnly) } else { None });
    r.item_handler_block_entity("rmc_test_a:vault", |_, _| Some(&ItemStacksHandler));

    let sealed = r.block("sealed", BlockProps::of(), Plain);
    r.block_item(sealed, ItemProps::of());
    r.block_entity("sealed", BlockEntityType::new(vec![sealed], 27, "container.rmc_test_a.sealed").not_container());

    let shredder = r.block("shredder", BlockProps::of(), Plain);
    r.block_item(shredder, ItemProps::of());
    r.item_handler_block(shredder, |_, _| Some(&Shred));
}

/// 给没注册过的方块实体类型 `rmc_test_a:nowhere` 登记物品能力。模组 id 是 `rmc_test_a`，不能和 [`crate::TEST_A`] 放进同一个
/// 模组列表；单独 `build`。
pub static NOWHERE: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_nowhere };

fn init_nowhere(r: &mut Registrar) {
    r.item_handler_block_entity("rmc_test_a:nowhere", |_, _| Some(&ItemStacksHandler));
}
