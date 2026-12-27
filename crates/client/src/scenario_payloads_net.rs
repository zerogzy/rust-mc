//! 场景测试：模组消息和枪的动作在网络上走（openspec 变更 mod-payloads，`specs/mod-payloads/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。服务器是同一个线程里真的专用服务器，超平坦，只用回环地址；
//! 客户端只有连接和副本（[`Guest`]），不开世界。两端各有一份从同一个测试模组建的事件总线，像两台机器各装一份模组。

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ::game::guns::{GunAct, stack};
use glam::{DVec3, IVec3};
use modapi::payload::{RegisterPayloads, byte_buf_codecs::VAR_INT};
use modtest::RulesDir;
use net::Scheme;
use protocol::ClientOptions;
use protocol::game::player::{ServerboundSetCarriedItem, ServerboundUseItemOn};
use protocol::game::types::{BlockHitResult, Direction, InteractionHand};
use server::{DedicatedServer, Tuning, WorldSetup, payloads};
use sim::hooks::command::PlayerRef;
use sim::hooks::{But, Env, Hooks, ModDef, Payload, PayloadTarget, Prio, Registrar, UseItemOn, build};
use sim::item::Stack;
use sim::player::GameMode;

use crate::camera::Controller;
use crate::multiplayer::connect::RemoteSession;
use crate::multiplayer::{Link, Multiplayer};
use crate::replica::deliver;
use crate::scenario_remote_world::{LONG, TempDir, nap};

#[derive(Clone)]
struct Handles {
    ping: Payload<i32>,
    note: Payload<i32>,
    both: Payload<i32>,
    shout: Payload<i32>,
}

