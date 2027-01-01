//! 场景测试：对着生物的菜单（openspec 变更 vanilla-extra-villagers，`specs/mod-menus/spec.md`，10 个场景）。
//!
//! 约定：
//! - 测试本体用 `testkit::with_mods` 在子进程里跑，只装 `rmc_test_ai`；生物是它的 `trader`（`modtest::testtrader`）：
//!   原料格 1 个圆石换 1 个泥土，多发的数据是 `number` 的十进制写法，收到的按钮记在 `buttons` 里；
//! - 单人的（[`Solo`]）用真的 `Controller`，按使用键点准星指着的生物；要打开什么从 `Controller::open` 取，照 `App::open_block`
//!   打开；点格子走 `Screen::mouse_down`、`mouse_up`；
//! - 专用服务器是同一个线程里真的服务器，只用回环地址。看格子的用 [`Remote`]，照 `App::remote_screen` 开界面；
//!   数收到几条消息的、两个人的用 [`Guest`]：只有连接和副本，`rmc:menu_extra` 每来一条记一条；
//! - 原料格是 `SlotRef::Craft(0)`，结果格是 `SlotRef::Result`；期望值一律来自规格。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ::game::Game;
use ::game::menu::{Port, SlotRef};
use glam::DVec3;
use modtest::testai;
use modtest::testtrader::{BUTTON, TRADE, TRADER, TraderData};
use net::{MemoryPins, Net, NetConfig, Scheme, ServerAuth};
use protocol::game::inventory::{ClientboundAdvancedOpenScreen, ServerboundContainerButtonClick, ServerboundContainerClose};
use protocol::game::player::{ServerboundInteract, ServerboundSetCarriedItem};
use protocol::game::types::InteractionHand;
use protocol::{ClientOptions, Component, PacketFlow, PacketType, PayloadContext, Protocols, Received};
use server::DedicatedServer;
use server::payloads::{Down, client_registry};
use server::sync::entity::{Class, wire};
use server::sync::inventory::write_menu;
use sim::item::{Slot, Stack};
use sim::menu::{MenuKey, MenuTypes};
use sim::mob::{Kind, Mob};
use sim::player::GameMode;
use sim::text::Text;
use sim::uses::Menu;

use crate::camera::Controller;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::Screen;
use crate::interact::Sight;
use crate::multiplayer::connect::{Connector, Progress, RemoteSession};
use crate::options::Act;
use crate::replica::deliver;
use crate::scenario_remote_world::{self as remote, LONG, Remote, TempDir, nap};
use crate::testkit::{Flat, with_mods};

// ---------------------------------------------------------------- 辅助

const GUI: (f32, f32) = (427.0, 240.0);
const BOOKS: [[bool; 2]; 4] = [[false; 2]; 4];
/// 176×166 的界面在 427×240 里居中，左上角在这里。
const ORIGIN: (f32, f32) = (125.0, 37.0);
const INPUT: SlotRef = SlotRef::Craft(0);

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

fn kind() -> Kind {
    Kind::named(TRADER).unwrap_or_else(|| panic!("前提：应有生物 {TRADER}"))
}

fn trade() -> MenuKey {
    MenuTypes::of(&crate::hooks::shared()).by_name(TRADE).unwrap_or_else(|| panic!("前提：应有菜单类型 {TRADE}"))
}

fn data(m: &Mob) -> &TraderData {
    m.data().expect("前提：trader 有自己的字段")
}

