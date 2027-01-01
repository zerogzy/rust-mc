//! 场景测试：村民的交易界面（openspec 变更 vanilla-extra-villager-mob，specs/villager-trading/spec.md 的「交易界面」），不读官方 jar。
//!
//! 约定：
//! - 在子进程里只装 `vanilla_extra`；专用服务器是同一个线程里真的服务器，只用回环地址，看格子的是 [`Remote`]；
//! - 界面照 `App::remote_screen` 打开，点按钮、滚轮都走 `Screen`，和玩家用鼠标一样；
//! - 界面 276×166，在 427×240 里居中；交易按钮从 (5, 18) 起，每个 88×20（26.3 `MerchantScreen`）。

use glam::DVec3;
use net::Scheme;
use server::DedicatedServer;
use sim::item::{Slot, Stack};
use sim::menu::MenuTypes;
use sim::mob::Kind;
use sim::trading::{ItemCost, MerchantOffer, MerchantOffers};
use sim::uses::Menu;
use ::game::Game;
use ::game::menu::{Port, SlotRef};
use vanilla_extra::villager::{Extra, FARMER, MENU, Villager};

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::Screen;
use crate::options::Act;
use crate::scenario_remote_world::{self as remote, Remote, TempDir};
use crate::testkit::{Flat, with_mods};

const GUI: (f32, f32) = (427.0, 240.0);
const BOOKS: [[bool; 2]; 4] = [[false; 2]; 4];

fn st(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("物品表里应有 {name}"))
}

/// 第 `k` 笔：`k + 1` 个小麦换一个绿宝石，彼此分得清。
fn offers(n: usize) -> MerchantOffers {
    MerchantOffers((0..n).map(|k| MerchantOffer::new(ItemCost::new(st("wheat", k as u8 + 1)), None, st("emerald", 1), 16, 2, 0.05)).collect())
}

/// 连着专用服务器的玩家，开着一个有 `n` 笔交易的农民的界面，物品栏第 0 格有 20 个小麦。
struct Shop {
    server: DedicatedServer,
    r: Remote,
    sc: Screen,
    gui: Gui,
    villager: u32,
    _dirs: (TempDir, TempDir),
}

/// 准星对准它，按一下使用键。
fn use_on(server: &mut DedicatedServer, r: &mut Remote, villager: u32) {
    let m = server.game_mut().mobs.get(villager).expect("前提：村民在");
    let to = m.pos + DVec3::Y * (m.height() / 2.0);
    let p = &mut r.c.game.player;
    let d = to - (p.pos + DVec3::Y * p.eye_height_target() as f64);
    (p.y_rot, p.x_rot) = ((-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.x.hypot(d.z)).to_degrees() as f32);
    r.alone();
    r.c.act(Act::Use, true);
    r.c.act(Act::Use, false);
}

