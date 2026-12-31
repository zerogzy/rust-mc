//! 测试模组 `rmc_test_a` 里规格 mod-menus 用的菜单、界面和方块（openspec 变更 mod-menus），以及注册会失败的测试模组。
//!
//! - 方块 `bin`：带 9 格的方块实体 `rmc_test_a:bin`（标题键 `container.rmc_test_a.bin`），空手右键打开菜单 `rmc_test_a:bin`。
//!   开关回调记进 [`crate::testbe::openers`]，不放声音。
//! - 菜单 `bin`：45 个格子。0 到 8 是容器（3×3，左上角 (62, 17)），9 到 35 是背包（(8, 84) 起），36 到 44 是快捷栏（(8, 142) 起）。
//!   容器格子 7 每格最多 1 个，格子 8 只收圆石。Shift 点容器格子倒着搬进玩家的 36 格；点玩家格子，圆石先试格子 8、再试 0 到 7，
//!   别的试 0 到 7。界面贴图是原版发射器的 `minecraft:textures/gui/container/dispenser.png`，别的都用默认值。
//! - 方块 `no_screen`：带 9 格的方块实体，右键打开菜单 `rmc_test_a:no_screen`，这种菜单没有注册界面。
//! - 方块 `lost_menu`：没有方块实体，右键时对着自己这一格打开菜单 `rmc_test_a:bin`，返回"已处理"。
//!
//! 每个方块都有同名的方块物品。
//!
//! 另有单独的模组 [`FIVE`]（openspec 变更 vanilla-extra-brewing，规格 container-rules），不在 [`crate::OWN_MODS`] 里，要它的测试在
//! 子进程里装。方块 `rmc_test_five:five` 带五格的方块实体，漏斗能存取，右键打开菜单 `rmc_test_five:five`：
//!
//! | 格子 | 位置 | 规矩 |
//! |---|---|---|
//! | 0 | (8, 20) | 只收内容是 `minecraft:water` 的药水 |
//! | 1、2、3 | (26, 20)、(44, 20)、(62, 20) | 拿走时记进本线程的 [`taken`] |
//! | 4 | (80, 20) | 空着时画精灵 [`FIVE_ICON`] |
//!
//! 后面是背包和快捷栏，(8, 84) 起。Shift 点容器格子倒着搬进玩家的 36 格；点玩家格子只试第 0 格。

use glam::IVec3;
use modapi::client::menu::{MenuScreen, MenuScreenRegistrar};
use sim::alchemy::PotionContents;
use sim::behavior::{BlockBehaviour, BlockCtx, Hit, InteractionResult, Player};
use sim::block_entity::BlockEntityType;
use sim::hooks::{ModDef, Registrar};
use sim::item::Stack;
use sim::level::Level;
use sim::menu::{MenuKey, MenuSlot, MenuType, MoveTo};
use world::BlockId;
use sim::capability::ComparatorCtx;
use std::cell::RefCell;
use world::blocks::{BlockProps, ItemProps, StateView};

/// 界面 `bin` 的贴图。
pub const BIN_TEXTURE: &str = "minecraft:textures/gui/container/dispenser.png";

/// 空手右键打开一种菜单。
struct Opens(MenuKey);

impl BlockBehaviour for Opens {
    fn use_without_item(&self, c: &mut BlockCtx, _state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        c.open_menu(pos, self.0);
        InteractionResult::Success
    }
    /// 比较器按容器算（没有方块实体的 `lost_menu` 读到 0）。
    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        true
    }
    fn get_analog_output_signal(&self, c: &ComparatorCtx, _: BlockId, pos: IVec3, _: usize) -> u8 {
        c.signal_from_container(pos)
    }
}

fn is_cobble(s: &Stack) -> bool {
    s.name() == "cobblestone"
}

fn bin_quick_move(index: usize, stack: &Stack) -> Vec<MoveTo> {
    if index < 9 {
        vec![MoveTo::new(9, 45, true)]
    } else if is_cobble(stack) {
        vec![MoveTo::new(8, 9, false), MoveTo::new(0, 8, false)]
    } else {
        vec![MoveTo::new(0, 8, false)]
    }
}

fn bin_menu() -> MenuType {
    let slots = (0..9u8)
        .map(|k| {
            let s = MenuSlot::container(k, 62 + (k % 3) as i16 * 18, 17 + (k / 3) as i16 * 18);
            match k {
                7 => s.max_stack_size(1),
                8 => s.may_place(is_cobble),
                _ => s,
            }
        })
        .collect();
    MenuType::new(slots, bin_quick_move).standard_inventory_slots(8, 84)
}

