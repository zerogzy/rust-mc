//! 测试模组 `rmc_test_ai` 里能打开合成菜单的方块（openspec 变更 vanilla-extra-cartography，规格 mod-menus「对着方块的合成菜单」）。
//! 只用 `modapi` 的接口写。
//!
//! - 方块 `bench`：没有方块实体，右键打开菜单 `rmc_test_ai:bench`，返回"已处理"。有同名的方块物品。属性 `lit`（默认 false）
//!   没有作用，给"同一种方块换了状态"用。
//! - 方块 `map_bench` 和同名的菜单：两个原料格什么都收，不出东西；界面只记下看到的地图（[`take_seen_maps`]）。
//! - 菜单 `bench`：格子 0 是原料格、1 是结果格，2 到 28 是背包，29 到 37 是快捷栏。原料格只收圆石；1 个圆石换 1 个泥土，
//!   按过按钮 [`SWITCH`] 以后换 1 个沙砾。Shift 点前两个格子倒着搬进玩家的 36 格，点玩家的格子试原料格。双击不收东西。
//! - 菜单 `pair_bench`（没有方块）：同样的格子，1 个圆石换 2 个泥土，双击收拢也从结果格拿；`plain_bench` 一样，但结果格照默认的，不拿。
//! - 多发的数据是这一次打开以来规则收到的按钮编号，照先后，逗号隔开。
//! - 界面自己画：左上角 (4, 4) 到 (20, 20) 按下发编号 [`SWITCH`]，(24, 4) 到 (40, 20) 发没有的编号 [`MISSING`]。

use glam::IVec3;
use modapi::client::{GuiGraphics, MapData};
use modapi::client::menu::{BlockMenuView, MenuClick, MenuPainter, MenuPart, MenuScreen, MenuScreenRegistrar};
use modapi::{BlockBehaviour, BlockCtx, BlockId, BlockMenu, BlockProps, Hit, InteractionResult, ItemProps, MenuItems, MenuKey, MenuSlot, MenuType, MoveTo, Player, Property, Registrar, Slot, Stack};
use std::sync::{Arc, Mutex};

/// 方块和菜单同名。
pub const BENCH: &str = "rmc_test_ai:bench";
/// 看原料格里地图的那一种，方块和菜单同名。
pub const MAP_BENCH: &str = "rmc_test_ai:map_bench";
/// 一份结果有 2 个、双击收拢时结果格也算的那一种，只有菜单。
pub const PAIR_BENCH: &str = "rmc_test_ai:pair_bench";
/// 同上，双击收拢照默认的。
pub const PLAIN_BENCH: &str = "rmc_test_ai:plain_bench";
/// 按了以后结果换成沙砾。
pub const SWITCH: i32 = 1;
/// 规则里没有的按钮。
pub const MISSING: i32 = 99;

#[derive(Default)]
struct Bench {
    buttons: Vec<i32>,
    gravel: bool,
}

impl BlockMenu for Bench {
    fn may_place(&self, _input: usize, stack: &Stack) -> bool {
        stack.name() == "cobblestone"
    }
    fn result(&mut self, inputs: &[Slot]) -> Slot {
        let out = if self.gravel { "gravel" } else { "dirt" };
        inputs[0].clone().filter(|s| s.name() == "cobblestone").and_then(|_| Stack::named(out, 1))
    }
    fn take(&mut self, inputs: &mut [Slot]) {
        inputs[0] = inputs[0].clone().and_then(|s| s.with(s.count - 1));
    }
    fn button(&mut self, id: i32, _items: &mut MenuItems) {
        self.buttons.push(id);
        if id == SWITCH {
            self.gravel = true;
        }
    }
    fn extra(&self) -> Vec<u8> {
        self.buttons.iter().map(i32::to_string).collect::<Vec<_>>().join(",").into_bytes()
    }
}

struct Opens(MenuKey);

impl BlockBehaviour for Opens {
    fn use_without_item(&self, c: &mut BlockCtx, _state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        c.open_menu(pos, self.0);
        InteractionResult::Success
    }
}

/// 界面：记着左上角在哪，好认按钮。
struct Painter(Mutex<(i32, i32)>);

