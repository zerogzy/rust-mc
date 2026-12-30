//! 测试模组 `rmc_test_ai` 里能打开菜单的生物（openspec 变更 vanilla-extra-villagers，规格 mod-menus「对着生物的菜单」）。
//! 只用 `modapi` 的接口写。
//!
//! - 生物 `trader`：血 20，站着不动。右键打开它登记的菜单 `rmc_test_ai:trade`。
//! - 菜单 `trade`：格子 0 是原料格、1 是结果格，2 到 28 是背包，29 到 37 是快捷栏。原料格只收圆石和泥土；1 个圆石换 1 个泥土。
//!   Shift 点前两个格子倒着搬进玩家的 36 格，点玩家的格子试原料格。双击不收东西。
//! - 多发的数据是 [`TraderData::number`] 的十进制写法；换成一次 [`TraderData::trades`] 加一；按钮的编号记进
//!   [`TraderData::buttons`]；[`TraderData::closed`] 是关掉过几次；[`TraderData::shut`] 为真时菜单开不住；[`TraderData::title`] 是标题。
//! - 界面自己画：左上角 (4, 4) 到 (20, 20) 是一个按钮，按下发编号 [`BUTTON`]。

use modapi::client::menu::{EntityMenuView, MenuClick, MenuPainter, MenuPart, MenuScreen, MenuScreenRegistrar};
use modapi::client::GuiGraphics;
use modapi::{Attribute, AttributeSupplier, EntityClass, EntityFields, EntityMenu, EntityMenuCtx, EntityTypeBuilder, MenuItems, MenuSlot, MenuType, Mob, MobCategory, MoveTo, Registrar, Slot, Stack, Text, Used};
use std::sync::{Arc, Mutex};

pub const TRADER: &str = "rmc_test_ai:trader";
pub const TRADE: &str = "rmc_test_ai:trade";
/// 界面上那个按钮的编号。
pub const BUTTON: i32 = 3;

/// `trader` 的字段，不随存档。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraderData {
    pub number: i32,
    pub trades: i32,
    pub buttons: Vec<i32>,
    pub closed: i32,
    pub shut: bool,
    /// 菜单的标题。
    pub title: Option<Text>,
}

#[derive(Default)]
struct Trade {
    seen: TraderData,
    /// 这一次点击里换了几份、按了哪些按钮，还没办到生物身上。
    trades: i32,
    buttons: Vec<i32>,
}

impl EntityMenu for Trade {
    fn refresh(&mut self, m: &Mob) {
        self.seen = m.data::<TraderData>().cloned().unwrap_or_default();
    }
    fn still_valid(&self, m: &Mob, _player: u32) -> bool {
        !m.data::<TraderData>().is_some_and(|d| d.shut)
    }
    fn may_place(&self, _input: usize, stack: &Stack) -> bool {
        matches!(stack.name(), "cobblestone" | "dirt")
    }
    fn result(&mut self, inputs: &[Slot]) -> Slot {
        inputs[0].clone().filter(|s| s.name() == "cobblestone").and_then(|_| Stack::named("dirt", 1))
    }
    fn take(&mut self, inputs: &mut [Slot]) {
        inputs[0] = inputs[0].clone().and_then(|s| s.with(s.count - 1));
        self.trades += 1;
    }
    fn button(&mut self, id: i32, _items: &mut MenuItems) {
        self.buttons.push(id);
    }
    fn commit(&mut self, c: &mut EntityMenuCtx) {
        if let Some(d) = c.mob_mut().and_then(|m| m.data_mut::<TraderData>()) {
            d.trades += std::mem::take(&mut self.trades);
            d.buttons.append(&mut self.buttons);
        }
    }
    fn closed(&mut self, c: &mut EntityMenuCtx) {
        if let Some(d) = c.mob_mut().and_then(|m| m.data_mut::<TraderData>()) {
            d.closed += 1;
        }
    }
    fn title(&self) -> Option<Text> {
        self.seen.title.clone()
    }
    fn extra(&self) -> Vec<u8> {
        self.seen.number.to_string().into_bytes()
    }
}

/// 界面：记着左上角在哪，好认按钮。
struct Painter(Mutex<(i32, i32)>);

impl MenuPainter for Painter {
    fn open(&self) -> Option<(i32, i32)> {
        Some((176, 166))
    }
    fn draw(&self, _g: &mut dyn GuiGraphics, _part: MenuPart) {}
    fn see_entity(&self, view: &EntityMenuView, _inventory: &[Slot]) {
        *self.0.lock().unwrap() = (view.left, view.top);
    }
    fn mouse_clicked(&self, mouse: (i32, i32), button: u8) -> MenuClick {
        let (left, top) = *self.0.lock().unwrap();
        let on = (4..20).contains(&(mouse.0 - left)) && (4..20).contains(&(mouse.1 - top));
        if button == 0 && on { MenuClick::Button(BUTTON) } else { MenuClick::Pass }
    }
    fn close(&self) {}
}

fn quick_move(index: usize, _stack: &Stack) -> Vec<MoveTo> {
    if index < 2 { vec![MoveTo::new(2, 38, true)] } else { vec![MoveTo::new(0, 1, false)] }
}

pub(crate) fn register(r: &mut Registrar) {
    let ty = MenuType::new(vec![MenuSlot::input(0, 36, 37), MenuSlot::result(120, 37)], quick_move).standard_inventory_slots(8, 84).no_pickup_all();
    let key = r.menu_type("trade", ty);
    r.menu_screen(key, MenuScreen::painted(Arc::new(Painter(Mutex::new((0, 0))))));
    let class = EntityClass::animal()
        .should_drop_loot(false)
        .fields(EntityFields::of(TraderData::default))
        .menu(key, || Box::new(Trade::default()))
        .mob_interact(|x| x.menu(0).map_or(Used::Pass, |k| x.open_menu(k)));
    let kind = r.entity_type("trader", EntityTypeBuilder::of(class, MobCategory::Creature).sized(0.6, 1.95));
    r.entity_attributes(kind, AttributeSupplier::animal().add(Attribute::MaxHealth, 20.0).add(Attribute::MovementSpeed, 0.0));
}
