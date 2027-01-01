//! 场景测试：能力 polymorph、container-render（openspec 变更 polymorph-mod）。
//!
//! 开真的生存物品栏，鼠标事件走 [`dispatch`]，画图记在 [`Recorded`] 里。现在的配方表里没有一种摆法合出两样的，
//! 所以直接把"能合出石头和泥土"填进容器（`outs`、`grid_was`），结果格照样由容器自己算。

use crate::gui::Gui;
use crate::gui::modscreen::{ModScreen, MouseIn, dispatch, render};
use crate::gui::screen::{Screen, SlotRef, Tab};
use crate::inventory::Inventory;
use crate::testkit::with_port;
use modapi::client::{ClientContent, ContainerScreen};
use modtest::client::{DrawKind, Recorded};
use sim::item::Stack;

const UI: (f32, f32) = (640.0, 360.0);

struct Rig {
    hooks: modapi::Hooks,
    g: Gui,
    sc: Screen,
    inv: Inventory,
    lv: sim::level::Level,
}

impl Rig {
    /// `outs` 是现在的摆法能合出来的。
    fn new(mods: &[&str], creative: bool, outs: &[&str]) -> Self {
        let mods = modlist::selected(Some(mods)).unwrap();
        let hooks = modapi::build(&mods, &modapi::Env::default()).unwrap();
        let mut g = Gui::new(None, None, "en_us");
        g.size = UI;
        let sc = Screen::open(creative, Tab::Inventory, UI, &[[false; 2]; 4]);
        let mut r = Self { hooks, g, sc, inv: Inventory::default(), lv: sim::level::Level::new(1) };
        r.sc.c.outs = outs.iter().map(|n| Stack::named(n, 1).unwrap()).collect();
        r.sc.c.grid_was = Some(r.inv.craft[..4].to_vec());
        r.sc.c.calc(&r.inv);
        r
    }

    fn press(&mut self, (x, y): (i32, i32), button: u8) {
        let Self { hooks, g, sc, inv, lv } = self;
        with_port(sc, inv, lv, |sc, port| {
            dispatch(ClientContent::of(hooks), sc, g, port, x as f32, y as f32, false, MouseIn::Down(button));
        });
        g.mod_mouse_held = None;
        self.sc.c.calc(&self.inv);
    }

    fn draw(&self, (x, y): (i32, i32)) -> Recorded {
        let mut r = Recorded::new(UI.0 as i32, UI.1 as i32);
        render(ClientContent::of(&self.hooks), &self.sc, &mut r, (x as f32, y as f32));
        r
    }

    fn result(&self) -> Option<&'static str> {
        self.sc.c.result.clone().map(|s| s.name())
    }

    /// 结果格左上角在屏幕上的位置。
    fn at(&self) -> (i32, i32) {
        let (x, y) = self.sc.test_slot_center(self.sc.test_slot_of(SlotRef::Result).unwrap());
        (x as i32 - 8, y as i32 - 8)
    }
}

const FAR: (i32, i32) = (1, 1);

// polymorph / 一种摆法挑一样结果 / 挑第二样
#[test]
fn picks_the_second() {
    let mut r = Rig::new(&["polymorph"], false, &["stone", "dirt"]);
    let (x, y) = r.at();
    assert_eq!(r.result(), Some("stone"));
    let d = r.draw(FAR);
    assert_eq!(d.calls.iter().map(|c| (c.name.as_str(), c.x, c.y, c.w, c.h)).collect::<Vec<_>>(), [("polymorph:selector_button", x, y - 22, 16, 16)], "没展开时只有按钮");
    r.press((x + 8, y - 14), 0);
    let second = (x - 4 - 25 + 13 + 25, y - 22 - 26);
    let d = r.draw((second.0 + 12, second.1 + 12));
    assert_eq!(d.using("polymorph:current_output").iter().map(|c| (c.x, c.y)).collect::<Vec<_>>(), [(second.0 - 25, second.1)]);
    assert_eq!(d.using("polymorph:output_button_highlighted").iter().map(|c| (c.x, c.y)).collect::<Vec<_>>(), [second]);
    let of = |k| d.calls.iter().filter(|c| c.kind == k).map(|c| (c.name.as_str(), c.x, c.y)).collect::<Vec<_>>();
    assert_eq!(of(DrawKind::Item), [("stone", second.0 - 21, second.1 + 4), ("dirt", second.0 + 4, second.1 + 4)]);
    assert_eq!(of(DrawKind::Tooltip), [("dirt", second.0 + 12, second.1 + 12)]);
    r.press((second.0 + 12, second.1 + 12), 0);
    assert_eq!(r.result(), Some("dirt"));
    assert_eq!(r.draw(FAR).calls.len(), 1, "选完收起来");
}

