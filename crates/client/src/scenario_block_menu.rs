//! 场景测试：对着方块的合成菜单（openspec 变更 vanilla-extra-cartography，`specs/mod-menus/spec.md`，7 个场景）。
//!
//! 约定：
//! - 测试本体用 `testkit::with_mods` 在子进程里跑，只装 `rmc_test_ai`；方块是它的 `bench`（`modtest::testbench`）：
//!   原料格 1 个圆石换 1 个泥土，按过按钮 1 以后换 1 个沙砾，多发的数据是规则收到过的按钮；
//! - 单人的（[`Solo`]）用真的 `Controller`，按使用键点准星指着的方块；要打开什么从 `Controller::open` 取，照 `App::open_block`
//!   打开；点格子走 `Screen::mouse_down`、`mouse_up`；
//! - 专用服务器是同一个线程里真的服务器，只用回环地址，客户端照 `App::remote_screen` 开界面；
//! - 原料格是 `SlotRef::Craft(0)`，结果格是 `SlotRef::Result`；期望值一律来自规格。

use std::sync::Arc;
use std::time::Instant;

use ::game::inventory::Slot;
use ::game::menu::{Port, SlotRef};
use ::game::{Action, Game, NoHost, Someone};
use glam::{DVec3, IVec3};
use modtest::testai;
use modtest::testbench::{BENCH, MISSING, PAIR_BENCH, PLAIN_BENCH, SWITCH};
use net::Scheme;
use server::DedicatedServer;
use sim::commands::Me;
use sim::hooks::Hooks;
use sim::item::Stack;
use sim::menu::{MenuKey, MenuTypes};
use sim::player::GameMode;
use sim::uses::Menu;
use world::BlockId;

use crate::camera::Controller;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::Screen;
use crate::options::Act;
use crate::scenario_remote_world::{self as remote, LONG, Remote, TempDir, nap};
use crate::testkit::{Flat, with_mods};

const GUI: (f32, f32) = (427.0, 240.0);
const BOOKS: [[bool; 2]; 4] = [[false; 2]; 4];
/// 176×166 的界面在 427×240 里居中，左上角在这里。
const ORIGIN: (f32, f32) = (125.0, 37.0);
const INPUT: SlotRef = SlotRef::Craft(0);
/// 单人的方块在这里：玩家站在 (0.5, 64, 0.5)，眼睛高 65.62，正对着它朝 −Z 的那一面（z = 2）。
const AT: IVec3 = IVec3::new(0, 65, 2);

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

fn bench() -> BlockId {
    world::blocks::reg().default_of(BENCH).unwrap_or_else(|| panic!("前提：应有方块 {BENCH}"))
}

/// 测试方块的另一个状态。
fn other_state() -> BlockId {
    let r = world::blocks::reg();
    let s = r.with(bench(), "lit", "true");
    assert!(s != bench() && r.block(s).name == r.block(bench()).name, "前提：同一种方块，状态不同");
    s
}

fn key() -> MenuKey {
    MenuTypes::of(&crate::hooks::shared()).by_name(BENCH).unwrap_or_else(|| panic!("前提：应有菜单类型 {BENCH}"))
}

/// 物品栏 36 格里有东西的。
fn bag(g: &Game) -> Vec<Slot> {
    g.inv.items.iter().filter(|s| s.is_some()).cloned().collect()
}

fn result(g: &Game) -> Slot {
    g.menu.get(&g.inv, SlotRef::Result)
}

fn gui() -> Gui {
    let mut g = Gui::new(None, None, "zh_cn");
    g.size = GUI;
    g
}

/// 左键在界面的 `at` 点一下（按下、松开），前后各照权威那边抄一份，和 main.rs 一样。
fn press(sc: &mut Screen, gui: &mut Gui, g: &mut Game, w: &mut Flat, (x, y): (f32, f32)) {
    let mut port = Port::new(g, w);
    sc.update(gui, &mut port);
    sc.mouse_down(gui, &mut port, x, y, 0, false);
    sc.mouse_up(gui, &mut port, x, y, 0, false);
    sc.update(gui, &mut port);
}

fn center(sc: &Screen, r: SlotRef) -> (f32, f32) {
    sc.center_of(r).unwrap_or_else(|| panic!("界面里应有 {r:?}"))
}