/// 物品栏 36 格里有东西的。
fn bag(g: &Game) -> Vec<Slot> {
    g.inv.items.iter().filter(|s| s.is_some()).cloned().collect()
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

// ---------------------------------------------------------------- 单人

/// 一局单人：生存玩家站在 (0.5, 64, 0.5) 朝 +Z，物品栏空着，正前方 2 格是 `mob`，右边远一点还有一只一样的 `other`。
struct Solo {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
    gui: Gui,
    mob: u32,
    other: u32,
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
        let other = c.game.mobs.spawn(kind(), DVec3::new(-4.5, 64.0, 2.5), false, false);
        let mob = c.game.mobs.spawn(kind(), DVec3::new(0.5, 64.0, 2.5), false, false);
        let fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        let mut s = Self { c, w: Flat::default(), fx, gui: gui(), mob, other };
        for _ in 0..3 {
            s.tick();
        }
        assert!(s.mob().alive(), "前提：测试生物活着");
        s
    }

    /// 走一刻。
    fn tick(&mut self) {
        let n = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, n + 1, "前提：一次正好走一刻");
    }

    fn mob(&self) -> &Mob {
        self.c.game.mobs.get(self.mob).expect("前提：测试生物在")
    }

    /// 准星对准 `mob` 的身体中间，按一下使用键，走一刻。返回要打开的菜单。
    fn right_click(&mut self) -> Option<Menu> {
        let to = self.mob().pos + DVec3::Y * (self.mob().height() / 2.0);
        let p = &mut self.c.game.player;
        let d = to - (p.pos + DVec3::Y * p.eye_height_target() as f64);
        (p.y_rot, p.x_rot) = ((-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.x.hypot(d.z)).to_degrees() as f32);
        assert!(self.c.act(Act::Use, true), "前提：使用键归 Controller 管");
        self.tick();
        self.c.act(Act::Use, false);
        self.c.open.take()
    }

    /// 右键 `mob`，照 `App::open_block` 打开它的界面，走一刻还开着。
    fn open(&mut self) -> Screen {
        assert_eq!(self.c.game.menu.menu, None, "前提：点之前没开着别的菜单");
        let want = Menu::Entity(self.mob, trade());
        assert_eq!(self.right_click(), Some(want), "右键测试生物应打开它登记的菜单，对着它");
        let sc = Screen::try_block(want, world::AIR, &self.c.game.lv, GUI, &BOOKS).expect("trade 登记了界面，应打开");
        self.c.game.open_menu(want, world::AIR, &mut self.w);
        self.tick();
        assert_eq!(self.c.game.menu.menu, Some(want), "走过一刻应还开着这种菜单，对着这只生物");
        assert!(!self.c.close, "不应叫界面关掉");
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

    /// 打死 `mob`，走一刻。
    fn kill(&mut self) {
        let i = self.c.game.mobs.find(self.mob).expect("前提：测试生物在");
        assert!(self.c.game.mobs.hurt(&Sight(&self.w), i, 100.0, 0, None, 0.0), "前提：打中了");
        assert!(!self.mob().alive(), "前提：测试生物死了");
        self.tick();
    }

    /// 传送到离 `mob` 的身体正好 `gap` 格的地方（往 −Z），走一刻。
    fn teleport_off(&mut self, gap: f64) {
        let z = self.mob().bbox().min.z - gap;
        self.c.game.teleport(0.5, Some(64.0), z);
        self.tick();
        let at = self.c.game.player.pos;
        assert!((at - DVec3::new(0.5, 64.0, z)).length() < 0.01, "前提：传送到了，在 {at}");
        assert!(self.mob().alive(), "前提：测试生物还活着");
    }

    /// 权威一侧关掉了，也叫界面关掉。
    #[track_caller]
    fn assert_closed(&self) {
        assert_eq!(self.c.game.menu.menu, None, "菜单应关了");
        assert!(self.c.close, "应叫界面关掉");
    }
}

fn solo(test: &str, body: impl FnOnce(Solo)) {
    with_mods(test, &[&testai::MOD], || body(Solo::new()));
}

// ---------------------------------------------------------------- 对着生物的菜单

/// 能力 mod-menus / 需求「对着生物的菜单」 / 场景「右键打开」
#[test]
fn 右键打开() {
    solo(concat!(module_path!(), "::右键打开"), |mut s| {
        assert!(s.c.game.mobs.get(s.other).is_some_and(|m| m.alive()) && s.other != s.mob, "前提：旁边还有一只一样的，对着哪只分得清");
        // open 里断言开着的是这种菜单，对着的是点的这只
        s.open();
    });
}

/// 能力 mod-menus / 需求「对着生物的菜单」 / 场景「放原料出结果」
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

/// 服务端和客户端开着的菜单：是哪个，每一格里的东西，鼠标上的。
type Shown = (Option<Menu>, Vec<(SlotRef, Slot)>, Slot);

fn shown(g: &Game) -> Shown {
    (g.menu.menu, g.menu.slots.iter().map(|&r| (r, g.menu.get(&g.inv, r))).collect(), g.inv.carried.clone())
}