thread_local! {
    /// 建事件总线时登记拿到的，最后建的那一份。
    static MADE: RefCell<Option<Handles>> = const { RefCell::new(None) };
    /// 服务端收到的：（内容，那时玩家手里是什么）。
    static SERVER: RefCell<Vec<(i32, Option<&'static str>)>> = const { RefCell::new(Vec::new()) };
    /// 客户端收到的 `note`、`both`。几个客户端记在一起，由测试一个一个收。
    static CLIENT: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    /// [`CLICK`] 的右键方块事件每次点的是哪一格。
    static CLICKED: RefCell<Vec<IVec3>> = const { RefCell::new(Vec::new()) };
}

fn at_server() -> Vec<(i32, Option<&'static str>)> {
    SERVER.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

fn at_client() -> Vec<i32> {
    CLIENT.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

fn seen(v: i32) {
    CLIENT.with(|l| l.borrow_mut().push(v));
}

/// `ping` 往服务端，`note` 往客户端，`both` 两个方向：服务端收到以后加 100 回给发来的人。
/// `shout` 往服务端：收到以后用 `note` 发给手里有他脚下那一列的人，再加 1 发给离他 32 格以内的人，都除掉他。
fn register(r: &mut Registrar, version: &str) -> Handles {
    let ping = r.payloads(version).play_to_server("ping", VAR_INT, |v, who, _| SERVER.with(|l| l.borrow_mut().push((v, who.held.map(|s| s.name())))));
    let note = r.payloads(version).play_to_client("note", VAR_INT, seen);
    let own: Arc<std::sync::OnceLock<Payload<i32>>> = Arc::default();
    let back = own.clone();
    let both = r.payloads(version).play_bidirectional("both", VAR_INT, move |v, _, _| back.get().expect("登记完了").reply(v + 100), seen);
    let _ = own.set(both.clone());
    let to = note.clone();
    let shout = r.payloads(version).play_to_server("shout", VAR_INT, move |v, who, _| {
        let around = |radius| PayloadTarget::Around { at: who.player.pos, radius, but: Some(But::Sender) };
        to.send_to(around(None), v);
        to.send_to(around(Some(32.0)), v + 1);
    });
    Handles { ping, note, both, shout }
}

fn keep(h: Handles) {
    MADE.with(|m| *m.borrow_mut() = Some(h));
}

const ONE: ModDef = ModDef { id: "rmc_test_net", deps: &[], init: |r| keep(register(r, "1")) };
const TWO: ModDef = ModDef { id: "rmc_test_net", deps: &[], init: |r| keep(register(r, "2")) };
/// 消息和 [`ONE`] 一样，另外有人右键方块时用 `note` 给正在处理的玩家发 1。
const CLICK: ModDef = ModDef {
    id: "rmc_test_net",
    deps: &[],
    init: |r| {
        let h = register(r, "1");
        let note = h.note.clone();
        r.on::<UseItemOn>(Prio::Normal, move |ev, _| {
            CLICKED.with(|l| l.borrow_mut().push(ev.pos));
            note.send_to(PayloadTarget::Sender, 1);
        });
        keep(h);
    },
};
/// 只有一种可选的消息。
const EXTRA: ModDef = ModDef {
    id: "rmc_test_extra",
    deps: &[],
    init: |r| {
        let extra = r.payloads("1").optional().play_to_server("extra", VAR_INT, |_, _, _| panic!("服务端没有这一种"));
        keep(Handles { ping: extra.clone(), note: extra.clone(), both: extra.clone(), shout: extra });
    },
};

fn mods(list: &[&ModDef]) -> (Arc<Hooks>, Handles) {
    let rules = RulesDir::new();
    let hooks = build(list, &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("测试模组应通过启动检查：{e}"));
    (Arc::new(hooks), MADE.with(|m| m.borrow().clone()).expect("init 登记过"))
}

fn start(dir: &TempDir, hooks: Arc<Hooks>) -> DedicatedServer {
    DedicatedServer::start(&dir.0, Tuning { log: false, ..Tuning::default() }, WorldSetup { hooks, ..WorldSetup::plain() }).unwrap_or_else(|e| panic!("服务器起不来：{e}"))
}

/// 一个客户端：连接、副本和它那一份模组。
struct Guest {
    s: Box<RemoteSession>,
    hooks: Arc<Hooks>,
    send: Handles,
    /// 网络线程在它手里，要比连接后丢。
    _online: Multiplayer,
    _home: TempDir,
}

impl Guest {
    /// 连进去；进不去就返回断开的原因。
    fn try_enter(server: &mut DedicatedServer, name: &str, scheme: Scheme, mod_: &ModDef) -> Result<Guest, String> {
        let address = match scheme {
            Scheme::Quic => format!("quic://{}", server.quic_addr().expect("没有听 QUIC")),
            _ => format!("ws://{}/", server.ws_addr().expect("没有听 WebSocket")),
        };
        let mut options = ClientOptions::new(name);
        options.information.view_distance = 4;
        options.timeouts.read = Duration::from_secs(600);
        let (home, (hooks, send)) = (TempDir::new(), mods(&[mod_]));
        let mut online = Multiplayer::new(home.0.clone());
        online.mods = hooks.clone();
        online.join(&address, options);
        let end = Instant::now() + LONG;
        loop {
            server.tick();
            online.poll();
            if let Some(s) = online.take_ready() {
                return Ok(Guest { s, hooks, send, _online: online, _home: home });
            }
            if let Link::Failed(f) = &online.link {
                return Err(format!("{f:?}"));
            }
            assert!(Instant::now() < end, "{name} 一直进不去：{:#?}", server.log_lines());
            nap();
        }
    }

    fn enter(server: &mut DedicatedServer, name: &str, scheme: Scheme, mod_: &ModDef) -> Guest {
        Guest::try_enter(server, name, scheme, mod_).unwrap_or_else(|e| panic!("{name} 进不去：{e}"))
    }

    /// 照 `Local::ticked` 联机时那样把攒着的发出去。
    fn flush(&self) {
        for (kind, value) in self.hooks.take_payloads_to_server() {
            payloads::send(self.s.connection.handle(), &self.hooks, kind, value);
        }
    }

    fn gun(&self, a: GunAct) {
        payloads::send_gun(self.s.connection.handle(), a);
    }

    /// 服务器走，自己收，直到 `done`。
    #[track_caller]
    fn wait(&mut self, server: &mut DedicatedServer, what: &str, mut done: impl FnMut(&mut DedicatedServer) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            server.tick();
            deliver(&mut self.s.connection, &mut self.s.replica);
            assert_eq!(self.s.replica.lost, None, "客户端断开了");
            if done(server) {
                return;
            }
            assert!(Instant::now() < end, "等不到：{what}\n{:#?}", server.log_lines());
            nap();
        }
    }
}

/// 服务器那边的这个人。
fn person<R>(server: &mut DedicatedServer, name: &str, f: impl FnOnce(&mut ::game::Game) -> R) -> R {
    let g = server.game_mut();
    let id = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == name) == Some(true)).unwrap_or_else(|| panic!("{name} 不在"));
    g.as_player(id, f).expect("在")
}