/// 从 `eye` 看着 `to` 的偏航、俯仰。
fn look(eye: DVec3, to: DVec3) -> (f32, f32) {
    let d = to - eye;
    ((-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.x.hypot(d.z)).to_degrees() as f32)
}

// ---------------------------------------------------------------- 单人

/// 一局单人：生存玩家站在 (0.5, 64, 0.5)，物品栏空着，[`AT`] 是测试方块。
struct Solo {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
    gui: Gui,
}

impl Solo {
    fn new() -> Self {
        let hooks = crate::hooks::shared();
        let at = DVec3::new(0.5, 64.0, 0.5);
        let mut c = Controller::new(at, GameMode::Survival);
        c.game.lv.set_hooks(hooks.clone());
        c.game.mobs.set_hooks(hooks);
        c.game.place(at, 0.0, 0.0);
        c.game.time.set(6000.0);
        c.game.inv = Default::default();
        c.game.open_own();
        let mut w = Flat::default();
        w.0.insert(AT.to_array(), bench());
        let fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        let mut s = Self { c, w, fx, gui: gui() };
        for _ in 0..3 {
            s.tick();
        }
        s
    }

    /// 走一刻。
    fn tick(&mut self) {
        let n = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, n + 1, "前提：一次正好走一刻");
    }

    /// 准星对准方块中间，按一下使用键，照 `App::open_block` 打开它的界面，走一刻还开着。
    fn open(&mut self) -> Screen {
        assert_eq!(self.c.game.menu.menu, None, "前提：点之前没开着别的菜单");
        let p = &mut self.c.game.player;
        (p.y_rot, p.x_rot) = look(p.pos + DVec3::Y * p.eye_height_target() as f64, AT.as_dvec3() + 0.5);
        assert!(self.c.act(Act::Use, true), "前提：使用键归 Controller 管");
        self.tick();
        self.c.act(Act::Use, false);
        let want = Menu::Block(AT, key(), bench());
        assert_eq!(self.c.open.take(), Some(want), "右键测试方块应打开它登记的菜单，对着这一格");
        let sc = Screen::try_block(want, bench(), &self.c.game.lv, GUI, &BOOKS).expect("bench 登记了界面，应打开");
        self.c.game.open_menu(want, bench(), &mut self.w);
        self.tick();
        assert_eq!(self.c.game.menu.menu, Some(want), "走过一刻应还开着这种菜单");
        assert!(!self.c.close, "不应叫界面关掉");
        assert!(!self.c.game.lv.entities.contains_key(&AT), "这一格不需要方块实体");
        sc
    }

    fn press(&mut self, sc: &mut Screen, at: (f32, f32)) {
        press(sc, &mut self.gui, &mut self.c.game, &mut self.w, at);
    }

    /// 打开菜单，把 5 个圆石从快捷栏第 0 格放进原料格。
    fn open_with_input(&mut self) -> Screen {
        self.c.game.inv.items[0] = st("cobblestone", 5);
        let mut sc = self.open();
        for r in [SlotRef::Inv(0), INPUT] {
            let at = center(&sc, r);
            self.press(&mut sc, at);
        }
        let inv = &self.c.game.inv;
        assert_eq!((inv.craft[0].clone(), inv.carried.clone()), (st("cobblestone", 5), None), "前提：5 个圆石都在原料格里");
        assert!(bag(&self.c.game).is_empty(), "前提：物品栏是空的");
        sc
    }

    /// 把方块换成空气，走一刻。
    fn dig(&mut self) {
        self.w.0.insert(AT.to_array(), world::AIR);
        self.tick();
    }

    /// 传送到离方块朝 −Z 的那一面正好 `gap` 格的地方，走一刻。
    fn teleport_off(&mut self, gap: f64) {
        let z = AT.z as f64 - gap;
        self.c.game.teleport(0.5, Some(64.0), z);
        self.tick();
        let at = self.c.game.player.pos;
        assert!((at - DVec3::new(0.5, 64.0, z)).length() < 0.01, "前提：传送到了，在 {at}");
    }

    /// 权威一侧关掉了，也叫界面关掉；5 个圆石回到了物品栏，只有一份。
    #[track_caller]
    fn assert_closed_with_items_back(&self) {
        assert_eq!(self.c.game.menu.menu, None, "菜单应关了");
        assert!(self.c.close, "应叫界面关掉");
        assert_eq!(bag(&self.c.game), [st("cobblestone", 5)], "5 个圆石应回到玩家的物品栏");
        assert_eq!(self.c.game.inv.craft[0], None, "原料格里不应还有一份");
        assert!(self.c.game.drops.list.is_empty(), "放得下，不应掉出来");
    }
}

