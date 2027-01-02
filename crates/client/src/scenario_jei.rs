//! 场景测试：配方查看接到真的容器界面上（openspec 变更 jei-mod，`specs/jei`、`specs/container-overlay`）。
//!
//! 自己的点击、搜索、书签在 `mods/jei` 里拿假界面测；这里测真的背包界面、真的配方资料、画得出来。

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::overlay::{In, Pointer, dispatch, view};
use crate::gui::screen::{Screen, Tab};
use crate::testkit::{Flat, recipe_table};
use ::game::Game;
use ::game::menu::Port;
use modapi::client::ClientContent;
use modapi::client::key::{KeyInput, Mods};
use modapi::client::recipe_view::Role;
use modtest::client::{DrawKind, Recorded};
use sim::item::Stack;
use sim::player::GameMode;
use sim::rules::rules;

// item-data / 铁砧的修理材料看组件 / 配方窗口的铁砧页
#[test]
fn 配方窗口的铁砧页() {
    use modapi::client::overlay::RecipeSource;

    crate::testkit::with_mods(concat!(module_path!(), "::配方窗口的铁砧页"), &[&vanilla_extra::MOD], || {
        let recipes = crate::gui::overlay::Source.anvil();
        let has = |item: &str, material: &str| {
            recipes.iter().any(|(a, choices, _)| a.name() == item && choices.iter().any(|b| b.name() == material))
        };
        assert!(has("iron_pickaxe", "iron_ingot"));
        assert!(has("leather_helmet", "leather"));
        assert!(!has("leather_helmet", "iron_ingot"));
    });
}

struct Bench {
    g: Gui,
    sc: Screen,
    game: Game,
    at: Pointer,
}

impl Bench {
    /// 480×270 的生存物品栏，装着 `mods`。
    fn new(mods: &[&modapi::ModDef]) -> Self {
        Self::with(modapi::build(mods, &modapi::Env::default()).expect("模组应通过启动检查").into())
    }

    fn with(hooks: std::sync::Arc<sim::hooks::Hooks>) -> Self {
        let mut g = Gui::new(None, None, "zh_cn");
        g.size = (480.0, 270.0);
        let mut game = Game::new(glam::DVec3::ZERO, GameMode::Survival);
        game.lv.hooks = hooks;
        game.inv.items[0] = Stack::named("oak_planks", 9);
        let sc = Screen::open(false, Tab::Inventory, g.size, &[[false; 2]; 4]);
        game.menu = sc.c.clone();
        let mut b = Self { g, sc, game, at: Pointer { mouse: (240.0, 200.0), ..Default::default() } };
        b.draw();
        b
    }