fn hold(server: &mut DedicatedServer, name: &str, slot: usize, item: &str) {
    let s = Stack::named(item, 1).unwrap_or_else(|| panic!("应有 {item}"));
    person(server, name, |g| g.inv.items[slot] = Some(s));
}

// ---------------------------------------------------------------- 联机时的消息

fn 送到服务端(scheme: Scheme) {
    let dir = TempDir::server("");
    let mut server = start(&dir, mods(&[&ONE]).0);
    let mut alice = Guest::enter(&mut server, "Alice", scheme, &ONE);
    let mut bob = Guest::enter(&mut server, "Bob", scheme, &ONE);
    hold(&mut server, "Alice", 0, "apple");
    hold(&mut server, "Bob", 0, "bread");
    at_server();
    alice.send.ping.send_to_server(7);
    alice.flush();
    let mut got = Vec::new();
    alice.wait(&mut server, "Alice 的到了", |_| {
        got.append(&mut at_server());
        !got.is_empty()
    });
    bob.send.ping.send_to_server(-300);
    bob.flush();
    bob.wait(&mut server, "Bob 的到了", |_| {
        got.append(&mut at_server());
        got.len() > 1
    });
    for _ in 0..5 {
        server.tick();
    }
    got.append(&mut at_server());
    assert_eq!(got, [(7, Some("apple")), (-300, Some("bread"))]);
}

// mod-payloads / 联机时的消息 / 送到服务端
#[test]
fn 送到服务端_quic() {
    送到服务端(Scheme::Quic);
}

// mod-payloads / 联机时的消息 / 送到服务端
#[test]
fn 送到服务端_ws() {
    送到服务端(Scheme::Ws);
}

// mod-payloads / 联机时的消息 / 和动作的先后
#[test]
fn 和动作的先后() {
    let dir = TempDir::server("");
    let mut server = start(&dir, mods(&[&ONE]).0);
    let mut alice = Guest::enter(&mut server, "Alice", Scheme::Quic, &ONE);
    hold(&mut server, "Alice", 0, "apple");
    hold(&mut server, "Alice", 1, "bread");
    at_server();
    // 来回换很多次：两样走的不是一条通道的话，总有一次会反过来
    for i in 0..50 {
        let _ = alice.s.connection.send(ServerboundSetCarriedItem { slot: (i % 2) as i16 });
        alice.send.ping.send_to_server(i);
        alice.flush();
    }
    let mut got = Vec::new();
    alice.wait(&mut server, "都到了", |_| {
        got.append(&mut at_server());
        got.len() >= 50
    });
    let want: Vec<_> = (0..50).map(|i| (i, Some(if i % 2 == 0 { "apple" } else { "bread" }))).collect();
    assert_eq!(got, want);
}

// mod-payloads / 联机时的消息 / 版本不同
#[test]
fn 版本不同() {
    let dir = TempDir::server("");
    let mut server = start(&dir, mods(&[&ONE]).0);
    let why = Guest::try_enter(&mut server, "Alice", Scheme::Quic, &TWO).err().expect("版本不同，不该进得去");
    assert!(why.contains("rmc_test_net:ping"), "原因里应当有这种消息的名字：{why}");
}

// mod-payloads / 联机时的消息 / 可选的没有
#[test]
fn 可选的没有() {
    let dir = TempDir::server("");
    let mut server = start(&dir, Hooks::shared_empty());
    let mut alice = Guest::enter(&mut server, "Alice", Scheme::Quic, &EXTRA);
    alice.send.ping.send_to_server(1);
    alice.flush();
    let mut left = 20;
    alice.wait(&mut server, "过一阵", |_| {
        left -= 1;
        left == 0
    });
    assert_eq!(server.online().len(), 1, "还连着");
}

// ---------------------------------------------------------------- 服务端到客户端的消息

// mod-payloads / 服务端到客户端的消息 / 单人收到
#[test]
fn 单人收到() {
    let (hooks, h) = mods(&[&ONE]);
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    c.game.lv.set_hooks(hooks);
    at_client();
    let (mut w, mut fx) = (crate::testkit::Flat::default(), crate::fx::Fx::new(crate::sound::Sounds::without_device(None)));
    h.note.send_to_all_players(1);
    h.note.send_to_all_players(2);
    c.frame(0.05, &mut w, &mut fx);
    assert_eq!(at_client(), [1, 2]);
    // 两个方向的：客户端发，下一刻服务端回
    h.both.send_to_server(5);
    c.frame(0.05, &mut w, &mut fx);
    assert_eq!(at_client(), [105]);
    c.frame(0.05, &mut w, &mut fx);
    assert_eq!(at_client(), [0; 0], "只收到一次");
}