pub(crate) fn register(r: &mut Registrar) {
    let bin_key = r.menu_type("bin", bin_menu());
    r.menu_screen(bin_key, MenuScreen::new(BIN_TEXTURE));
    let hidden = r.menu_type("no_screen", bin_menu());

    let bin = r.block("bin", BlockProps::of(), Opens(bin_key));
    r.block_item(bin, ItemProps::of());
    r.block_entity("bin", BlockEntityType::new(vec![bin], 9, "container.rmc_test_a.bin").opened(crate::testbe::note_open).closed(crate::testbe::note_close).ticker(crate::testcap::tick_bin).data::<crate::testcap::BinData>().copies_name().synced());

    let no_screen = r.block("no_screen", BlockProps::of(), Opens(hidden));
    r.block_item(no_screen, ItemProps::of());
    r.block_entity("no_screen", BlockEntityType::new(vec![no_screen], 9, "container.rmc_test_a.no_screen").data::<crate::testcap::BinData>());

    let lost = r.block("lost_menu", BlockProps::of(), Opens(bin_key));
    r.block_item(lost, ItemProps::of());
}

// ---------------- 自带菜单的五格方块 ----------------

/// 登记 `rmc_test_five:five` 的测试模组。
pub static FIVE: ModDef = ModDef { id: "rmc_test_five", deps: &[], init: init_five };

/// 第 4 格空着时画的精灵。
pub const FIVE_ICON: &str = "minecraft:container/slot/potion";

thread_local! {
    static TAKEN: RefCell<Vec<Stack>> = const { RefCell::new(Vec::new()) };
}

/// 本线程里第 1 到 3 格「拿走时」的回调收到的东西，按先后。
pub fn taken() -> Vec<Stack> {
    TAKEN.with(|t| t.borrow().clone())
}

/// 清空本线程的记录。
pub fn clear_taken() {
    TAKEN.with(|t| t.borrow_mut().clear());
}

fn note_taken(_: &mut Level, s: &Stack) {
    TAKEN.with(|t| t.borrow_mut().push(s.clone()));
}

/// 只看组件：物品是什么不管，装着水就行。
fn holds_water(s: &Stack) -> bool {
    PotionContents::of(s).and_then(|c| c.potion).is_some_and(|p| p.get().id.as_str() == "minecraft:water")
}

fn five_quick_move(index: usize, _: &Stack) -> Vec<MoveTo> {
    if index < 5 { vec![MoveTo::new(5, 41, true)] } else { vec![MoveTo::new(0, 1, false)] }
}

/// 光标上拿着它右键一格，那一格少 2 个（照收纳袋那样自己处理右键）。
struct Grabber;

impl sim::item_behavior::ItemBehaviour for Grabber {
    fn override_stacked_on_other(&self, c: &mut sim::item_behavior::StackClick) -> bool {
        c.other = c.other.clone().and_then(|s| s.with(s.count.saturating_sub(2)));
        true
    }
}

fn init_five(r: &mut Registrar) {
    r.item_with("grabber", ItemProps::of(), Grabber);
    let slots = (0..5u8)
        .map(|k| {
            let s = MenuSlot::container(k, 8 + k as i16 * 18, 20);
            match k {
                0 => s.may_place(holds_water),
                4 => s.no_item_icon(FIVE_ICON),
                _ => s.on_take(note_taken),
            }
        })
        .collect();
    let key = r.menu_type("five", MenuType::new(slots, five_quick_move).standard_inventory_slots(8, 84));
    r.menu_screen(key, MenuScreen::new(BIN_TEXTURE));
    let b = r.block("five", BlockProps::of(), Opens(key));
    r.block_item(b, ItemProps::of());
    r.block_entity("five", BlockEntityType::with_menu(vec![b], 5, "container.rmc_test_five.five"));
}

// ---------------- 注册会失败的测试模组 ----------------
// 模组 id 都是 `rmc_test_a`，不能和 [`crate::TEST_A`] 放进同一个模组列表；单独 `build` / `build_all`。

/// 用名字 `dup_menu` 注册两次菜单类型。
pub static DUP_MENU: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_dup_menu };

/// 菜单类型 `bad_menu` 有一个格子指向玩家物品栏第 36 格。
pub static BAD_MENU: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_bad_menu };

/// 给菜单类型 `twice` 注册两次界面。
pub static TWICE_SCREEN: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_twice };

/// 自带菜单的方块实体类型 `too_many`，格子数写 55。
pub static TOO_MANY: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| own_menu(r, "too_many", 55) };

/// 自带菜单的方块实体类型 `no_slots`，格子数写 0。
pub static NO_SLOTS: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| own_menu(r, "no_slots", 0) };

fn own_menu(r: &mut Registrar, name: &str, slots: u8) {
    let b = r.block("own_menu", BlockProps::of(), sim::behavior::Plain);
    r.block_entity(name, BlockEntityType::with_menu(vec![b], slots, "container.rmc_test_a.own_menu"));
}

fn init_dup_menu(r: &mut Registrar) {
    r.menu_type("dup_menu", bin_menu());
    r.menu_type("dup_menu", bin_menu());
}

fn init_bad_menu(r: &mut Registrar) {
    r.menu_type("bad_menu", MenuType::new(vec![MenuSlot::player(36, 0, 0)], bin_quick_move));
}

fn init_twice(r: &mut Registrar) {
    let k = r.menu_type("twice", bin_menu());
    r.menu_screen(k, MenuScreen::new(BIN_TEXTURE));
    r.menu_screen(k, MenuScreen::new(BIN_TEXTURE));
}