impl Shop {
    fn open(n: usize) -> Self {
        let hooks = crate::hooks::shared();
        let (dir, home) = (TempDir::server("gamemode=survival"), TempDir::new());
        let mut server = dir.start_with(hooks.clone());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, hooks);
        let at = r.settle(&mut server);
        let kind = Kind::named("minecraft:villager").expect("前提：有村民");
        let villager = remote::person(&mut server, |g| {
            g.inv = Default::default();
            g.inv.items[0] = Some(st("wheat", 20));
            let id = g.mobs.spawn(kind, at + DVec3::Z * 2.0, false, false);
            let d = g.mobs.get_mut(id).and_then(|m| m.data_mut::<Villager>()).expect("前提：村民有自己的字段");
            (d.profession, d.xp, d.offers) = (FARMER, 2, Some(offers(n)));
            id
        })
        .expect("Alice 在服务器的世界里");
        r.wait(&mut server, "看得见村民，手里拿着小麦", |s, r| {
            let landed = s.game_mut().mobs.get(villager).is_some_and(|m| m.on_ground);
            landed && r.c.replica.entities.mobs().iter().any(|m| m.id == villager) && r.c.game.inv.items[0] == Some(st("wheat", 20))
        });
        use_on(&mut server, &mut r, villager);
        let want = Menu::Entity(villager, MenuTypes::of(&crate::hooks::shared()).by_name(MENU).expect("前提：有交易菜单"));
        r.wait(&mut server, "客户端开着交易界面，有全部的交易", |_, r| r.c.game.menu.menu == Some(want) && seen(&r.c.game).is_some_and(|e| e.offers.0.len() == n));
        let mut sc = Screen::try_block(want, r.c.game.menu.state, &r.c.game.lv, GUI, &BOOKS).expect("交易菜单登记了界面");
        sc.c.clone_from(&r.c.game.menu);
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = GUI;
        let mut s = Self { server, r, sc, gui, villager, _dirs: (dir, home) };
        s.draw();
        s
    }

    /// 画一帧：界面在画的时候读交易。
    fn draw(&mut self) {
        self.sc.update(&self.gui, &mut Port::new(&mut self.r.c.game, &mut Flat::default()));
        let mut cv = Canvas::new(1.0, self.gui.atlas.white);
        self.sc.draw(&mut self.gui, &mut cv, &self.r.c.game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
    }

    /// 左键点一下，再画一帧。
    fn press(&mut self, (x, y): (f32, f32)) {
        let mut w = Flat::default();
        let mut port = Port::new(&mut self.r.c.game, &mut w);
        self.sc.update(&self.gui, &mut port);
        self.sc.mouse_down(&mut self.gui, &mut port, x, y, 0, false);
        self.sc.mouse_up(&self.gui, &mut port, x, y, 0, false);
        self.sc.update(&self.gui, &mut port);
        self.draw();
    }

    fn slot(&self, r: SlotRef) -> (f32, f32) {
        self.sc.center_of(r).unwrap_or_else(|| panic!("界面里应有 {r:?}"))
    }

    /// 从上往下第 `i` 个交易按钮的中间。
    fn button(&self, i: usize) -> (f32, f32) {
        // 第一个原料格在 (136, 37)，格子的中间再加 8
        let (x, y) = self.slot(SlotRef::Craft(0));
        (x - 136.0 - 8.0 + 5.0 + 44.0, y - 37.0 - 8.0 + 18.0 + 20.0 * i as f32 + 10.0)
    }

    fn inputs(g: &Game) -> Slot {
        g.menu.get(&g.inv, SlotRef::Craft(0))
    }
}

fn seen(g: &Game) -> Option<Extra> {
    Extra::read(&g.menu.payload)
}

/// 能力 villager-trading / 需求「交易界面」 / 场景「翻页」
#[test]
fn 翻页() {
    with_mods(concat!(module_path!(), "::翻页"), &[&vanilla_extra::MOD], || {
        let mut s = Shop::open(9);
        let (x, y) = s.button(0);
        assert!(s.sc.wheel(x, y, -1.0), "列表应用掉滚轮");
        s.draw();
        s.press((x, y));
        // 选中第二笔：物品栏里的小麦自动放进原料格，换出一个绿宝石；第二笔要 2 个小麦
        s.r.wait(&mut s.server, "小麦放进原料格，有结果", |_, r| Shop::inputs(&r.c.game) == Some(st("wheat", 20)) && r.c.game.menu.get(&r.c.game.inv, SlotRef::Result) == Some(st("emerald", 1)));
        let at = s.slot(SlotRef::Result);
        s.press(at);
        s.r.wait(&mut s.server, "拿走绿宝石，扣掉 2 个小麦", |_, r| r.c.game.inv.carried == Some(st("emerald", 1)) && Shop::inputs(&r.c.game) == Some(st("wheat", 18)));
        let uses: Vec<i32> = seen(&s.r.c.game).expect("还开着").offers.0.iter().map(|o| o.uses).collect();
        assert_eq!(uses, [0, 1, 0, 0, 0, 0, 0, 0, 0], "用掉的是第二笔");
    });
}