// mod-payloads / 服务端到客户端的消息 / 只发给一个人
#[test]
fn 只发给一个人() {
    let dir = TempDir::server("");
    let (hooks, h) = mods(&[&ONE]);
    let mut server = start(&dir, hooks);
    let mut alice = Guest::enter(&mut server, "Alice", Scheme::Quic, &ONE);
    let mut bob = Guest::enter(&mut server, "Bob", Scheme::Ws, &ONE);
    at_client();
    h.note.send_to_player(&PlayerRef { name: "Alice".into() }, 1);
    h.note.send_to_all_players(2);
    // 一个一个收，各自收到了什么分得开
    let collect = |g: &mut Guest, server: &mut DedicatedServer| {
        let mut got = Vec::new();
        g.wait(server, "发给全部的到了", |_| {
            got.append(&mut at_client());
            got.contains(&2)
        });
        got
    };
    assert_eq!(collect(&mut alice, &mut server), [1, 2]);
    assert_eq!(collect(&mut bob, &mut server), [2]);

    // 服务端回的只给发来的那个人
    bob.send.both.send_to_server(5);
    bob.flush();
    let mut got = Vec::new();
    bob.wait(&mut server, "回的到了", |_| {
        got.append(&mut at_client());
        !got.is_empty()
    });
    assert_eq!(got, [105]);
    let mut left = 20;
    alice.wait(&mut server, "过一阵", |_| {
        left -= 1;
        left == 0
    });
    assert_eq!(at_client(), [0; 0], "不是她发的");
}

// ---------------------------------------------------------------- 发给一部分玩家

/// 某处，两个人都围着它站。
const SPOT: DVec3 = DVec3::new(8.5, 64.0, 8.5);

fn column(p: DVec3) -> (i32, i32) {
    ((p.x.floor() as i32) >> 4, (p.z.floor() as i32) >> 4)
}

/// Alice、Bob 连着服务器，各站在给的地方，手里有自己脚下的那一列。
fn two_at(server: &mut DedicatedServer, alice: DVec3, bob: DVec3) -> (Guest, Guest) {
    let mut a = Guest::enter(server, "Alice", Scheme::Quic, &ONE);
    let mut b = Guest::enter(server, "Bob", Scheme::Ws, &ONE);
    for (g, name, at) in [(&mut a, "Alice", alice), (&mut b, "Bob", bob)] {
        person(server, name, |g| g.teleport(at.x, Some(at.y), at.z));
        let end = Instant::now() + LONG;
        while !g.s.replica.chunk.columns().any(|c| c == column(at)) {
            assert!(Instant::now() < end, "{name} 一直没收到脚下的区块");
            g.wait(server, "一刻", |_| true);
            nap();
        }
    }
    at_client();
    (a, b)
}

/// 前提：这时服务器上两个人还在给的地方。
#[track_caller]
fn assert_at(server: &mut DedicatedServer, alice: DVec3, bob: DVec3) {
    for (name, at) in [("Alice", alice), ("Bob", bob)] {
        let pos = person(server, name, |g| g.player.pos);
        assert!(pos.distance(at) < 0.5, "前提：{name} 应在 {at}，在 {pos}");
    }
}

/// 发给全部的 `last` 排在最后：收到它为止，这个人收到了什么。
#[track_caller]
fn until(g: &mut Guest, server: &mut DedicatedServer, last: i32) -> Vec<i32> {
    let mut got = Vec::new();
    g.wait(server, "发给全部的到了", |_| {
        got.append(&mut at_client());
        got.contains(&last)
    });
    got
}

// mod-payloads / 发给一部分玩家 / 离得近的
#[test]
fn 离得近的() {
    let dir = TempDir::server("");
    let (hooks, h) = mods(&[&ONE]);
    let mut server = start(&dir, hooks);
    let (near, far) = (SPOT + DVec3::X * 5.0, SPOT + DVec3::X * 100.0);
    let (mut alice, mut bob) = two_at(&mut server, near, far);
    assert_at(&mut server, near, far);
    h.note.send_to(PayloadTarget::Around { at: SPOT, radius: Some(32.0), but: None }, 1);
    h.note.send_to_all_players(2);
    assert_eq!(until(&mut alice, &mut server, 2), [1, 2], "离 5 格的收到");
    assert_eq!(until(&mut bob, &mut server, 2), [2], "离 100 格的只收到发给全部的");
    assert_at(&mut server, near, far);
}

