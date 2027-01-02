//! 场景测试：连着专用服务器用织布机，和真的界面上的鼠标（openspec 变更 vanilla-extra-loom，`specs/vanilla-extra-loom/spec.md`）。
//! 单人的规则、界面的样子在模组的场景测试 `mods/vanilla_extra/tests/scenario/loom.rs`、`loom_screen.rs`。
//! 测试台是 [`crate::scenario_player_attachments::Party`]：真的专用服务器，两个客户端，三份各自装着模组的事件总线。

use ::game::inventory::Slot;
use ::game::menu::{ContainerInput, Port, SlotRef};
use ::game::{Action, Game};
use glam::{DVec3, IVec3};
use sim::item::Stack;
use modapi::client::{ClientContent, MouseScrollEvent};
use sim::menu::MenuTypes;
use sim::player::GameMode;
use sim::uses::Menu;
use vanilla_extra::banner::{Layer, layers};
use vanilla_extra::loom::NO_ITEM_REQUIRED;

use crate::camera::Controller;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::modscreen::{MouseIn, dispatch};
use crate::gui::screen::{Action as After, Screen};
use crate::options::Act;
use crate::scenario_player_attachments::Party;
use crate::testkit::{Flat, with_mods};

/// Alice 在 (0.5, -60, 0.5)，Bob 在 (2.5, -60, 0.5)，织布机在两个人中间往前一点。
const LOOM: IVec3 = IVec3::new(1, -60, 2);
/// 菜单里的格子：0 旗帜，1 染料，2 旗帜图案，3 结果，4 起是背包 27 格，31 起是快捷栏。
const RESULT: i16 = 3;
const HOTBAR: i16 = 31;