fn solo(test: &str, body: impl FnOnce(Solo)) {
    with_mods(test, &[&testai::MOD], || body(Solo::new()));
}

// ---------------------------------------------------------------- 对着方块的合成菜单

/// 能力 mod-menus / 需求「对着方块的合成菜单」 / 场景「放原料出结果」
#[test]
fn 放原料出结果() {
    solo(concat!(module_path!(), "::放原料出结果"), |mut s| {
        let mut sc = s.open_with_input();
        let at = center(&sc, SlotRef::Result);
        s.press(&mut sc, at);
        let inv = &s.c.game.inv;
        assert_eq!(inv.carried, st("dirt", 1), "鼠标上应是 1 个泥土");
        assert_eq!(inv.craft[0], st("cobblestone", 4), "原料格应剩 4 个圆石");
    });
}

/// 能力 mod-menus / 需求「对着方块的合成菜单」（没有单独的场景，需求里写着"收什么由登记的规则决定"）
#[test]
fn 规则不收的放不进去() {
    solo(concat!(module_path!(), "::规则不收的放不进去"), |mut s| {
        s.c.game.inv.items[0] = st("stone", 5);
        let mut sc = s.open();
        for r in [SlotRef::Inv(0), INPUT] {
            let at = center(&sc, r);
            s.press(&mut sc, at);
        }
        let inv = &s.c.game.inv;
        assert_eq!((inv.craft[0].clone(), inv.carried.clone()), (None, st("stone", 5)), "石头应还在鼠标上");
    });
}

/// 服务端那样的一局：不经过界面。生存玩家站在 (0.5, 64, 0.5)，物品栏空着，[`AT`] 是测试方块。
fn authority() -> (Game, Flat) {
    let hooks = crate::hooks::shared();
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.lv.set_hooks(hooks.clone());
    g.mobs.set_hooks(hooks);
    (g.player.on_ground, g.player.flying, g.spawned) = (true, false, true);
    g.inv = Default::default();
    let mut w = Flat::default();
    w.0.insert(AT.to_array(), bench());
    (g, w)
}

/// 右键测试方块朝 −Z 的那一面。
fn use_bench(g: &mut Game, w: &mut Flat) {
    let hit = sim::collide::BlockHit { pos: AT, normal: -IVec3::Z, point: AT.as_dvec3() + DVec3::new(0.5, 0.5, 0.0), inside: false };
    g.act(Action::UseItemOn { hit }, w);
}

/// 左键点编号 `container_id` 的菜单的第 0 格（原料格）。
fn click_input(g: &mut Game, w: &mut Flat, container_id: i32) {
    g.act(Action::ContainerClick { container_id, slot_num: 0, button_num: 0, input: ::game::menu::ContainerInput::Pickup }, w);
}

