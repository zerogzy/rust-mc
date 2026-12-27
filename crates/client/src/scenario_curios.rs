//! 场景测试：能力 `curios` 里要真的物品栏界面的（openspec 变更 curios-mod，specs/curios/spec.md）：按钮开合、小圆点。
//! 格子、按键、左上角的显示在 `mods/curios/tests/scenario/curios_panel.rs`，鞘翅和枪在 `curio.rs`。

use crate::curio::Worn;
use crate::gui::Gui;
use crate::gui::screen::{Screen, SlotRef, Tab};
use crate::testkit::{Flat, curios, curios_inv};
use ::game::Game;
use ::game::menu::Port;
use glam::DVec3;
use sim::item::Stack;
use sim::player::GameMode;

const GUI: (f32, f32) = (427.0, 240.0);
/// 生存、创造物品栏的左上角（176×166、195×136 居中）。
const SURVIVAL: (f32, f32) = (125.0, 37.0);
const CREATIVE: (f32, f32) = (116.0, 52.0);

struct Table {
    g: Game,
    w: Flat,
    gui: Gui,
    sc: Screen,
}

impl Table {
    fn new(creative: bool, installed: bool) -> Self {
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), if creative { GameMode::Creative } else { GameMode::Survival });
        let hooks = if installed { curios() } else { std::sync::Arc::new(sim::hooks::Hooks::empty()) };
        g.inv = if installed { curios_inv() } else { Default::default() };
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = GUI;
        g.open_own();
        let mut t = Self { g, w: Flat::default(), gui, sc: Screen::open_with(hooks, creative, Tab::Inventory, GUI, &[[false; 2]; 4]) };
        t.update();
        t
    }

    fn update(&mut self) {
        self.sc.update(&self.gui, &mut Port::new(&mut self.g, &mut self.w));
    }

    /// 在相对界面左上角 `(x, y)` 的地方点一下左键。
    fn click(&mut self, (left, top): (f32, f32), x: f32, y: f32) {
        let mut p = Port::new(&mut self.g, &mut self.w);
        self.sc.mouse_down(&mut self.gui, &mut p, left + x, top + y, 0, false);
        self.sc.mouse_up(&self.gui, &mut p, left + x, top + y, 0, false);
        self.update();
    }

    /// (饰品格在不在, 是不是创造那一面)。
    fn shows(&self) -> (bool, bool) {
        (self.sc.c.slots.contains(&SlotRef::Extra(0)), self.sc.c.creative)
    }
}

// curios / 饰品栏的面板 / 打开和关上
#[test]
fn button_opens_and_closes() {
    let mut t = Table::new(false, true);
    assert_eq!(t.shows(), (false, false), "一开始没有");
    // G：打开物品栏连同面板
    t.sc.wear(true);
    t.update();
    assert_eq!(t.shows(), (true, false));
    t.click(SURVIVAL, 33.0, 15.0);
    assert_eq!(t.shows(), (false, false), "点饰品按钮关上");
    t.click(SURVIVAL, 33.0, 15.0);
    assert_eq!(t.shows(), (true, false), "再点打开");
}

// curios / 饰品栏的面板 / 打开和关上（创造模式翻到生存那一面，关上翻回来）
#[test]
fn creative_flips_and_back() {
    let mut t = Table::new(true, true);
    assert_eq!(t.shows(), (false, true), "前提：创造那一面");
    t.click(CREATIVE, 80.0, 13.0);
    assert_eq!(t.shows(), (true, false));
    t.click(SURVIVAL, 33.0, 15.0);
    assert_eq!(t.shows(), (false, true));
}

// curios / 饰品栏的面板 / 小圆点
#[test]
fn dot_hides_the_back() {
    let mut t = Table::new(false, true);
    t.g.inv.extra.slots[0] = Stack::named("elytra", 1);
    t.sc.wear(true);
    t.update();
    assert!(t.g.inv.gear().wings, "前提：背上画着鞘翅");
    let dot = {
        let hooks = curios();
        let (x, y) = modapi::client::ClientContent::of(&hooks).side_panel().unwrap().slot_at(0);
        (x as f32 + 14.0, y as f32 + 2.0)
    };
    t.click(SURVIVAL, dot.0, dot.1);
    assert!(!t.g.inv.gear().wings, "点一下不画");
    assert!(t.g.inv.extra.slots[0].is_some() && t.g.inv.carried.is_none(), "东西没动");
    t.click(SURVIVAL, dot.0, dot.1);
    assert!(t.g.inv.gear().wings, "再点一下又画");
}

// curios / 饰品栏是可选的模组 / 默认不装；player-extra-slots / 模组能给玩家加格子 / 没有模组登记
#[test]
fn nothing_when_not_installed() {
    let mut t = Table::new(false, false);
    let was = t.sc.c.slots.clone();
    t.click(SURVIVAL, 33.0, 15.0);
    t.sc.wear(true);
    t.update();
    assert_eq!(t.sc.c.slots, was, "没有按钮，也打不开面板");
    assert!(!was.iter().any(|s| matches!(s, SlotRef::Extra(_))));
}