// mod-payloads / 发给一部分玩家（没有单独的场景，需求里写着"手里有某一列区块的玩家"）
#[test]
fn 手里有那一列的() {
    let dir = TempDir::server("");
    let (hooks, h) = mods(&[&ONE]);
    let mut server = start(&dir, hooks);
    let (near, far) = (SPOT + DVec3::X * 5.0, SPOT + DVec3::X * 200.0);
    let (mut alice, mut bob) = two_at(&mut server, near, far);
    let has = |g: &Guest| g.s.replica.chunk.columns().any(|c| c == column(SPOT));
    let end = Instant::now() + LONG;
    // Bob 进来时可能就在那附近，走远了才忘掉
    while has(&bob) {
        assert!(Instant::now() < end, "Bob 一直没忘掉那一列");
        bob.wait(&mut server, "一刻", |_| true);
        nap();
    }
    assert!(has(&alice), "前提：Alice 手里有那一列");
    at_client();
    h.note.send_to(PayloadTarget::Around { at: SPOT, radius: None, but: None }, 1);
    h.note.send_to_all_players(2);
    assert_eq!(until(&mut alice, &mut server, 2), [1, 2]);
    assert_eq!(until(&mut bob, &mut server, 2), [2]);
}

// mod-payloads / 发给一部分玩家 / 除了自己
#[test]
fn 除了自己() {
    let dir = TempDir::server("");
    let (hooks, h) = mods(&[&ONE]);
    let mut server = start(&dir, hooks);
    // 站在一起，不挨着：挨着会互相挤开
    let beside = SPOT + DVec3::X;
    let (mut alice, mut bob) = two_at(&mut server, SPOT, beside);
    assert_at(&mut server, SPOT, beside);
    alice.send.shout.send_to_server(10);
    alice.flush();
    let mut got = Vec::new();
    bob.wait(&mut server, "Bob 收到 Alice 喊的", |_| {
        got.append(&mut at_client());
        got.len() >= 2
    });
    assert_eq!(got, [10, 11], "手里有那一列的、离得近的，各一条");
    h.note.send_to_all_players(2);
    assert_eq!(until(&mut alice, &mut server, 2), [2], "她自己的没有");
    assert_eq!(until(&mut bob, &mut server, 2), [2], "Bob 没有多收");
}

// mod-payloads / 发给一部分玩家（没有单独的场景，需求里写着"正在处理一个玩家的事时（事件、消息）……只送到他那里"，这里是事件）
//
// 右键的要是后进来的 Bob：先进来的 Alice 一直在引擎手上，换人时没写上名字的到发送时会算成她的，
// 换成她右键就看不出来。
#[test]
fn 事件里发给正在处理的玩家() {
    let dir = TempDir::server("");
    let (hooks, h) = mods(&[&CLICK]);
    let mut server = start(&dir, hooks);
    let beside = SPOT + DVec3::X;
    let (mut alice, mut bob) = two_at(&mut server, SPOT, beside);
    assert_at(&mut server, SPOT, beside);
    assert_eq!(server.game_mut().cmd.me.name, "Alice", "前提：没在处理谁时，引擎手上的是先进来的");

    // Bob 空手右键自己脚下那一格的顶面
    let ground = (beside - DVec3::Y).floor().as_ivec3();
    let hit_result = BlockHitResult { block_pos: ground.to_array(), direction: Direction::Up, location: beside.to_array(), inside: false, world_border_hit: false };
    let _ = bob.s.connection.send(ServerboundUseItemOn { hand: InteractionHand::MainHand, hit_result, sequence: 1 });
    let clicked = || CLICKED.with(|l| l.borrow().clone());
    bob.wait(&mut server, "服务端触发了右键方块事件", |_| !clicked().is_empty());
    h.note.send_to_all_players(2);
    assert_eq!(until(&mut bob, &mut server, 2), [1, 2], "右键的人收到一次");
    assert_eq!(until(&mut alice, &mut server, 2), [2], "另一个人只收到发给全部的");
    assert_eq!(clicked(), [ground], "前提：事件只触发了一次");
}

// ---------------------------------------------------------------- 枪的动作走消息

fn gun(server: &mut DedicatedServer) -> stack::Build {
    (*person(server, "Alice", |g| stack::build(&g.inv.items[0].expect("手里有枪")))).clone()
}