impl MenuPainter for Painter {
    fn open(&self) -> Option<(i32, i32)> {
        Some((176, 166))
    }
    fn draw(&self, _g: &mut dyn GuiGraphics, _part: MenuPart) {}
    fn see_block(&self, view: &BlockMenuView, _inventory: &[Slot]) {
        *self.0.lock().unwrap() = (view.left, view.top);
    }
    fn mouse_clicked(&self, mouse: (i32, i32), button: u8) -> MenuClick {
        let (left, top) = *self.0.lock().unwrap();
        let (x, y) = (mouse.0 - left, mouse.1 - top);
        match x {
            _ if button != 0 || !(4..20).contains(&y) => MenuClick::Pass,
            4..20 => MenuClick::Button(SWITCH),
            24..40 => MenuClick::Button(MISSING),
            _ => MenuClick::Pass,
        }
    }
    fn close(&self) {}
}

/// `map_bench` 的规则：什么都收，什么也不出。
struct MapBench;

impl BlockMenu for MapBench {
    fn result(&mut self, _inputs: &[Slot]) -> Slot {
        None
    }
    fn take(&mut self, _inputs: &mut [Slot]) {}
}

/// `pair_bench` 的规则：1 个圆石换 2 个泥土。
struct PairBench;

impl BlockMenu for PairBench {
    fn result(&mut self, inputs: &[Slot]) -> Slot {
        inputs[0].as_ref().filter(|s| s.name() == "cobblestone").and_then(|_| Stack::named("dirt", 2))
    }
    fn take(&mut self, inputs: &mut [Slot]) {
        inputs[0] = inputs[0].as_ref().and_then(|s| s.with(s.count - 1));
    }
}

/// 界面看到的一张地图：(`version`, `scale`, `locked`)。
pub type SeenMap = (u32, u8, bool);

/// `map_bench` 的界面最后一次看到的 `BlockMenuView::maps`；还没看过是空的。
static SEEN_MAPS: Mutex<Vec<Option<SeenMap>>> = Mutex::new(Vec::new());

/// 取走 `map_bench` 的界面最后一次看到的地图，和原料格一一对应。
pub fn take_seen_maps() -> Vec<Option<SeenMap>> {
    std::mem::take(&mut *SEEN_MAPS.lock().unwrap())
}

struct MapPainter;

impl MenuPainter for MapPainter {
    fn open(&self) -> Option<(i32, i32)> {
        Some((176, 166))
    }
    fn draw(&self, _g: &mut dyn GuiGraphics, _part: MenuPart) {}
    fn see_block(&self, view: &BlockMenuView, _inventory: &[Slot]) {
        let see = |m: &Option<Arc<dyn MapData>>| m.as_ref().map(|m| (m.version(), m.scale(), m.locked()));
        *SEEN_MAPS.lock().unwrap() = view.maps.iter().map(see).collect();
    }
    fn close(&self) {}
}

fn quick_move(index: usize, _stack: &Stack) -> Vec<MoveTo> {
    if index < 2 { vec![MoveTo::new(2, 38, true)] } else { vec![MoveTo::new(0, 1, false)] }
}

pub(crate) fn register(r: &mut Registrar) {
    let ty = MenuType::new(vec![MenuSlot::input(0, 36, 37), MenuSlot::result(120, 37)], quick_move)
        .standard_inventory_slots(8, 84)
        .no_pickup_all()
        .block_rule(|| Box::new(Bench::default()));
    let key = r.menu_type("bench", ty);
    r.menu_screen(key, MenuScreen::painted(Arc::new(Painter(Mutex::new((0, 0))))));
    let block = r.block("bench", BlockProps::of().prop(Property::bool("lit")).default_value("lit", "false"), Opens(key));
    r.block_item(block, ItemProps::of());

    let slots = vec![MenuSlot::input(0, 36, 37), MenuSlot::input(1, 60, 37), MenuSlot::result(120, 37)];
    let ty = MenuType::new(slots, |_, _| Vec::new()).standard_inventory_slots(8, 84).block_rule(|| Box::new(MapBench));
    let key = r.menu_type("map_bench", ty);
    r.menu_screen(key, MenuScreen::painted(Arc::new(MapPainter)));
    let block = r.block("map_bench", BlockProps::of(), Opens(key));
    r.block_item(block, ItemProps::of());

    let pair = || {
        let slots = vec![MenuSlot::input(0, 36, 37), MenuSlot::result(120, 37)];
        MenuType::new(slots, quick_move).standard_inventory_slots(8, 84).block_rule(|| Box::new(PairBench))
    };
    for (path, ty) in [("pair_bench", pair().pickup_all_result()), ("plain_bench", pair())] {
        let key = r.menu_type(path, ty);
        r.menu_screen(key, MenuScreen::painted(Arc::new(MapPainter)));
    }
}