fn st(name: &str) -> Slot {
    let s = Stack::named(name, 1);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

fn layer(pattern: &str, color: &str) -> Layer {
    Layer::new(pattern, color).expect("应造得出这一层")
}

/// 开着的织布机里：三个原料格，结果，多发的数据（选中了第几种）。
fn inside(g: &Game) -> ([Slot; 3], Slot, Vec<u8>) {
    ([g.inv.craft[0].clone(), g.inv.craft[1].clone(), g.inv.craft[2].clone()], g.menu.get(&g.inv, SlotRef::Result), g.menu.payload.clone())
}

fn is_open(g: &Game) -> bool {
    matches!(g.menu.menu, Some(Menu::Block(at, key, _)) if at == LOOM && Some(key) == MenuTypes::of(&g.lv.hooks).by_name("minecraft:loom"))
}

/// 服务器上、`name` 自己的客户端上，织布机里都是 `want`。
#[track_caller]
fn both(p: &mut Party, name: &str, what: &str, want: &([Slot; 3], Slot, Vec<u8>)) {
    p.wait(what, |p| p.there(name, |g| inside(g)) == *want && inside(&p.client(name).c.game) == *want);
}

/// `name` 对着织布机按一下使用键，等两边都开着界面。
#[track_caller]
fn open(p: &mut Party, name: &str) {
    let me = &mut p.client(name).c.game.player;
    let d = LOOM.as_dvec3() + 0.5 - (me.pos + DVec3::Y * me.eye_height_target() as f64);
    (me.y_rot, me.x_rot) = ((-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.x.hypot(d.z)).to_degrees() as f32);
    p.run(2);
    p.client(name).c.act(Act::Use, true);
    p.run(1);
    p.client(name).c.act(Act::Use, false);
    p.wait(&format!("{name} 开着织布机的界面"), |p| p.there(name, |g| is_open(g)) && is_open(&p.client(name).c.game));
}

/// `name` Shift 点菜单里第 `slot` 格。
fn shift(p: &mut Party, name: &str, slot: i16) {
    let r = p.client(name);
    let container_id = r.c.game.menu.id;
    r.act(Action::ContainerClick { container_id, slot_num: slot, button_num: 0, input: ContainerInput::QuickMove });
}

/// 物品栏 36 格里的东西。
fn bag(g: &Game) -> Vec<Stack> {
    g.inv.items.iter().flatten().cloned().collect()
}

// vanilla-extra-loom / 织布机的界面 / 联机
#[test]
fn 联机() {
    with_mods(concat!(module_path!(), "::联机"), &[&vanilla_extra::MOD], || {
        let loom = world::blocks::reg().default_of("loom").expect("应有织布机");
        let mut p = Party::new(&[&vanilla_extra::MOD]);
        // 种子是随机的，超平坦也会放动物，别挡在织布机前面
        p.server.execute_console("gamerule spawn_mobs false");
        p.server.game_mut().mobs.list.clear();
        p.enter("Alice", 0);
        p.enter("Bob", 2);
        let out = p.server.execute_console(&format!("setblock {} {} {} loom", LOOM.x, LOOM.y, LOOM.z));
        assert_eq!(p.server.block(LOOM.x, LOOM.y, LOOM.z), Some(loom), "前提：放上了：{out:?}");
        // 手上（第 0 格）空着
        let give = |g: &mut Game, items: &[&str]| {
            g.inv = Default::default();
            items.iter().enumerate().for_each(|(i, n)| g.inv.items[1 + i] = st(n));
        };
        p.there("Alice", |g| give(g, &["white_banner", "red_dye"]));
        p.there("Bob", |g| give(g, &["black_banner", "lime_dye", "creeper_banner_pattern"]));
        p.wait("看得见织布机，物品栏到了", |p| {
            [("Alice", 2), ("Bob", 3)].iter().all(|&(name, n)| {
                let r = p.client(name);
                r.block(LOOM.to_array()) == Some(loom) && r.c.game.inv.selected == 0 && bag(&r.c.game).len() == n
            })
        });

        // 两个人都开着
        open(&mut p, "Alice");
        open(&mut p, "Bob");
        let empty = ([const { None }; 3], None, vec![-1i8 as u8]);
        both(&mut p, "Alice", "Alice 的是空的", &empty);
        both(&mut p, "Bob", "Bob 的是空的", &empty);

        // Alice 放旗和染料，选圆形
        shift(&mut p, "Alice", HOTBAR + 1);
        shift(&mut p, "Alice", HOTBAR + 2);
        both(&mut p, "Alice", "Alice 放好了，还没选", &([st("white_banner"), st("red_dye"), None], None, vec![-1i8 as u8]));
        let circle = NO_ITEM_REQUIRED.iter().position(|n| n.ends_with("circle")).expect("基本图案里应有圆形");
        let r = p.client("Alice");
        let container_id = r.c.game.menu.id;
        r.act(Action::ContainerButtonClick { container_id, button_id: circle as i32 });
        p.wait("Alice 的结果出来了", |p| inside(&p.client("Alice").c.game).1.is_some());
        let alice = p.there("Alice", |g| inside(g));
        assert_eq!((&alice.0, &alice.2), (&[st("white_banner"), st("red_dye"), None], &vec![circle as u8]));
        let made = alice.1.as_ref().expect("服务器上也有结果");
        assert_eq!((made.name(), made.count, layers(made)), ("white_banner", 1, vec![layer("circle", "red")]));
        both(&mut p, "Alice", "Alice 的两边一样", &alice);
        // 多走几刻，漏过去的也该到了
        p.run(10);
        assert_eq!(p.there("Bob", |g| inside(g)), empty, "服务器上 Bob 的还是空的");
        assert_eq!(inside(&p.client("Bob").c.game), empty, "Bob 看不到 Alice 的东西");

        // Bob 放他的，旗帜图案自动选中
        for slot in 1..=3 {
            shift(&mut p, "Bob", HOTBAR + slot);
        }
        p.wait("Bob 的结果出来了", |p| inside(&p.client("Bob").c.game).1.is_some());
        let bob = p.there("Bob", |g| inside(g));
        assert_eq!((&bob.0, &bob.2), (&[st("black_banner"), st("lime_dye"), st("creeper_banner_pattern")], &vec![0]));
        let bobs = bob.1.as_ref().expect("服务器上也有结果");
        assert_eq!((bobs.name(), bobs.count, layers(bobs)), ("black_banner", 1, vec![layer("creeper", "lime")]));
        both(&mut p, "Bob", "Bob 的两边一样", &bob);
        p.run(10);
        assert_eq!(p.there("Alice", |g| inside(g)), alice, "服务器上 Alice 的没有变");
        assert_eq!(inside(&p.client("Alice").c.game), alice, "Alice 看不到 Bob 的东西");

        // Alice 先拿走，Bob 的不受影响；Bob 再拿
        shift(&mut p, "Alice", RESULT);
        both(&mut p, "Alice", "Alice 的用完了", &empty);
        p.run(10);
        assert_eq!(p.there("Bob", |g| inside(g)), bob, "服务器上 Bob 的还在");
        assert_eq!(inside(&p.client("Bob").c.game), bob, "Bob 的客户端上也还在");
        shift(&mut p, "Bob", RESULT);
        both(&mut p, "Bob", "Bob 的用完了，旗帜图案还在", &([None, None, st("creeper_banner_pattern")], None, vec![-1i8 as u8]));

        // 各拿到各的
        for (name, got) in [("Alice", made), ("Bob", bobs)] {
            let want = std::slice::from_ref(got);
            assert_eq!(p.there(name, |g| bag(g)).as_slice(), want, "服务器上 {name} 的物品栏");
            p.wait(&format!("{name} 的客户端上也拿到了"), |p| bag(&p.client(name).c.game).as_slice() == want);
        }
    });
}

/// 单人开着织布机的界面，鼠标照窗口里那样走 [`dispatch`]。
struct Desk {
    c: Controller,
    w: Flat,
    gui: Gui,
    sc: Screen,
}

impl Desk {
    /// 放好 4 面白旗、4 个红染料，画过一次。
    fn new() -> Self {
        const UI: (f32, f32) = (427.0, 240.0);
        let hooks = crate::hooks::shared();
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.lv.set_hooks(hooks.clone());
        c.game.mobs.set_hooks(hooks.clone());
        c.game.inv = Default::default();
        c.game.open_own();
        let (at, loom) = (IVec3::new(0, 65, 2), world::blocks::reg().default_of("loom").expect("应有织布机"));
        let mut w = Flat::default();
        w.0.insert(at.to_array(), loom);
        let menu = Menu::Block(at, MenuTypes::of(&hooks).by_name("minecraft:loom").expect("应登记了菜单"), loom);
        c.game.open_menu(menu, loom, &mut w);
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = UI;
        let sc = Screen::try_block(menu, loom, &c.game.lv, UI, &[[false; 2]; 4]).expect("应打得开界面");
        c.game.inv.craft[..2].clone_from_slice(&[Stack::named("white_banner", 4), Stack::named("red_dye", 4)]);
        let mut d = Self { c, w, gui, sc };
        d.draw();
        d
    }

    /// 界面画过一次才知道格子里是什么。
    fn draw(&mut self) {
        let Self { c, w, gui, sc } = self;
        sc.update(gui, &mut Port::new(&mut c.game, w));
        let mut cv = Canvas::new(1.0, gui.atlas.white);
        sc.watch_maps(&c.game.inv, &c.replica.maps);
        sc.draw(gui, &mut cv, &c.game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
    }

    fn mouse(&mut self, (x, y): (f32, f32), input: MouseIn) {
        let hooks = crate::hooks::shared();
        let Self { c, w, gui, sc } = self;
        let mut port = Port::new(&mut c.game, w);
        sc.update(gui, &mut port);
        dispatch(ClientContent::of(&hooks), sc, gui, &mut port, x, y, false, input);
        sc.update(gui, &mut port);
        self.draw();
    }

    /// 点看得见的第 `k` 个图案按钮；176×166 的界面在 427×240 里居中。
    fn pick(&mut self, k: usize) {
        let at = (125.0 + 60.0 + (k % 4 * 14 + 7) as f32, 37.0 + 13.0 + (k / 4 * 14 + 7) as f32);
        self.mouse(at, MouseIn::Down(0));
        self.mouse(at, MouseIn::Up(0));
    }

    fn center(&self, r: SlotRef) -> (f32, f32) {
        self.sc.center_of(r).unwrap_or_else(|| panic!("界面里应有 {r:?}"))
    }
}

// vanilla-extra-loom / 织布机的界面 / 点图案：发出去，响一声，两样都只有一次
#[test]
fn clicking_a_pattern() {
    with_mods(concat!(module_path!(), "::clicking_a_pattern"), &[&vanilla_extra::MOD], || {
        let mut d = Desk::new();
        d.sc.actions.clear();
        d.pick(5);
        assert_eq!(d.c.game.menu.payload, [5], "选中了第 5 种");
        let made = inside(&d.c.game).1.expect("应有结果");
        assert_eq!(layers(&made), [layer(NO_ITEM_REQUIRED[5], "red")]);
        let sounds: Vec<_> = d.sc.actions.iter().map(|a| if let After::UiSound(n) = a { *n } else { "别的" }).collect();
        assert_eq!(sounds, ["ui.loom.select_pattern"]);
    });
}

// vanilla-extra-loom / 织布机的界面 / 滚轮归织布机：装着 Mouse Tweaks 时，在格子上滚也不动里面的东西
#[test]
fn the_wheel_belongs_to_the_loom() {
    let mods: Vec<_> = modlist::ALL.iter().copied().filter(|m| ["vanilla_extra", "mousetweaks"].contains(&m.id)).collect();
    assert_eq!(mods.len(), 2, "前提：两个模组都在");
    with_mods(concat!(module_path!(), "::the_wheel_belongs_to_the_loom"), &mods, || {
        let mut d = Desk::new();
        d.pick(0);
        let before = inside(&d.c.game);
        assert!(before.1.is_some(), "前提：有结果");
        for r in [SlotRef::Result, SlotRef::Craft(1)] {
            let at = d.center(r);
            d.mouse(at, MouseIn::Wheel(-1.0));
            assert_eq!((inside(&d.c.game), bag(&d.c.game)), (before.clone(), vec![]), "在 {r:?} 上滚");
        }
        d.pick(0);
        assert_eq!(d.c.game.menu.payload, [8], "清单往下滚了两行");

        // 对照：滚轮要是漏给了 Mouse Tweaks，染料就进物品栏了
        let (x, y) = d.center(SlotRef::Craft(1));
        let hooks = crate::hooks::shared();
        let Desk { c, w, sc, .. } = &mut d;
        let mut port = Port::new(&mut c.game, w);
        ClientContent::of(&hooks).fire_mouse_scrolled(&mut MouseScrollEvent { x: x as f64, y: y as f64, scroll_y: -1.0, shift: false }, &mut crate::gui::modscreen::ModScreen { sc, port: &mut port });
        assert!(!bag(&d.c.game).is_empty(), "前提：Mouse Tweaks 装着，会动格子");
    });
}