/// Alice 在服务器上，生存，手里一把装了 `n` 发的枪；等她站稳。
fn armed(dir: &TempDir, n: u32) -> (DedicatedServer, Guest) {
    let mut server = start(dir, Hooks::shared_empty());
    // 种子是随机的，自然刷的羊、猪可能正好站在枪口前面。要在有人进来以前关：人一进来就刷
    server.execute_console("gamerule spawn_mobs false");
    let mut alice = Guest::enter(&mut server, "Alice", Scheme::Quic, &EXTRA);
    let mut ak = Stack::named("ak47", 1).expect("应有 ak47");
    stack::change(&mut ak, |b| b.load(n));
    person(&mut server, "Alice", |g| {
        g.player.mode = GameMode::Survival;
        g.inv.items[0] = Some(ak);
    });
    alice.wait(&mut server, "脚下的区块到了", |s| person(s, "Alice", |g| g.player.pos.y) > 0.0);
    (server, alice)
}

// mod-payloads / 枪的动作走消息 / 联机开火
#[test]
fn 联机开火() {
    let dir = TempDir::server("");
    let (mut server, mut alice) = armed(&dir, 30);
    // 牛躲人，子弹晚到几刻它就跑出了瞄的地方。世界停着，人照样开枪，打没打中照样由服务器判
    server.execute_console("tick freeze");
    let feet = person(&mut server, "Alice", |g| g.player.pos);
    let at = feet + DVec3::Z * 4.0;
    let mobs = |s: &mut DedicatedServer| s.game_mut().mobs.list.iter().map(|m| (m.id, m.kind.spec().name, m.bbox(), m.health)).collect::<Vec<_>>();
    let out = server.execute_console(&format!("summon minecraft:cow {} {} {}", at.x, at.y, at.z));
    let all = mobs(&mut server);
    let [(id, "cow", body, full)] = all[..] else { panic!("前提：只有召唤出来的那只牛，没有别的挡着：{out:?}，{all:?}") };
    let eye = person(&mut server, "Alice", |g| g.player.pos + DVec3::Y * g.player.eye_height_target() as f64);
    let dir = ((body.min + body.max) * 0.5 - eye).normalize();
    alice.gun(GunAct::Fire { off: false, aiming: true, eye, muzzle: eye + dir * 0.5, dirs: vec![dir], target: None, seen: 12.5 });
    alice.wait(&mut server, "打出去了", |s| gun(s).loaded() == 29);
    // 打死了就不在了
    let now = mobs(&mut server);
    assert!(now.iter().all(|c| c.0 != id || c.3 < full), "牛 {id} 应当掉血：从 {eye} 往 {dir} 打，现在 {now:?}");
}

// mod-payloads / 枪的动作走消息 / 联机装弹和换模式
#[test]
fn 联机装弹和换模式() {
    let dir = TempDir::server("");
    let (mut server, mut alice) = armed(&dir, 10);
    let b = gun(&mut server);
    let round = Stack::named(b.rounds()[0], 64).expect("它用的子弹");
    person(&mut server, "Alice", |g| g.inv.items[9] = Some(round));
    alice.gun(GunAct::Load { off: false, count: 5 });
    alice.wait(&mut server, "装上了", |s| gun(s).loaded() == 15);
    assert_eq!(person(&mut server, "Alice", |g| g.inv.items[9].map(|s| s.count)), Some(59));

    let mut next = gun(&mut server);
    next.next_mode();
    let want = next.mode().map(|m| m.name.clone());
    assert_ne!(want, b.mode().map(|m| m.name.clone()), "前提：不止一种模式");
    alice.gun(GunAct::NextMode);
    alice.wait(&mut server, "换过去了", |s| gun(s).mode().map(|m| m.name.clone()) == want);
}

// mod-payloads / 枪的动作走消息 / 联机扔手雷
#[test]
fn 联机扔手雷() {
    let dir = TempDir::server("");
    let (mut server, mut alice) = armed(&dir, 0);
    person(&mut server, "Alice", |g| g.inv.items[0] = Stack::named("grenade", 3));
    let eye = person(&mut server, "Alice", |g| g.player.pos + DVec3::Y * g.player.eye_height_target() as f64);
    alice.gun(GunAct::Throw { eye, dir: DVec3::Y });
    alice.wait(&mut server, "扔出去了", |s| person(s, "Alice", |g| g.arms.missiles.len()) == 1);
    assert_eq!(person(&mut server, "Alice", |g| g.inv.items[0].map(|s| s.count)), Some(2));
}