/// 能力 mod-menus / 需求「对着生物的菜单」 / 场景「专用服务器上的玩家」
#[test]
fn 专用服务器上的玩家() {
    with_mods(concat!(module_path!(), "::专用服务器上的玩家"), &[&testai::MOD], || {
        let hooks = crate::hooks::shared();
        let (dir, home) = (TempDir::server("gamemode=survival"), TempDir::new());
        let mut server = dir.start_with(hooks.clone());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, hooks);
        let at = r.settle(&mut server);
        let id = remote::person(&mut server, |g| {
            g.inv = Default::default();
            g.inv.items[0] = st("cobblestone", 5);
            g.mobs.spawn(kind(), at + DVec3::Z * 2.0, false, false)
        })
        .expect("Alice 在服务器的世界里");
        r.wait(&mut server, "看得见测试生物，手里拿着圆石", |s, r| {
            let landed = s.game_mut().mobs.get(id).is_some_and(|m| m.on_ground);
            landed && r.c.replica.entities.mobs().iter().any(|m| m.id == id) && r.c.game.inv.selected == 0 && r.c.game.inv.items[0] == st("cobblestone", 5)
        });
        assert_eq!(r.c.game.menu.menu, None, "前提：点之前没开着菜单");

        // 准星对准它，按一下使用键
        let m = server.game_mut().mobs.get(id).expect("前提：测试生物在");
        let to = m.pos + DVec3::Y * (m.height() / 2.0);
        let p = &mut r.c.game.player;
        let d = to - (p.pos + DVec3::Y * p.eye_height_target() as f64);
        (p.y_rot, p.x_rot) = ((-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.x.hypot(d.z)).to_degrees() as f32);
        r.alone();
        r.c.act(Act::Use, true);
        r.c.act(Act::Use, false);
        let want = Menu::Entity(id, trade());
        r.wait(&mut server, "客户端开着它登记的菜单", |_, r| r.c.game.menu.menu == Some(want));

        // 照 App::remote_screen 打开界面，是登记的那个：格子摆在它说的地方
        let mut sc = Screen::try_block(want, r.c.game.menu.state, &r.c.game.lv, GUI, &BOOKS).expect("trade 登记了界面，应打开");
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
                (g.inv.carried.clone(), g.menu.get(&g.inv, INPUT), g.menu.get(&g.inv, SlotRef::Result)) == after
            });
            let there = same(&mut server, &r, &format!("点了 {at:?} 以后"));
            assert_eq!(there.2, after.0, "服务端鼠标上的");
        }
        assert_eq!(r.c.game.menu.menu, Some(want), "菜单应还开着");
    });
}

// ---------------------------------------------------------------- 对着生物的菜单什么时候关

/// 能力 mod-menus / 需求「对着生物的菜单什么时候关」 / 场景「生物死了」
#[test]
fn 生物死了() {
    solo(concat!(module_path!(), "::生物死了"), |mut s| {
        s.open_with_input();
        s.kill();
        s.assert_closed();
        assert_eq!(bag(&s.c.game), [st("cobblestone", 5)], "5 个圆石应回到玩家的物品栏");
        assert_eq!(s.c.game.inv.craft[0], None, "原料格里不应还有一份");
    });
}

/// 能力 mod-menus / 需求「对着生物的菜单什么时候关」（没有单独的场景，需求里写着"物品栏放不下的掉在玩家那里"）
#[test]
fn 放不下的掉在玩家那里() {
    solo(concat!(module_path!(), "::放不下的掉在玩家那里"), |mut s| {
        s.open_with_input();
        s.c.game.inv.items = std::array::from_fn::<_, 36, _>(|_| st("stone", 64));
        s.kill();
        s.assert_closed();
        let g = &s.c.game;
        assert_eq!(bag(g), std::array::from_fn::<_, 36, _>(|_| st("stone", 64)), "物品栏满着，应没有变");
        assert_eq!(g.inv.craft[0], None, "原料格里不应还有一份");
        let fell: Vec<_> = g.drops.list.iter().filter(|d| d.stack.name() == "cobblestone").collect();
        assert_eq!(fell.iter().map(|d| Some(d.stack.clone())).collect::<Vec<_>>(), [st("cobblestone", 5)], "应掉出 5 个圆石");
        // 生物在 2 格外
        let off = (fell[0].pos - g.player.pos).with_y(0.0).length();
        assert!(off < 1.0, "应掉在玩家那里，离玩家 {off} 格");
    });
}