/// 能力 mod-menus / 需求「对着方块的合成菜单」 / 场景「两个人各开各的」
///
/// 两个人在同一个世界里，动作和打开界面走服务端办每个人的包的那条路（`Game::act`、`server::action::opened`）。
#[test]
fn 两个人各开各的() {
    with_mods(concat!(module_path!(), "::两个人各开各的"), &[&testai::MOD], || {
        let (mut g, mut w) = authority();
        let mut other = Someone::new(Me::new("乙", 2), GameMode::Survival);
        other.player.pos = DVec3::new(1.5, 64.0, 0.5);
        (other.player.on_ground, other.spawned) = (true, true);
        let (a, b) = (g.id, g.join(other));

        for id in [a, b] {
            g.as_player(id, |g| use_bench(g, &mut w)).expect("在场");
        }
        let round = g.tick_all(&mut w, &mut [] as &mut [(u32, NoHost)]);
        server::action::opened(&mut g, &mut w, &round);
        let open = Some(Menu::Block(AT, key(), bench()));
        for id in [a, b] {
            assert_eq!(g.as_player(id, |g| g.menu.menu), Some(open), "{id} 号开着这一格的菜单");
        }

        // 甲把鼠标上的 5 个圆石放进去
        g.as_player(a, |g| {
            g.inv.carried = st("cobblestone", 5);
            let id = g.menu.id;
            click_input(g, &mut w, id);
        });
        g.tick_all(&mut w, &mut [] as &mut [(u32, NoHost)]);
        let seen = |g: &mut Game, id| g.as_player(id, |g| (g.menu.menu, g.menu.get(&g.inv, INPUT), result(g))).expect("在场");
        assert_eq!(seen(&mut g, a), (open, st("cobblestone", 5), st("dirt", 1)), "前提：甲的放进去了");
        assert_eq!(seen(&mut g, b), (open, None, None), "乙的原料格应还是空的");
    });
}

/// 双击收拢从结果格拿（`MenuType::pickup_all_result`）：来回两遍各拿一整份，放不下一整份就不拿（`Slot.tryRemove`）。
/// 没有单独的场景：织布机的一份只有 1 面旗，碰不到"放不下一整份"。
#[test]
fn 双击收拢结果整份拿() {
    with_mods(concat!(module_path!(), "::双击收拢结果整份拿"), &[&testai::MOD], || {
        let pair = MenuTypes::of(&crate::hooks::shared()).by_name(PAIR_BENCH).expect("前提：应有菜单类型");
        for (held, after, left) in [(10, 14, 3), (61, 63, 4), (63, 63, 5)] {
            let (mut g, mut w) = authority();
            g.open_menu(Menu::Block(AT, pair, bench()), bench(), &mut w);
            g.inv.carried = st("cobblestone", 5);
            let container_id = g.menu.id;
            click_input(&mut g, &mut w, container_id);
            assert_eq!((g.menu.get(&g.inv, INPUT), result(&g)), (st("cobblestone", 5), st("dirt", 2)), "前提：放进去了");
            g.inv.carried = st("dirt", held);
            // 第 2 格是空的背包格
            g.act(Action::ContainerClick { container_id, slot_num: 2, button_num: 0, input: ::game::menu::ContainerInput::PickupAll }, &mut w);
            assert_eq!((&g.inv.carried, g.menu.get(&g.inv, INPUT)), (&st("dirt", after), st("cobblestone", left)), "手上原来 {held} 个");
        }
    });
}

/// 飞快地连点结果格（`mouseReleased` 先问 `canTakeItemForPickAll`）：不能双击收拢的每一下都再拿一份，能收拢的第二下起什么也不做。
#[test]
fn 连点结果格() {
    with_mods(concat!(module_path!(), "::连点结果格"), &[&testai::MOD], || {
        let hooks = crate::hooks::shared();
        let types = MenuTypes::of(&hooks);
        let block = |name| Menu::Block(AT, types.by_name(name).expect("前提：应有菜单类型"), bench());
        let table = world::blocks::reg().default_of("crafting_table").expect("前提：应有工作台");
        // 菜单，方块，原料，点几下，手上的，剩下的原料；背包里原来有 5 个和结果一样的，都不该动
        let cases = [
            (Menu::Craft(AT), table, st("oak_log", 10), 3, st("oak_planks", 12), st("oak_log", 7)),
            // 用完了接着点：不把背包里的收上来
            (Menu::Craft(AT), table, st("oak_log", 1), 3, st("oak_planks", 4), None),
            (block(BENCH), bench(), st("cobblestone", 10), 3, st("dirt", 3), st("cobblestone", 7)),
            (block(PLAIN_BENCH), bench(), st("cobblestone", 10), 3, st("dirt", 6), st("cobblestone", 7)),
            (block(PAIR_BENCH), bench(), st("cobblestone", 10), 3, st("dirt", 2), st("cobblestone", 9)),
        ];
        for (menu, state, input, clicks, carried, left) in cases {
            let (mut g, mut w) = authority();
            w.0.insert(AT.to_array(), state);
            g.open_menu(menu, state, &mut w);
            let spare = carried.clone().map(|s| Stack { count: 5, ..s });
            (g.inv.craft[0], g.inv.items[9]) = (input.clone(), spare.clone());
            let mut sc = Screen::try_block(menu, state, &g.lv, GUI, &BOOKS).expect("前提：有界面");
            let mut gui = gui();
            sc.update(&gui, &mut Port::new(&mut g, &mut w));
            let at = center(&sc, SlotRef::Result);
            for _ in 0..clicks {
                press(&mut sc, &mut gui, &mut g, &mut w, at);
            }
            assert_eq!((&g.inv.carried, &g.inv.craft[0], &g.inv.items[9]), (&carried, &left, &spare), "{menu:?}，原料 {input:?}");
        }
    });
}