/// 能力 villager-trading / 需求「交易界面」 / 场景「联机」
#[test]
fn 联机() {
    with_mods(concat!(module_path!(), "::联机"), &[&vanilla_extra::MOD], || {
        let mut s = Shop::open(3);
        let same = |s: &mut Shop, when: &str| {
            let id = s.villager;
            let there = s.server.game_mut().mobs.get(id).and_then(|m| m.data::<Villager>()).map(|d| (d.offers.clone(), d.level, d.xp)).expect("村民在服务器上");
            let here = seen(&s.r.c.game).expect("交易界面有多发的数据");
            assert_eq!((Some(here.offers.clone()), here.level, here.xp), there, "{when}：客户端看到的和服务器一样");
            here
        };
        let before = same(&mut s, "刚打开");
        assert_eq!(before.offers.0.iter().map(|o| (o.cost_a_count(), o.uses)).collect::<Vec<_>>(), [(1, 0), (2, 0), (3, 0)]);
        let at = s.button(2);
        s.press(at);
        s.r.wait(&mut s.server, "第三笔有结果", |_, r| r.c.game.menu.get(&r.c.game.inv, SlotRef::Result) == Some(st("emerald", 1)));
        let at = s.slot(SlotRef::Result);
        s.press(at);
        s.r.wait(&mut s.server, "换到一个绿宝石，次数用掉一次", |_, r| {
            r.c.game.inv.carried == Some(st("emerald", 1)) && Shop::inputs(&r.c.game) == Some(st("wheat", 17)) && seen(&r.c.game).is_some_and(|e| e.offers.0[2].uses == 1)
        });
        let after = same(&mut s, "换了一次");
        assert_eq!((after.offers.0[2].uses, after.xp), (1, 4), "这笔用掉一次，村民多 2 点经验");
        let held = remote::person(&mut s.server, |g| (g.inv.carried.clone(), Shop::inputs(g))).expect("Alice 在服务器的世界里");
        assert_eq!(held, (Some(st("emerald", 1)), Some(st("wheat", 17))), "服务器上手里的和原料格");
    });
}

/// 能力 villager-trading / 需求「买东西」 / 场景「走了的玩家」
#[test]
fn 走了的玩家() {
    with_mods(concat!(module_path!(), "::走了的玩家"), &[&vanilla_extra::MOD], || {
        let Shop { mut server, r, villager, _dirs, .. } = Shop::open(2);
        let trading = |s: &mut DedicatedServer| s.game_mut().mobs.get(villager).and_then(|m| m.data::<Villager>()).expect("村民还在").trading;
        assert!(trading(&mut server).is_some(), "前提：在和 Alice 交易");
        // 界面开着就断了线
        drop(r);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while trading(&mut server).is_some() {
            assert!(std::time::Instant::now() < end, "村民一直没放开\n服务器日志：{:#?}", server.log_lines());
            server.tick();
            remote::nap();
        }

        let home = TempDir::new();
        let mut bob = Remote::start("Bob", &mut server, &home, Scheme::Quic, crate::hooks::shared());
        bob.wait(&mut server, "Bob 站在地上", |_, r| r.c.game.player.on_ground);
        let menu = MenuTypes::of(&crate::hooks::shared()).by_name(MENU).expect("前提：有交易菜单");
        let to = server.game_mut().mobs.get(villager).expect("村民还在").pos;
        let beside = to + DVec3::Z * 1.5;
        // 他进来的地方可能本来就在旁边，要等到真的挪过去：传送会改朝向，晚到就把下面对好的准星转走
        let was = bob.c.replica.position.last_teleport();
        server.execute_console(&format!("tp Bob {:?} {:?} {:?}", beside.x, beside.y, beside.z));
        bob.wait(&mut server, "Bob 到了村民跟前，看得见它", |_, r| r.c.replica.position.last_teleport() != was && r.pos().distance(beside) < 0.1 && r.c.replica.entities.mobs().iter().any(|m| m.id == villager));
        use_on(&mut server, &mut bob, villager);
        bob.wait(&mut server, "Bob 打开了交易", |_, r| r.c.game.menu.menu == Some(Menu::Entity(villager, menu)));
    });
}