/// 能力 mod-menus / 需求「对着生物的菜单什么时候关」 / 场景「换成别的界面」
#[test]
fn 换成别的界面() {
    use sim::hooks::{Cmd, server::VanillaMenu};
    solo(concat!(module_path!(), "::换成别的界面"), |mut s| {
        s.open_with_input();
        let shut = |s: &Solo| data(s.mob()).closed;
        let before = shut(&s);
        s.c.game.lv.asks.push(Cmd::OpenMenu { menu: VanillaMenu::Crafting, title: None });
        s.tick();
        assert!(matches!(s.c.game.menu.menu, Some(Menu::Craft(_))), "前提：应换成了工作台的界面，现在是 {:?}", s.c.game.menu.menu);
        assert_eq!(shut(&s), before + 1, "菜单的规则应知道关掉了一次");
        assert_eq!(s.c.game.inv.craft[0], None, "原来的原料不应跑进工作台的格子");
        assert_eq!(bag(&s.c.game), [st("cobblestone", 5)], "5 个圆石应回到玩家的物品栏");
    });
}

/// 能力 mod-menus / 需求「对着生物的菜单什么时候关」 / 场景「走远了」
#[test]
fn 走远了() {
    solo(concat!(module_path!(), "::走远了"), |mut s| {
        s.open();
        s.teleport_off(20.0);
        s.assert_closed();
    });
}

/// 能力 mod-menus / 需求「对着生物的菜单什么时候关」（没有单独的场景，需求里写着"超过实体交互距离加 4 格"）
#[test]
fn 走远的界线() {
    solo(concat!(module_path!(), "::走远的界线"), |mut s| {
        s.open();
        assert_eq!(s.c.game.player.entity_range(), 3.0, "前提：生存玩家的实体交互距离是 3，界线是 7 格");
        s.teleport_off(6.5);
        assert_eq!(s.c.game.menu.menu, Some(Menu::Entity(s.mob, trade())), "6.5 格应还开着");
        s.teleport_off(7.5);
        s.assert_closed();
    });
}

// ---------------------------------------------------------------- 菜单多发的数据和按钮

/// 一个客户端：连接和副本，没有世界。`got` 是收到的每一条 `rmc:menu_extra`（哪个容器，内容），照先后。
struct Guest {
    s: Box<RemoteSession>,
    name: &'static str,
    got: Arc<Mutex<Vec<(i32, String)>>>,
    /// 网络线程在它手里，要比连接后丢。
    _net: Net,
}

impl Guest {
    /// 连进去，站到 `at`，手里有了那里的区块。
    fn enter(server: &mut DedicatedServer, name: &'static str, at: DVec3) -> Guest {
        let got: Arc<Mutex<Vec<(i32, String)>>> = Arc::default();
        let kept = got.clone();
        // 先记下来，再照平常写进副本
        let down = move |d: Down, ctx: &mut PayloadContext| {
            if let Down::MenuExtra(id, data) = &d {
                kept.lock().unwrap().push((*id, String::from_utf8_lossy(data).into_owned()));
            }
            crate::replica::down(d, ctx);
        };
        let registry = client_registry(&crate::hooks::shared(), down).unwrap_or_else(|e| panic!("消息登记不上：{e}"));
        let protocols = Protocols::game(registry).unwrap_or_else(|e| panic!("协议建不起来：{e}"));
        let net = Net::new(NetConfig::default()).unwrap_or_else(|e| panic!("网络起不来：{e}"));
        let mut options = ClientOptions::new(name);
        options.information.view_distance = 4;
        options.timeouts.read = Duration::from_secs(600);
        let address = format!("quic://{}", server.quic_addr().expect("没有听 QUIC"));
        let auth = ServerAuth::Pinned(Arc::new(MemoryPins::default()));
        let mut connector = Connector::start(&net, auth, &address, protocols, options).unwrap_or_else(|e| panic!("{name} 连不上：{e:?}"));
        let end = Instant::now() + LONG;
        let s = loop {
            server.tick();
            match connector.poll() {
                Progress::Joined(s) => break s,
                Progress::Failed(f) => panic!("{name} 进不去：{f:?}"),
                Progress::Going(_) => {}
            }
            assert!(Instant::now() < end, "{name} 一直进不去：{:#?}", server.log_lines());
            nap();
        };
        let mut g = Guest { s, name, got, _net: net };
        g.wait(server, "进了服务器的世界", |s, _| s.online().iter().any(|p| p.name == name));
        person(server, name, |g| g.teleport(at.x, Some(at.y), at.z));
        let column = ((at.x.floor() as i32) >> 4, (at.z.floor() as i32) >> 4);
        g.wait(server, "收到脚下的区块", |_, g| g.s.replica.chunk.columns().any(|c| c == column));
        assert!(person(server, name, |g| g.player.pos).distance(at) < 0.5, "前提：{name} 站在 {at}");
        g
    }