// polymorph / 一种摆法挑一样结果 / 点别处收起
#[test]
fn click_elsewhere_closes() {
    let mut r = Rig::new(&["polymorph"], false, &["stone", "dirt"]);
    r.inv.items[9] = Stack::named("oak_log", 5);
    let (x, y) = r.at();
    let slot = r.sc.test_slot_center(r.sc.test_slot_of(SlotRef::Inv(9)).unwrap());
    let slot = (slot.0 as i32, slot.1 as i32);
    r.press((x + 8, y - 14), 0);
    assert!(r.draw(FAR).calls.len() > 1, "前提：展开了");
    r.press(slot, 0);
    assert_eq!(r.draw(FAR).calls.len(), 1, "收起来了");
    assert!(r.inv.carried.is_none() && r.inv.items[9].is_some(), "这一下没点到格子");
    r.press(slot, 0);
    assert!(r.inv.carried.is_some(), "收起以后点格子照常拿起来");
}

// polymorph / 一种摆法挑一样结果 / 只有一样
#[test]
fn one_result_has_no_button() {
    let r = Rig::new(&["polymorph"], false, &["stone"]);
    assert!(r.draw(FAR).calls.is_empty());
}

// polymorph / 没装时照原版 / 没有按钮
#[test]
fn nothing_without_the_mod() {
    let mut r = Rig::new(&[], false, &["stone", "dirt"]);
    let (x, y) = r.at();
    for p in [(x + 8, y - 14), (x + 21, y - 36)] {
        r.press(p, 0);
        assert!(r.draw(p).calls.is_empty());
        assert_eq!(r.result(), Some("stone"));
    }
}

// container-render / 容器界面画完以后的事件 / 工作台里能合出两样、创造模式；模组挑合成结果 / 选第二样
#[test]
fn crafting_results_for_mods() {
    let mut r = Rig::new(&[], false, &["stone", "dirt"]);
    let at = r.at();
    let c = r.sc.crafting_results().unwrap();
    assert_eq!((c.x, c.y, c.selected), (at.0, at.1, Some(0)));
    assert_eq!(c.list.iter().map(|s| s.name()).collect::<Vec<_>>(), ["stone", "dirt"]);
    with_port(&mut r.sc, &mut r.inv, &mut r.lv, |sc, port| {
        let mut m = ModScreen { sc, port };
        m.select_crafting_result(5);
        m.select_crafting_result(1);
    });
    r.sc.c.calc(&r.inv);
    assert_eq!(r.result(), Some("dirt"));
    assert_eq!(r.sc.crafting_results().unwrap().selected, Some(1));
    assert_eq!(Rig::new(&[], true, &["stone", "dirt"]).sc.crafting_results(), None, "创造模式没有");
}

/// 摆的东西变了、只剩一样时，结果跟着变，按钮没了。
#[test]
fn grid_change_recalculates() {
    let mut r = Rig::new(&["polymorph"], false, &["stone", "dirt"]);
    r.inv.craft[0] = Stack::named("oak_log", 1);
    r.sc.c.calc(&r.inv);
    assert_eq!(r.sc.c.outs.len(), 1);
    assert!(r.draw(FAR).calls.is_empty());
}

/// 自带的贴图都在，能解码，名字就是画的时候用的。
#[test]
fn sprites_are_bundled() {
    let mut j = modjar::Jars::empty();
    j.add_bundled("polymorph", modlist::resources("polymorph").unwrap());
    let mut g = Gui::new(None, None, "en_us");
    g.mod_jars = Some(Box::leak(Box::new(j)));
    for n in ["selector_button", "output_button", "current_output"] {
        for n in [n.to_owned(), format!("{n}_highlighted")] {
            assert!(g.mod_sprite(&format!("polymorph:{n}")).is_some(), "{n}");
        }
    }
}