    fn draw(&mut self) {
        let mut cv = Canvas::new(1.0, self.g.atlas.white);
        self.g.mouse = self.at.mouse;
        self.sc.draw(&mut self.g, &mut cv, &self.game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
    }

    fn send(&mut self, i: In) -> bool {
        let hooks = self.game.lv.hooks.clone();
        let mut w = Flat::default();
        let mut port = Port::new(&mut self.game, &mut w);
        let used = dispatch(ClientContent::of(&hooks), &mut self.sc, &mut self.g, &mut port, false, self.at, i, &mut || None);
        self.sc.update(&mut self.g, &mut port);
        self.draw();
        used
    }

    fn click(&mut self, at: (f32, f32)) {
        self.at.mouse = at;
        assert!(self.send(In::Down(0)), "{at:?} 应归盖在上面的那一层");
        assert!(self.send(In::Up(0)));
    }

    fn key(&mut self, key: i32) -> bool {
        let key = KeyInput { key, mods: Mods { shift: self.at.shift, ctrl: self.at.ctrl, alt: false }, repeat: false };
        self.send(In::Key { key, text: None, inventory: false })
    }

    fn covered(&self) -> bool {
        ClientContent::of(&self.game.lv.hooks).overlays().iter().any(|o| o.covers_screen())
    }

    /// 鼠标说明里有 `key` 这一行的第一个点。
    fn spot(&self, key: &str) -> (f32, f32) {
        let hooks = &self.game.lv.hooks;
        let all = (0..270).step_by(3).flat_map(|y| (0..480).step_by(3).map(move |x| (x as f32, y as f32)));
        for m in all {
            let v = view(&self.sc, &self.game.inv, false, Pointer { mouse: m, ..self.at });
            let mut r = Recorded::new(480, 270);
            ClientContent::of(hooks).overlays().iter().for_each(|mut o| o.render_tooltip(&mut r, &v));
            if r.calls.iter().any(|d| d.kind == DrawKind::Tooltip && d.name == key) {
                return m;
            }
        }
        panic!("界面上没有哪里的说明是 {key}");
    }

    /// 列表第一格的中间：靠着右边排，一格 18，上面留 28。
    fn first(&self) -> (f32, f32) {
        let cols = ((480.0 - self.sc.bounds().1 - 12.0) / 18.0).floor().min(9.0);
        (480.0 - 6.0 - cols * 18.0 + 9.0, 37.0)
    }
}

// container-overlay / 盖在容器界面上的一层 / 摆配方；jei / 配方窗口 / 搜出来、看怎么做、摆好
#[test]
fn search_look_and_place() {
    let mut b = Bench::new(&[&jei::MOD]);
    assert!(!b.send(In::Down(0)), "界面自己的地方不归它");
    b.at.ctrl = true;
    assert!(b.key(9), "Ctrl+F 进搜索框");
    b.at.ctrl = false;
    assert!(crate::gui::overlay::field(ClientContent::of(&b.game.lv.hooks)).is_some(), "正在打字");
    assert!(b.send(In::Text("crafting_table")));
    let at = b.first();
    b.click(at);
    assert!(b.covered(), "点了列表里的工作台应打开配方窗口");
    let put = b.spot("jei.transfer");
    b.click(put);
    assert!(!b.covered());
    assert!(b.game.inv.craft[..4].iter().all(|s| s.clone().is_some_and(|s| s.count == 1)), "四块木板应摆进合成格：{:?}", b.game.inv.craft);
    assert_eq!(b.game.inv.items[0].clone().map(|s| s.count), Some(5));
}

// jei / 配方窗口 / 每一类每一页都画得出来
#[test]
fn every_page_draws() {
    let mut b = Bench::new(&[&jei::MOD]);
    let ([x, y, w, h], _) = b.sc.arrow().expect("背包有进度箭头");
    b.click((x + w / 2.0, y + h / 2.0));
    assert!(b.covered(), "点进度箭头应看全部合成配方");
    assert!(b.key(41) && !b.covered(), "Esc 关掉");
    b.at.mouse = b.first();
    assert!(b.key(24) || b.key(21), "列表第一格的东西应查得到配方");
    let title = b.spot("jei.show_all");
    b.click(title);
    for _ in 0..recipe_table().len() {
        for _ in 0..3 {
            assert!(b.key(78));
        }
        b.at.shift = true;
        assert!(b.key(78));
        b.at.shift = false;
    }
    assert!(b.covered());
}

// container-overlay / 盖在容器界面上的一层 / 没有登记时照原版
#[test]
fn nothing_without_the_mod() {
    let mut b = Bench::new(&[]);
    b.at.mouse = b.first();
    b.at.ctrl = true;
    assert!(!b.send(In::Down(0)) && !b.key(9) && !b.covered());
    assert!(crate::gui::overlay::field(ClientContent::of(&b.game.lv.hooks)).is_none());
}

// jei / 物品列表和搜索：放得下方块、但有自己编号的物品（米和野生稻都种出水稻）也列得出来
#[test]
fn lists_a_second_item_of_a_block() {
    let mods = modlist::selected(Some(&["jei", "kaleidoscope_cookery"])).expect("模组名单里有");
    crate::testkit::with_mods(concat!(module_path!(), "::lists_a_second_item_of_a_block"), &mods, || {
        let r = world::reg();
        assert!(r.items.iter().any(|i| i.block.is_some() && i.id >= world::blocks::ITEM_BASE), "前提：有这样的物品");
        let mut b = Bench::with(crate::hooks::shared());
        b.at.ctrl = true;
        assert!(b.key(9), "Ctrl+F 进搜索框");
        b.at.ctrl = false;
        assert!(b.send(In::Text("kaleidoscope_cookery")));
    });
}

// jei / 配方查看里有什么 / 每条配方都列出来
#[test]
fn every_recipe_is_listed() {
    let t = recipe_table();
    let uids: Vec<_> = t.iter().map(|c| c.uid).collect();
    assert_eq!(uids, ["crafting", "stonecutting", "smelting", "campfire", "compost", "smelting_fuel", "anvil"]); // 高炉、烟熏炉游戏里没有
    let id = |n: &str| Stack::named(n, 1).unwrap().id;
    let count = |n: &str, role: Role| t.iter().map(|c| c.list.iter().filter(|e| e.has(id(n), role)).count()).sum::<usize>();
    assert!(count("stick", Role::Out) >= 2 && count("oak_planks", Role::In) > 20 && count("glass", Role::Out) == 1);
    // 烟火之星：不带料、金粒、苦力怕的头、羽毛、钻石、加淡出颜色；火焰弹、荧石粉游戏里没有，不列
    assert_eq!(count("firework_star", Role::Out), 6);
    assert!(count("firework_rocket", Role::Out) >= 4 && count("filled_map", Role::Out) == 2);
    let stars = |n: &str| t.iter().flat_map(|c| &c.list).filter(|e| e.has(id(n), Role::In) && e.has(id("firework_star"), Role::Out)).count();
    assert_eq!(["charcoal", "glow_ink_sac"].map(stars), [0, 0], "原版不能拿它们做烟火之星");
    // 书签的名字不能重
    for c in t.iter().filter(|c| c.marks()) {
        let mut seen = std::collections::HashSet::new();
        for e in &c.list {
            assert!(seen.insert(e.key(c.uid)), "重复：{}", e.key(c.uid));
        }
    }
    // 摆法和合成规则对得上：照格子摆一遍，合出来的就是写的那样
    for e in &t[0].list {
        let grid: Vec<Option<Stack>> = e.slots[..9].iter().map(|s| s.items.first().cloned()).collect();
        if grid.iter().flatten().any(|s| ["filled_map", "firework_star"].contains(&s.name())) {
            continue; // 要看里面装的是什么
        }
        let got = rules().craft(&grid, 3).unwrap_or_else(|| panic!("合不出来：{}", e.key("crafting")));
        let want = e.out().unwrap();
        assert_eq!((got.id, got.count), (want.id, want.count), "{}", e.key("crafting"));
    }
}