    /// 服务器走，自己收，直到 `done`。
    #[track_caller]
    fn wait(&mut self, server: &mut DedicatedServer, what: &str, mut done: impl FnMut(&mut DedicatedServer, &Guest) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            server.tick();
            deliver(&mut self.s.connection, &mut self.s.replica);
            assert_eq!(self.s.replica.lost, None, "{} 断开了", self.name);
            if done(server, self) {
                return;
            }
            assert!(Instant::now() < end, "{} 等不到：{what}\n{:#?}", self.name, server.log_lines());
            nap();
        }
    }

    fn got(&self) -> Vec<(i32, String)> {
        self.got.lock().unwrap().clone()
    }

    /// 右键这只生物，等服务端给他开着它的菜单。返回容器编号。
    #[track_caller]
    fn open(&mut self, server: &mut DedicatedServer, mob: u32) -> i32 {
        let name = self.name;
        assert_eq!(person(server, name, |g| g.menu.menu), None, "前提：{name} 点之前没开着菜单");
        let sent = self.s.connection.send(ServerboundInteract { entity_id: wire(Class::Mob, mob), hand: InteractionHand::MainHand, location: [0.0; 3], using_secondary_action: false });
        sent.unwrap_or_else(|e| panic!("{name} 的包发不出去：{e:?}"));
        let want = Some(Menu::Entity(mob, trade()));
        self.wait(server, "开着测试生物的菜单", |s, _| person(s, name, |g| g.menu.menu) == want);
        person(server, name, |g| g.menu.id)
    }

    fn button(&self, container_id: i32, button_id: i32) {
        let sent = self.s.connection.send(ServerboundContainerButtonClick { container_id, button_id });
        sent.unwrap_or_else(|e| panic!("{} 的包发不出去：{e:?}", self.name));
    }

    /// 等到之前发的都办过了：换一次快捷栏，服务端办到了，前面的就一定也办过了。
    #[track_caller]
    fn fence(&mut self, server: &mut DedicatedServer) {
        let name = self.name;
        let slot = if person(server, name, |g| g.inv.selected) == 8 { 7 } else { 8 };
        self.s.connection.send(ServerboundSetCarriedItem { slot: slot as i16 }).unwrap_or_else(|e| panic!("{name} 的包发不出去：{e:?}"));
        self.wait(server, "换快捷栏办到了", |s, _| person(s, name, |g| g.inv.selected) == slot);
    }
}

/// 服务器那边的这个人。
#[track_caller]
fn person<R>(server: &mut DedicatedServer, name: &str, f: impl FnOnce(&mut Game) -> R) -> R {
    let g = server.game_mut();
    let id = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == name) == Some(true)).unwrap_or_else(|| panic!("{name} 不在"));
    g.as_player(id, f).expect("在")
}

/// 服务器上这只生物的字段。
fn fields(server: &mut DedicatedServer, mob: u32) -> &mut TraderData {
    server.game_mut().mobs.get_mut(mob).and_then(|m| m.data_mut()).expect("前提：测试生物在，有自己的字段")
}

const ALICE: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 不在 Alice 和生物之间，也够得着生物。
const BOB: DVec3 = DVec3::new(-2.0, 64.0, 0.5);
/// 生物站的地方。
const SPOT: DVec3 = DVec3::new(0.5, 64.0, 2.5);

