//! 盖在容器界面上的一层接到客户端（openspec 变更 jei-mod，design.md D1、D3），接口见 [`modapi::client::overlay`]。
//!
//! 输入走 [`dispatch`]，不依赖窗口，`main.rs` 和测试都调它；画由 `Screen::draw` 调。

use super::screen::{Screen, Tab};
use crate::inventory::{Inventory, Slot, Stack};
use ::game::menu::recipe::{self, SPECIAL};
use ::game::menu::{Port, UiAct};
use modapi::client::ClientContent;
use modapi::client::key::{KeyInput, Mods};
use modapi::client::overlay::{ContainerActions, ContainerView, OverlayCtx, RecipeSource};
use modapi::client::recipe_view::Category;
use sim::rules::Recipe;
use std::collections::HashMap;
use world::BlockId;

/// 界面里的按键情况。
#[derive(Clone, Copy, Default)]
pub struct Pointer {
    pub mouse: (f32, f32),
    pub shift: bool,
    pub ctrl: bool,
}

/// 容器界面现在的样子。
pub fn view(sc: &Screen, inv: &Inventory, creative: bool, at: Pointer) -> ContainerView {
    let (left, right) = sc.bounds();
    ContainerView {
        left,
        right,
        mouse: at.mouse,
        shift: at.shift,
        ctrl: at.ctrl,
        station: sc.station(),
        click_area: sc.arrow(),
        stock: sc.stock(inv),
        under: sc.under(inv, at.mouse.0, at.mouse.1),
        carried: inv.carried.clone(),
        typing: sc.typing().is_some(),
        creative,
    }
}

/// 一次输入；鼠标键是界面里的编号（0 左、1 右、2 中）。
pub enum In<'a> {
    Down(u8),
    Up(u8),
    /// 认不得的鼠标键、松开键盘：盖住时吞掉。
    Other,
    /// 往上滚是正的。
    Wheel(f32),
    Key { key: KeyInput, text: Option<&'a str>, inventory: bool },
    Text(&'a str),
    Preedit(&'a str),
}

struct Actions<'a, 'b> {
    sc: &'a mut Screen,
    port: &'a mut Port<'b>,
}

impl ContainerActions for Actions<'_, '_> {
    fn place_world_recipe(&mut self, world: &sim::rules::WorldRules, id: u32, max: bool) {
        if !world.same(&self.port.game().menu.recipes) {
            return;
        }
        self.sc.place_world_recipe(self.port, id, max);
    }
    fn place_recipe(&mut self, r: &'static Recipe, max: bool) {
        self.sc.place_recipe(self.port, r, max);
    }
    fn add_fuel(&mut self, item: BlockId, max: bool) {
        self.sc.add_fuel(self.port, item, max);
    }
    fn set_creative_carried(&mut self, s: Slot) {
        self.port.ui(UiAct::CreativeCarried(s));
    }
}

/// 按先登记的先问，用掉了就不往下。返回真 = 用掉了。
#[allow(clippy::too_many_arguments)]
pub fn dispatch(content: &ClientContent, sc: &mut Screen, g: &mut super::Gui, port: &mut Port, creative: bool, at: Pointer, input: In, clipboard: &mut dyn FnMut() -> Option<String>) -> bool {
    content.overlays().iter().any(|mut o| {
        let v = view(sc, port.inv(), creative, at);
        let mut cx = OverlayCtx { view: &v, actions: &mut Actions { sc: &mut *sc, port: &mut *port }, font_width: &mut |s| g.text_width(s) as i32, clipboard: &mut *clipboard };
        let button = |b: u8| match b {
            0 => modapi::client::MOUSE_LEFT,
            1 => modapi::client::MOUSE_RIGHT,
            _ => modapi::client::MOUSE_MIDDLE,
        };
        match &input {
            In::Down(b) => o.mouse_pressed(button(*b), &mut cx),
            In::Up(b) => o.mouse_released(button(*b), &mut cx),
            In::Other => o.covers_screen(),
            In::Wheel(dy) => o.mouse_scrolled(*dy as f64, &mut cx),
            In::Key { key, text, inventory } => o.key_pressed(key, *text, *inventory, &mut cx),
            In::Text(t) => o.text_input(t, true),
            In::Preedit(t) => o.text_input(t, false),
        }
    })
}

/// 正在打字的输入框在哪。
pub fn field(content: &ClientContent) -> Option<[f32; 4]> {
    content.overlays().iter().find_map(|o| o.text_field())
}

/// 键盘事件换成接口里的。
pub fn key_input(code: winit::keyboard::KeyCode, shift: bool, ctrl: bool, alt: bool, repeat: bool) -> KeyInput {
    KeyInput { key: crate::modkeys::hid_code(code), mods: Mods { shift, ctrl, alt }, repeat }
}

/// 引擎手里的配方资料。
pub struct Source(pub sim::rules::WorldRules);

impl RecipeSource for Source {
    fn world_recipes(&self) -> sim::rules::WorldRules {
        self.0.clone()
    }
    fn items(&self) -> Vec<BlockId> {
        Tab::Search.items()
    }

    fn special(&self) -> Vec<(&'static Recipe, Vec<Stack>)> {
        SPECIAL.iter().map(|(r, o)| (r, o.clone())).collect()
    }

    /// 每件会坏的东西，和自己修、和材料修。结果拿铁砧的规则算。
    fn anvil(&self) -> Vec<(Stack, Vec<Stack>, Stack)> {
        let mut out = Vec::new();
        for i in self.items() {
            let s = Stack::new(i, 1);
            let max = s.durability();
            if max == 0 {
                continue;
            }
            let worn = Stack { damage: max / 4 * 3, ..s.clone() };
            let old = Stack { damage: max - 1, ..s.clone() };
            for (a, b) in [(worn.clone(), vec![worn]), (old, stacks(&recipe::materials(s.name())))] {
                if let Some(o) = b.first().and_then(|b| recipe::forge(Some(a.clone()), Some(b.clone()), "", "").0) {
                    out.push((a, b, o));
                }
            }
        }
        out
    }

    fn categories(&self) -> Vec<Category> {
        modapi::client::recipe_view::RecipeCategories::all(&crate::hooks::shared())
    }

    fn count(&self, stock: &[Slot]) -> HashMap<BlockId, u32> {
        recipe::stock(stock.iter())
    }

    fn can_craft(&self, r: &Recipe, have: &HashMap<BlockId, u32>) -> bool {
        recipe::assign(&r.key, have, 1).is_some()
    }
}

fn stacks(ids: &[BlockId]) -> Vec<Stack> {
    ids.iter().map(|&i| Stack::new(i, 1)).collect()
}
