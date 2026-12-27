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
use modapi::client::recipe_view::{Category, Entry, Part, RecipeSlot, Role};
use sim::rules::{Recipe, rules};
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
        carried: inv.carried,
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
pub struct Source;

impl RecipeSource for Source {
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
            let worn = Stack { damage: max / 4 * 3, ..s };
            let old = Stack { damage: max - 1, ..s };
            for (a, b) in [(worn, vec![worn]), (old, stacks(&recipe::materials(s.name())))] {
                if let Some(o) = b.first().and_then(|&b| recipe::forge(Some(a), Some(b), "", "").0) {
                    out.push((a, b, o));
                }
            }
        }
        out
    }

    fn categories(&self) -> Vec<Category> {
        old_mods()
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

/// 遗留：家具模组和武器打印机的分类。这两个模组搬走时搬过去（old-mods-off）。
/// 家具的尺寸、位置照它的 JEI 插件，底图用它自己的。
fn old_mods() -> Vec<Category> {
    const A: &str = "minecraft:textures/furniture/gui/jei.png";
    const B: &str = "minecraft:textures/furniture/gui/jei2.png";
    let r = rules();
    let all = Tab::Search.items();
    let named = |l: &[&str]| l.iter().filter_map(|n| Stack::named(n, 1)).collect::<Vec<_>>();
    // 画在底图上的格子
    let bare = |x: f32, y: f32, role: Role, items: Vec<Stack>| RecipeSlot { x, y, role, big: false, bare: true, items };
    let plain = |slots, parts| Entry { slots, parts, shapeless: false, nth: 0, place: None };
    let of = |i: BlockId| stacks(&[i]);
    let mut out = Vec::new();
    let mut add = |uid: &'static str, icon: &str, w: f32, h: f32, stations: &[&str], list: Vec<Entry>| {
        if let Some(icon) = Stack::named(icon, 1) {
            let title = if uid == "printing" { "jei.printing".into() } else { format!("furniture.jei_category.{uid}") };
            out.push(Category { uid, title, icon, flame: false, w, h, stations: named(stations), list });
        }
    };
    for (uid, way, icon, size, uv, at, bar, bar_uv, secs) in [
        ("freezer_solidifying", "freeze", "light_fridge", [93.0, 36.0], [0.0, 0.0], [[7.0, 10.0], [67.0, 10.0]], [30.0, 9.0], [93.0, 0.0], [42.0, 28.0]),
        ("microwave_heating", "microwave", "light_microwave", [93.0, 36.0], [0.0, 154.0], [[7.0, 10.0], [67.0, 10.0]], [30.0, 9.0], [93.0, 154.0], [42.0, 28.0]),
        ("toaster_heating", "toast", "light_toaster", [105.0, 57.0], [151.0, 0.0], [[18.0, 4.0], [83.0, 19.0]], [52.0, 19.0], [93.0, 0.0], [64.0, 38.0]),
    ] {
        let list = r.bakes(way).into_iter().map(|(i, o, t)| {
            plain(
                vec![bare(at[0][0], at[0][1], Role::In, of(i)), bare(at[1][0], at[1][1], Role::Out, vec![o])],
                vec![Part::Image(A, 0.0, 0.0, [uv[0], uv[1], size[0], size[1]]), Part::Fill(A, bar[0], bar[1], [bar_uv[0], bar_uv[1], 24.0, 17.0], t as u32, false), Part::Time(secs[0], secs[1], t as u32)],
            )
        });
        let dark = icon.replace("light", "dark");
        let (a, b) = if uid == "freezer_solidifying" { ("light_freezer", "dark_freezer") } else { (icon, dark.as_str()) };
        add(uid, icon, size[0], size[1], &[a, b], list.collect());
    }
    let list = r.bakes("oven").into_iter().map(|(i, o, t)| {
        plain(
            vec![bare(58.0, 5.0, Role::In, of(i)), bare(58.0, 41.0, Role::Out, vec![o])],
            vec![
                Part::Image(B, 0.0, 0.0, [177.0, 0.0, 79.0, 62.0]),
                Part::Frames(B, 5.0, 10.0, [120.0, 0.0, 40.0, 40.0], 3, 2),
                Part::Fill(B, 57.0, 23.0, [160.0, 0.0, 17.0, 16.0], t as u32, true),
                Part::Time(14.0, 53.0, t as u32),
            ],
        )
    });
    add("oven_baking", "light_stove", 79.0, 62.0, &["light_stove", "dark_stove"], list.collect());
    // 煎锅：自己的，加上营火能烤的；烤架就是营火那些
    let spatula = named(&["spatula"]);
    let fry = r.bakes("fry");
    let camp: Vec<(BlockId, Stack, u16)> = all.iter().filter_map(|&i| r.campfire(i).map(|(o, t)| (i, Stack::new(o, 1), t))).collect();
    let cook = |pan: bool, (i, o, t): (BlockId, Stack, u16), own: bool| {
        let (image, bar, [ix, iy], [ox, oy], [sx, sy], at) = if pan {
            ([0.0, 72.0, 124.0, 82.0], ([71.0, 36.0], [93.0, 0.0, 24.0, 17.0]), [27.0, 6.0], [102.0, 36.0], [74.0, 8.0], [83.0, 55.0])
        } else {
            ([135.0, 57.0, 121.0, 79.0], ([68.0, 31.0], [133.0, 136.0, 24.0, 17.0]), [26.0, 6.0], [99.0, 31.0], [71.0, 3.0], [80.0, 50.0])
        };
        let mut parts = vec![Part::Image(A, 0.0, 0.0, image), Part::Fill(A, bar.0[0], bar.0[1], bar.1, t as u32, false), Part::Time(at[0], at[1], t as u32)];
        if !own && let Some(c) = Stack::named("campfire", 1) {
            parts.push(Part::Icon(ox, 5.0, c));
        }
        plain(vec![bare(ix, iy, Role::In, of(i)), bare(ox, oy, Role::Out, vec![o]), bare(sx, sy, Role::Show, spatula.clone())], parts)
    };
    let list = fry.iter().map(|&f| cook(true, f, true)).chain(camp.iter().filter(|c| fry.iter().all(|f| f.0 != c.0)).map(|&c| cook(true, c, false)));
    add("frying_pan_cooking", "frying_pan", 124.0, 82.0, &["frying_pan"], list.collect());
    add("grill_cooking", "red_grill", 121.0, 79.0, &["red_grill"], camp.iter().map(|&c| cook(false, c, false)).collect());
    let knives = named(&["knife"]);
    let list = r.slices().into_iter().map(|(i, o)| {
        plain(vec![bare(25.0, 6.0, Role::In, of(i)), bare(111.0, 10.0, Role::Out, vec![o]), bare(73.0, 11.0, Role::Show, knives.clone())], vec![Part::Image(A, 0.0, 0.0, [0.0, 36.0, 133.0, 36.0])])
    });
    add("cutting_board_slicing", "knife", 133.0, 36.0, &["oak_cutting_board"], list.collect());
    let list = r.combine.iter().map(|(l, o)| {
        let mut slots: Vec<RecipeSlot> = l.iter().enumerate().map(|(i, ids)| bare(25.0, 69.0 - i as f32 * 16.0, Role::In, stacks(ids))).collect();
        slots.push(bare(77.0, 69.0, Role::Out, vec![*o]));
        plain(slots, vec![Part::Image(A, 0.0, 0.0, [157.0, 156.0, 99.0, 100.0])])
    });
    add("cutting_board_combining", "oak_cutting_board", 99.0, 100.0, &["oak_cutting_board"], list.collect());
    let list = r.workbench.iter().map(|b| {
        let n = b.need.len();
        let (w, h) = (n.clamp(1, 3) as f32 * 18.0, n.div_ceil(3).clamp(1, 3) as f32 * 18.0);
        let mut parts = vec![Part::Image(B, 0.0, 0.0, [0.0, 0.0, 118.0, 64.0])];
        let mut slots = Vec::new();
        for (i, (ids, c)) in b.need.iter().enumerate() {
            let (x, y) = (6.0 + (i % 3) as f32 * 18.0 + (54.0 - w) / 2.0, 6.0 + (i / 3) as f32 * 18.0 + (54.0 - h) / 2.0);
            parts.push(Part::Image(B, x - 1.0, y - 1.0, [0.0, 64.0, 18.0, 18.0]));
            slots.push(bare(x, y, Role::In, ids.iter().map(|&i| Stack::new(i, *c)).collect()));
        }
        slots.push(bare(96.0, 24.0, Role::Out, vec![b.out]));
        plain(slots, parts)
    });
    add("workbench_constructing", "workbench", 118.0, 64.0, &["workbench"], list.collect());

    let print = |p: &crate::guns::data::Print| {
        let slot = |x, y, role, items| RecipeSlot { x, y, role, big: role == Role::Out, bare: false, items };
        let need = p.need.iter().enumerate().map(|(i, (n, c))| {
            let items = crate::guns::ui::choices(n).into_iter().map(|s| Stack { count: *c as u8, ..s }).collect();
            slot((i % 3 * 18 + 1) as f32, (i / 3 * 18 + 1) as f32, Role::In, items)
        });
        let out = slot(95.0, 10.0, Role::Out, vec![Stack { count: p.count as u8, ..Stack::new(p.id, 1) }]);
        plain(need.chain([out]).collect(), vec![Part::Arrow(61.0, 10.0)])
    };
    add("printing", "printer", 116.0, 36.0, &["printer"], crate::guns::data::data().prints.iter().map(print).collect());
    out
}