/// 能力 mod-menus / 需求「菜单多发的数据和按钮」 / 场景「数据变了」
#[test]
fn 数据变了() {
    with_mods(concat!(module_path!(), "::数据变了"), &[&testai::MOD], || {
        let dir = TempDir::thick("");
        let mut server = dir.start_with(crate::hooks::shared());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut alice = Guest::enter(&mut server, "Alice", ALICE);
        let mob = server.game_mut().mobs.spawn(kind(), SPOT, false, false);
        fields(&mut server, mob).number = 1;
        assert!(alice.got().is_empty(), "前提：没开着菜单时什么也没收到");

        let id = alice.open(&mut server, mob);
        alice.wait(&mut server, "收到头一份数据", |_, g| !g.got().is_empty());
        assert_eq!(alice.got(), [(id, "1".to_owned())], "打开时的数据");
        fields(&mut server, mob).number = 2;
        alice.wait(&mut server, "收到变了的数据", |_, g| g.got().len() > 1);

        // 再过 20 刻不变
        let from = server.game_mut().ticks;
        alice.wait(&mut server, "过 20 刻", |s, _| s.game_mut().ticks >= from + 20);
        // 路上的也收完：之后才变的一格物品到了，前面发的就都到了
        person(&mut server, "Alice", |g| g.inv.items[35] = st("dirt", 7));
        alice.wait(&mut server, "收到后变的那一格", |_, g| g.s.replica.inventory.inv.items[35] == st("dirt", 7));
        assert_eq!(person(&mut server, "Alice", |g| g.menu.id), id, "前提：菜单一直开着");
        assert_eq!(alice.got(), [(id, "1".to_owned()), (id, "2".to_owned())], "应先后收到 1 和 2，各一次");
        assert_eq!(alice.s.replica.inventory.menu.payload, b"2", "界面读的那份是最新的");
    });
}

/// 能力 mod-menus / 需求「菜单多发的数据和按钮」 / 场景「数据比界面先到」
///
/// 两种消息走不同的通道，真的连接上谁先到碰运气，所以直接按次序交给副本。
#[test]
fn 数据比界面先到() {
    const OPEN: PacketType = PacketType { flow: PacketFlow::Clientbound, id: "minecraft:open_screen" };
    with_mods(concat!(module_path!(), "::数据比界面先到"), &[&testai::MOD], || {
        let mut items = crate::replica::inventory::Items::default();
        let mut stacks = Default::default();
        let mut open = |items: &mut crate::replica::inventory::Items, container_id| {
            let data = write_menu(&Menu::Entity(7, trade()), world::AIR, &[INPUT, SlotRef::Result]).expect("前提：这种菜单写得出来");
            let p = ClientboundAdvancedOpenScreen { container_id, title: Component::literal(""), data: data.into() };
            assert!(items.packet(&Received { packet_type: OPEN, packet: Arc::new(p) }, &mut stacks), "前提：背包这一类认得这个包");
            assert_eq!(items.menu.id, container_id, "前提：界面开着");
        };
        items.menu_extra(1, b"1".to_vec());
        open(&mut items, 1);
        assert_eq!(items.menu.payload, b"1", "先到的数据应在界面打开时就有");

        // 换开 2 号，1 号晚到的不能盖掉 2 号的
        open(&mut items, 2);
        assert_eq!(items.menu.payload, b"", "留着的只给 1 号");
        open(&mut items, 1);
        assert_eq!(items.menu.payload, b"", "用过就没了，编号再轮到时不应还有");
        open(&mut items, 2);
        items.menu_extra(2, b"2".to_vec());
        items.menu_extra(1, b"3".to_vec());
        assert_eq!(items.menu.payload, b"2", "别的容器的数据应不动开着的");
        open(&mut items, 3);
        assert_eq!(items.menu.payload, b"", "1 号的数据应不给 3 号");
    });
}

