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

use glam::IVec3;
use modapi::client::menu::{MenuScreen, MenuScreenRegistrar};
use sim::behavior::{BlockBehaviour, BlockCtx, Hit, InteractionResult, Player};
use sim::block_entity::BlockEntityType;
use sim::hooks::{ModDef, Registrar};
use sim::item::Stack;
use sim::menu::{MenuKey, MenuSlot, MenuType, MoveTo};
use world::BlockId;
use sim::capability::ComparatorCtx;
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

// ---------------- 注册会失败的测试模组 ----------------
// 模组 id 都是 `rmc_test_a`，不能和 [`crate::TEST_A`] 放进同一个模组列表；单独 `build` / `build_all`。

/// 用名字 `dup_menu` 注册两次菜单类型。
pub static DUP_MENU: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_dup_menu };

/// 菜单类型 `bad_menu` 有一个格子指向玩家物品栏第 36 格。
pub static BAD_MENU: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_bad_menu };

/// 给菜单类型 `twice` 注册两次界面。
pub static TWICE_SCREEN: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_twice };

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