/// 整个菜单都不能双击收拢的（`MerchantMenu`）：飞快地点两下背包里的一叠，拿起来又放回去；能的第二下是收拢，还在手上。
#[test]
fn 连点背包里的一叠() {
    with_mods(concat!(module_path!(), "::连点背包里的一叠"), &[&testai::MOD], || {
        let types = crate::hooks::shared();
        for (name, held, kept) in [(BENCH, None, st("dirt", 5)), (PLAIN_BENCH, st("dirt", 5), None)] {
            let menu = Menu::Block(AT, MenuTypes::of(&types).by_name(name).expect("前提：应有菜单类型"), bench());
            let (mut g, mut w) = authority();
            g.open_menu(menu, bench(), &mut w);
            g.inv.items[9] = st("dirt", 5);
            let mut sc = Screen::try_block(menu, bench(), &g.lv, GUI, &BOOKS).expect("前提：有界面");
            let mut gui = gui();
            let at = center(&sc, SlotRef::Inv(9));
            for _ in 0..2 {
                press(&mut sc, &mut gui, &mut g, &mut w, at);
            }
            assert_eq!((&g.inv.carried, &g.inv.items[9]), (&held, &kept), "{name}");
        }
    });
}

/// 能力 mod-menus / 需求「对着方块的合成菜单」 / 场景「按钮」
#[test]
fn 按钮() {
    solo(concat!(module_path!(), "::按钮"), |mut s| {
        let mut sc = s.open_with_input();
        // 界面画过一次才知道自己在哪
        let mut cv = Canvas::new(1.0, s.gui.atlas.white);
        sc.watch_maps(&s.c.game.inv, &s.c.replica.maps);
        sc.draw(&mut s.gui, &mut cv, &s.c.game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
        // 规则收到过哪些按钮，结果是什么
        let now = |s: &Solo| (String::from_utf8_lossy(&s.c.game.menu.payload).into_owned(), result(&s.c.game));
        assert_eq!(now(&s), (String::new(), st("dirt", 1)), "前提：还没按过");
        s.press(&mut sc, (ORIGIN.0 + 10.0, ORIGIN.1 + 10.0));
        assert_eq!(now(&s), (SWITCH.to_string(), st("gravel", 1)), "按 1 以后结果换成另一样");
        s.press(&mut sc, (ORIGIN.0 + 30.0, ORIGIN.1 + 10.0));
        assert_eq!(now(&s), (format!("{SWITCH},{MISSING}"), st("gravel", 1)), "99 规则收到了，结果没有变");
        assert_eq!(s.c.game.inv.craft[0], st("cobblestone", 5), "按按钮不用掉原料");
    });
}

/// 服务端和客户端开着的菜单：是哪个，每一格里的东西，鼠标上的。
type Shown = (Option<Menu>, Vec<(SlotRef, Slot)>, Slot);

fn shown(g: &Game) -> Shown {
    (g.menu.menu, g.menu.slots.iter().map(|&r| (r, g.menu.get(&g.inv, r))).collect(), g.inv.carried.clone())
}

/// 连着专用服务器的 Alice，前面 2 格、高 1 格处有测试方块，快捷栏第 0 格是 5 个圆石，开着它的菜单。返回方块在哪。
#[track_caller]
fn open_remote(server: &mut DedicatedServer, home: &TempDir, hooks: Arc<Hooks>) -> (Remote, IVec3) {
    let mut r = Remote::enter_with(server, home, Scheme::Quic, hooks);
    let at = r.settle(server).floor().as_ivec3() + IVec3::new(0, 1, 2);
    let out = server.execute_console(&format!("setblock {} {} {} {BENCH}", at.x, at.y, at.z));
    assert_eq!(server.block(at.x, at.y, at.z), Some(bench()), "前提：放上了：{out:?}");
    remote::person(server, |g| {
        g.inv = Default::default();
        g.inv.items[0] = st("cobblestone", 5);
    })
    .expect("Alice 在服务器的世界里");
    r.wait(server, "看得见测试方块，手里拿着圆石", |_, r| r.block(at.to_array()) == Some(bench()) && r.c.game.inv.selected == 0 && bag(&r.c.game) == [st("cobblestone", 5)]);
    assert_eq!(r.c.game.menu.menu, None, "前提：点之前没开着菜单");

    // 准星对准它，按一下使用键
    let p = &mut r.c.game.player;
    (p.y_rot, p.x_rot) = look(p.pos + DVec3::Y * p.eye_height_target() as f64, at.as_dvec3() + 0.5);
    r.alone();
    r.c.act(Act::Use, true);
    r.c.act(Act::Use, false);
    r.wait(server, "客户端开着它登记的菜单", |_, r| r.c.game.menu.menu == Some(Menu::Block(at, key(), bench())));
    (r, at)
}

/// 能力 mod-menus / 需求「对着方块的合成菜单」 / 场景「专用服务器上的玩家」
#[test]
fn 专用服务器上的玩家() {
    with_mods(concat!(module_path!(), "::专用服务器上的玩家"), &[&testai::MOD], || {
        let hooks = crate::hooks::shared();
        let (dir, home) = (TempDir::server("gamemode=survival"), TempDir::new());
        let mut server = dir.start_with(hooks.clone());
        crate::scenario_remote_world::no_spawns(&mut server);
        let (mut r, at) = open_remote(&mut server, &home, hooks);
        let want = Menu::Block(at, key(), bench());

        // 照 App::remote_screen 打开界面，是登记的那个：格子摆在它说的地方
        let mut sc = Screen::try_block(want, r.c.game.menu.state, &r.c.game.lv, GUI, &BOOKS).expect("bench 登记了界面，应打开");
        sc.c.clone_from(&r.c.game.menu);
        let slot = |x: f32, y: f32| (ORIGIN.0 + x + 8.0, ORIGIN.1 + y + 8.0);
        assert_eq!((center(&sc, INPUT), center(&sc, SlotRef::Result)), (slot(36.0, 37.0), slot(120.0, 37.0)), "原料格和结果格的位置");

        let mut gui = gui();
        let same = |server: &mut DedicatedServer, r: &Remote, when: &str| {
            let there = remote::person(server, |g| shown(g)).expect("Alice 在服务器的世界里");
            assert_eq!(there.1.len(), 38, "前提：服务端的菜单有 38 格");
            assert_eq!(shown(&r.c.game), there, "{when}：客户端看到的和服务端一样");
            there
        };
        same(&mut server, &r, "刚打开");
        // 每点一下，等客户端看到结果：点哪一格，之后（鼠标上, 原料格, 结果格）
        let steps = [
            (SlotRef::Inv(0), (st("cobblestone", 5), None, None)),
            (INPUT, (None, st("cobblestone", 5), st("dirt", 1))),
            (SlotRef::Result, (st("dirt", 1), st("cobblestone", 4), st("dirt", 1))),
        ];
        for (at, after) in steps {
            let xy = center(&sc, at);
            press(&mut sc, &mut gui, &mut r.c.game, &mut Flat::default(), xy);
            r.wait(&mut server, &format!("点了 {at:?} 以后客户端看到 {after:?}"), |_, r| {
                let g = &r.c.game;
                (g.inv.carried.clone(), g.menu.get(&g.inv, INPUT), result(g)) == after
            });
            let there = same(&mut server, &r, &format!("点了 {at:?} 以后"));
            assert_eq!(there.2, after.0, "服务端鼠标上的");
        }
        assert_eq!(r.c.game.menu.menu, Some(want), "菜单应还开着");
    });
}

// ---------------------------------------------------------------- 对着方块的合成菜单什么时候关

/// 能力 mod-menus / 需求「对着方块的合成菜单什么时候关」 / 场景「方块被挖了」
#[test]
fn 方块被挖了() {
    solo(concat!(module_path!(), "::方块被挖了"), |mut s| {
        s.open_with_input();
        s.dig();
        s.assert_closed_with_items_back();
    });
}

/// 能力 mod-menus / 需求「对着方块的合成菜单什么时候关」（需求里写着"不再是打开时的那种方块"：还是同一种、换了状态的不关）
#[test]
fn 换了状态还开着() {
    solo(concat!(module_path!(), "::换了状态还开着"), |mut s| {
        s.open_with_input();
        s.w.0.insert(AT.to_array(), other_state());
        s.tick();
        assert_eq!(s.c.game.menu.menu, Some(Menu::Block(AT, key(), bench())), "应还开着，记的还是右键那一下的状态");
        assert!(!s.c.close, "不应叫界面关掉");
        assert_eq!(s.c.game.inv.craft[0], st("cobblestone", 5), "原料还在");
        // 对照：同样的做法，换成另一种方块就关
        s.w.0.insert(AT.to_array(), world::STONE);
        s.tick();
        s.assert_closed_with_items_back();
    });
}

/// 能力 mod-menus / 需求「对着方块的合成菜单什么时候关」：右键的那一刻里、界面打开之前方块就没了
///
/// 界面到这一刻走完才由 `server::action::opened` 打开，它看到的已经是换过的方块。
#[test]
fn 打开之前方块就没了() {
    with_mods(concat!(module_path!(), "::打开之前方块就没了"), &[&testai::MOD], || {
        // 换成什么，之后是不是还开着；头两个是对照：没换、换了状态的开得住，也点得动
        for (now, stays) in [(bench(), true), (other_state(), true), (world::AIR, false), (world::STONE, false)] {
            let what = world::name_of(now);
            let (mut g, mut w) = authority();
            use_bench(&mut g, &mut w);
            let round = g.tick_all(&mut w, &mut [] as &mut [(u32, NoHost)]);
            w.0.insert(AT.to_array(), now);
            let want = Menu::Block(AT, key(), bench());
            assert_eq!(server::action::opened(&mut g, &mut w, &round), [(g.id, want)], "{what}：前提：右键点开了，记的是点到的方块");
            let id = g.menu.id;

            // 打开以后马上点、走一刻再点
            let cobble = st("cobblestone", 5);
            for when in ["马上点", "走一刻再点"] {
                g.inv.carried = cobble.clone();
                click_input(&mut g, &mut w, id);
                let after = if stays { (cobble.clone(), None) } else { (None, cobble.clone()) };
                assert_eq!((&g.inv.craft[0], &g.inv.carried), (&after.0, &after.1), "{what}，{when}：（原料格, 鼠标上）");
                (g.inv.craft[0], g.inv.carried) = (None, None);
                g.tick_all(&mut w, &mut [] as &mut [(u32, NoHost)]);
                assert_eq!(g.menu.menu, stays.then_some(want), "{what}，{when}以后又过了一刻");
            }
        }
    });
}

/// 能力 mod-menus / 需求「对着方块的合成菜单什么时候关」（没有单独的场景，需求里写着"放不下的掉在玩家那里"）
#[test]
fn 放不下的掉在玩家那里() {
    solo(concat!(module_path!(), "::放不下的掉在玩家那里"), |mut s| {
        s.open_with_input();
        s.c.game.inv.items = std::array::from_fn::<_, 36, _>(|_| st("stone", 64));
        s.dig();
        assert_eq!(s.c.game.menu.menu, None, "菜单应关了");
        let g = &s.c.game;
        assert_eq!(bag(g), std::array::from_fn::<_, 36, _>(|_| st("stone", 64)), "物品栏满着，应没有变");
        assert_eq!(g.inv.craft[0], None, "原料格里不应还有一份");
        let fell: Vec<_> = g.drops.list.iter().filter(|d| d.stack.name() == "cobblestone").collect();
        assert_eq!(fell.iter().map(|d| Some(d.stack.clone())).collect::<Vec<_>>(), [st("cobblestone", 5)], "应掉出 5 个圆石");
        // 方块在 2 格外
        let off = (fell[0].pos - g.player.pos).with_y(0.0).length();
        assert!(off < 1.0, "应掉在玩家那里，离玩家 {off} 格");
    });
}

/// 能力 mod-menus / 需求「对着方块的合成菜单什么时候关」 / 场景「走远了」
#[test]
fn 走远了() {
    solo(concat!(module_path!(), "::走远了"), |mut s| {
        s.open_with_input();
        s.teleport_off(20.0);
        s.assert_closed_with_items_back();
    });
}

/// 能力 mod-menus / 需求「对着方块的合成菜单什么时候关」（没有单独的场景，需求里写着"超过方块交互距离加 4 格"）
#[test]
fn 走远的界线() {
    solo(concat!(module_path!(), "::走远的界线"), |mut s| {
        s.open_with_input();
        assert_eq!(s.c.game.player.block_range(), 4.5, "前提：生存玩家的方块交互距离是 4.5，界线是 8.5 格");
        s.teleport_off(8.4);
        assert_eq!(s.c.game.menu.menu, Some(Menu::Block(AT, key(), bench())), "8.4 格应还开着");
        s.teleport_off(8.6);
        s.assert_closed_with_items_back();
    });
}

/// 能力 mod-menus / 需求「对着方块的合成菜单什么时候关」（没有单独的场景，需求里写着"或者换成别的界面时"）
#[test]
fn 换成别的界面() {
    use sim::hooks::{Cmd, server::VanillaMenu};
    solo(concat!(module_path!(), "::换成别的界面"), |mut s| {
        s.open_with_input();
        s.c.game.lv.asks.push(Cmd::OpenMenu { menu: VanillaMenu::Crafting, title: None });
        s.tick();
        assert!(matches!(s.c.game.menu.menu, Some(Menu::Craft(_))), "前提：应换成了工作台的界面，现在是 {:?}", s.c.game.menu.menu);
        assert_eq!(s.c.game.inv.craft[0], None, "原来的原料不应跑进工作台的格子");
        assert_eq!(bag(&s.c.game), [st("cobblestone", 5)], "5 个圆石应回到玩家的物品栏");
    });
}

/// 能力 mod-menus / 需求「对着方块的合成菜单什么时候关」 / 场景「退出时」
#[test]
fn 退出时() {
    with_mods(concat!(module_path!(), "::退出时"), &[&testai::MOD], || {
        let hooks = crate::hooks::shared();
        let (dir, home) = (TempDir::server("gamemode=survival"), TempDir::new());
        let mut server = dir.start_with(hooks.clone());
        crate::scenario_remote_world::no_spawns(&mut server);
        let (mut r, at) = open_remote(&mut server, &home, hooks.clone());
        // 快捷栏第 0 格是菜单里第 29 格：Shift 点进原料格
        let click = Action::ContainerClick { container_id: r.c.game.menu.id, slot_num: 29, button_num: 0, input: ::game::menu::ContainerInput::QuickMove };
        r.act(click);
        let input = |g: &Game| (g.menu.menu, g.menu.get(&g.inv, INPUT), bag(g));
        let full = (Some(Menu::Block(at, key(), bench())), st("cobblestone", 5), Vec::new());
        r.wait(&mut server, "5 个圆石都在原料格里", |s, _| remote::person(s, |g| input(g)).as_ref() == Some(&full));

        r.c.leave_server();
        let end = Instant::now() + LONG;
        while !server.online().is_empty() {
            assert!(Instant::now() < end, "离开以后服务器的在线名单里还有 {} 个人", server.online().len());
            server.tick();
            nap();
        }
        drop(r);

        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, hooks);
        let there = remote::person(&mut server, |g| (g.menu.menu, g.inv.craft[0].clone(), bag(g))).expect("Alice 又进来了");
        assert_eq!(there, (None, None, vec![st("cobblestone", 5)]), "5 个圆石应在他的物品栏里，只有一份");
        r.wait(&mut server, "客户端也看到 5 个圆石", |_, r| bag(&r.c.game) == [st("cobblestone", 5)]);
    });
}