/// 能力 mod-menus / 需求「对着生物的菜单」 / 场景「菜单的标题」
#[test]
fn 菜单的标题() {
    with_mods(concat!(module_path!(), "::菜单的标题"), &[&testai::MOD], || {
        let dir = TempDir::thick("");
        let mut server = dir.start_with(crate::hooks::shared());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut alice = Guest::enter(&mut server, "Alice", ALICE);
        let mob = server.game_mut().mobs.spawn(kind(), SPOT, false, false);
        let gui = gui();
        let key = "container.rmc_test_ai.trade";
        let cases = [(Some(Text::literal("老王")), "老王".to_owned()), (Some(Text::translatable("container.crafting", &[])), gui.tr("container.crafting").to_owned()), (None, gui.tr(key).to_owned())];
        for (title, want) in cases {
            fields(&mut server, mob).title = title.clone();
            let id = alice.open(&mut server, mob);
            alice.wait(&mut server, "客户端开着它的菜单", |_, g| g.s.replica.inventory.menu.id == id);
            // 照 App::remote_screen 打开界面
            let menu = alice.s.replica.inventory.menu.clone();
            let lv = &server.game_mut().lv;
            let mut sc = Screen::try_block(Menu::Entity(mob, trade()), menu.state, lv, GUI, &BOOKS).expect("trade 登记了界面，应打开");
            sc.c.clone_from(&menu);
            assert_eq!(sc.mod_menu_title(&gui), want, "规则给的标题是 {title:?}");
            alice.s.connection.send(ServerboundContainerClose { container_id: id }).unwrap_or_else(|e| panic!("包发不出去：{e:?}"));
            alice.fence(&mut server);
        }
    });
}

/// 能力 mod-menus / 需求「菜单多发的数据和按钮」 / 场景「没开着就按」
#[test]
fn 没开着就按() {
    with_mods(concat!(module_path!(), "::没开着就按"), &[&testai::MOD], || {
        let dir = TempDir::thick("");
        let mut server = dir.start_with(crate::hooks::shared());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut alice = Guest::enter(&mut server, "Alice", ALICE);
        let mut bob = Guest::enter(&mut server, "Bob", BOB);
        let mob = server.game_mut().mobs.spawn(kind(), SPOT, false, false);
        // 别人开着，Bob 没开着：报自己的编号、别人开着的那个编号
        let id = alice.open(&mut server, mob);
        assert_eq!(person(&mut server, "Bob", |g| g.menu.menu), None, "前提：Bob 没开着菜单");
        assert_ne!(id, 0, "前提：开着的菜单的编号不是自己物品栏的 0");
        for n in [0, id] {
            bob.button(n, BUTTON);
        }
        bob.fence(&mut server);
        assert_eq!(fields(&mut server, mob).buttons, [0; 0], "没开着菜单的人按的，规则不应收到");

        // 对照：开着的人按同一个编号，规则收到
        alice.button(id, BUTTON);
        alice.fence(&mut server);
        assert_eq!(fields(&mut server, mob).buttons, [3], "对照：开着的人按的应收到");

        // 关掉以后再按，也是没开着
        alice.s.connection.send(ServerboundContainerClose { container_id: id }).unwrap_or_else(|e| panic!("包发不出去：{e:?}"));
        alice.button(id, BUTTON);
        alice.fence(&mut server);
        assert_eq!(person(&mut server, "Alice", |g| g.menu.menu), None, "前提：Alice 关掉了");
        assert_eq!(fields(&mut server, mob).buttons, [3], "关掉以后按的不应收到");
    });
}

/// 能力 mod-menus / 需求「菜单多发的数据和按钮」（没有单独的场景，需求里写着"界面 SHALL 能发一个按钮编号给菜单规则"）
#[test]
fn 界面上的按钮() {
    solo(concat!(module_path!(), "::界面上的按钮"), |mut s| {
        let mut sc = s.open();
        // 界面画过一次才知道自己在哪
        let mut cv = Canvas::new(1.0, s.gui.atlas.white);
        sc.draw(&mut s.gui, &mut cv, &s.c.game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
        // 按钮是界面里 (4, 4) 到 (20, 20)
        s.press(&mut sc, (ORIGIN.0 + 30.0, ORIGIN.1 + 10.0));
        assert_eq!(data(s.mob()).buttons, [0; 0], "点在按钮外面，规则不应收到");
        s.press(&mut sc, (ORIGIN.0 + 10.0, ORIGIN.1 + 10.0));
        assert_eq!(data(s.mob()).buttons, [3], "点按钮，规则应收到它的编号，一次");
    });
}
