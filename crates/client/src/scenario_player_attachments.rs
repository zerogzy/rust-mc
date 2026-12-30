//! 场景测试：玩家身上的附件发给客户端（openspec 变更 net-player-attachments，`specs/mod-attachments/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。服务器是同一个线程里真的专用服务器，客户端是
//! [`crate::scenario_remote_world`] 的；每一端各建一份装着测试模组的事件总线，像几台机器各装一份。

use std::cell::Cell;
use std::sync::Arc;
use std::time::Instant;

use modtest::RulesDir;
use net::Scheme;
use protocol::Uuid;
use server::DedicatedServer;
use sim::attach::{AttachData, AttachmentSyncHandler, AttachmentType, Attachments, SyncHolder, SyncPlayer};
use sim::hooks::{AttachKey, Env, Hooks, ModDef, build};

use crate::scenario_remote_world::{LONG, Remote, TempDir, nap};

thread_local! {
    /// 客户端读过几次附件，几个客户端加在一起。
    static READS: Cell<u32> = const { Cell::new(0) };
}

fn byte(b: &[u8]) -> Option<u8> {
    READS.set(READS.get() + 1);
    b.first().copied()
}

/// 只发给自己。
struct Mine;

impl AttachmentSyncHandler<u8> for Mine {
    fn send_to_player(&self, holder: &SyncHolder, to: &SyncPlayer) -> bool {
        holder.is(to)
    }
    fn write(&self, value: &u8, _: bool, out: &mut Vec<u8>) {
        out.push(*value);
    }
    fn read(&self, data: &[u8], _: Option<&u8>) -> Option<u8> {
        byte(data)
    }
}

/// 头一次写全部，以后只写最后添的一项。
struct Tail;

impl AttachmentSyncHandler<Vec<u8>> for Tail {
    fn write(&self, value: &Vec<u8>, initial_sync: bool, out: &mut Vec<u8>) {
        out.push(initial_sync as u8);
        out.extend(if initial_sync { &value[..] } else { &value[value.len() - 1..] });
    }
    fn read(&self, data: &[u8], previous: Option<&Vec<u8>>) -> Option<Vec<u8>> {
        let (&all, rest) = data.split_first()?;
        let mut v = if all == 1 { Vec::new() } else { previous.cloned().unwrap_or_default() };
        v.extend(rest);
        Some(v)
    }
}

const MOD: ModDef = ModDef {
    id: "rmc_test_sync",
    deps: &[],
    init: |r| {
        r.attachment("mood", AttachmentType::builder(|| 0u8).sync(|v, out| out.push(*v), byte).build());
        r.attachment("secret", AttachmentType::builder(|| 0u8).build());
        r.attachment("kept", AttachmentType::builder(|| 0u8).serialize().copy_on_death().sync(|v, out| out.push(*v), byte).build());
        r.attachment("mine", AttachmentType::builder(|| 0u8).sync_with(Mine).build());
        r.attachment("tail", AttachmentType::builder(Vec::<u8>::new).sync_with(Tail).build());
    },
};

/// 一个服务器和几个装着同样模组的客户端。
pub(crate) struct Party {
    clients: Vec<(&'static str, Remote)>,
    pub(crate) server: DedicatedServer,
    mods: Vec<&'static ModDef>,
    /// 要比服务器和连接后丢。
    dirs: Vec<TempDir>,
}

fn hooks(mods: &[&ModDef]) -> Arc<Hooks> {
    let rules = RulesDir::new();
    Arc::new(build(mods, &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("测试用的模组应通过启动检查：{e}")))
}

impl Party {
    pub(crate) fn new(mods: &[&'static ModDef]) -> Party {
        let dir = TempDir::server("gamemode=survival");
        let mut server = dir.start_with(hooks(mods));
        crate::scenario_remote_world::no_spawns(&mut server);
        Party { clients: Vec::new(), server, mods: mods.to_vec(), dirs: vec![dir] }
    }

    /// 进来，站到 (x + 0.5, 地面, 0.5)。
    #[track_caller]
    pub(crate) fn enter(&mut self, name: &'static str, x: i32) {
        let home = TempDir::new();
        let r = Remote::start(name, &mut self.server, &home, Scheme::Quic, hooks(&self.mods));
        self.dirs.push(home);
        self.clients.push((name, r));
        self.tp(name, x);
    }

    #[track_caller]
    pub(crate) fn tp(&mut self, name: &'static str, x: i32) {
        // 进来的地方可能正好就是 `x`，要等到真的传送过
        let was = self.client(name).c.replica.position.last_teleport();
        self.server.execute_console(&format!("tp {name} {x}.5 -60 0.5"));
        self.wait("传送到了", |p| {
            let c = &p.client(name).c;
            let me = &c.game.player;
            c.replica.position.last_teleport() != was && me.on_ground && (me.pos.x - x as f64 - 0.5).abs() < 0.01 && (me.pos.y + 60.0).abs() < 0.01
        });
    }

    #[track_caller]
    pub(crate) fn leave(&mut self, name: &'static str) {
        let i = self.clients.iter().position(|c| c.0 == name).expect("在场");
        let (_, mut r) = self.clients.remove(i);
        r.c.leave_server();
        self.wait("离开了", |p| p.server.online().iter().all(|o| o.name != name));
    }

    pub(crate) fn client(&mut self, name: &str) -> &mut Remote {
        &mut self.clients.iter_mut().find(|c| c.0 == name).unwrap_or_else(|| panic!("{name} 没进来")).1
    }

    /// 服务器一刻，每个客户端一帧。
    pub(crate) fn tick(&mut self) {
        self.server.tick();
        for (name, r) in &mut self.clients {
            r.alone();
            assert_eq!(r.c.replica.lost, None, "{name} 断开了");
            assert!(r.c.replica.unknown.is_empty(), "有没人认的包：{:?}", r.c.replica.unknown);
        }
    }

    pub(crate) fn run(&mut self, n: usize) {
        for _ in 0..n {
            self.tick();
            nap();
        }
    }

    #[track_caller]
    pub(crate) fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Party) -> bool) {
        let end = Instant::now() + LONG;
        while !done(self) {
            assert!(Instant::now() < end, "等不到：{what}\n服务器日志：{:#?}", self.server.log_lines());
            self.tick();
            nap();
        }
    }

    /// 服务器那边的这个人。
    pub(crate) fn there<R>(&mut self, name: &str, f: impl FnOnce(&mut game::Game) -> R) -> R {
        let g = self.server.game_mut();
        let id = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == name) == Some(true)).unwrap_or_else(|| panic!("{name} 不在服务器上"));
        g.as_player(id, f).expect("在")
    }

    /// `viewer` 的客户端上 `who` 身上的附件，和那个客户端的事件总线；看不见他是 None。
    pub(crate) fn seen<R>(&mut self, viewer: &str, who: &str, f: impl FnOnce(&Attachments, &Hooks) -> R) -> Option<R> {
        let c = &self.client(viewer).c;
        let list = if viewer == who {
            &c.game.player.attachments
        } else {
            let id = Uuid::offline_player(who);
            &c.replica.entities.people.list().iter().find(|p| p.uuid == id)?.player.attachments
        };
        Some(f(list, &c.game.lv.hooks))
    }
}

fn key<T: AttachData>(h: &Hooks, name: &str) -> AttachKey<T> {
    h.attachment(&format!("rmc_test_sync:{name}")).expect("应登记过")
}

impl Party {
    /// `viewer` 看 `who` 身上的 `name`；没有是 None。
    fn read<T: AttachData>(&mut self, viewer: &str, who: &str, name: &str) -> Option<T> {
        self.seen(viewer, who, |a, h| a.get(key::<T>(h, name)).cloned())?
    }

    fn set<T: AttachData>(&mut self, name: &str, v: T) {
        self.there("Alice", |g| _ = g.player.attachments.set_data(key(&g.lv.hooks, name), v));
    }

    /// Alice 身上的 `name` 在这些人的客户端上都是 `v`。
    #[track_caller]
    fn all_see<T: AttachData + PartialEq + std::fmt::Debug>(&mut self, viewers: &[&str], name: &str, v: Option<T>) {
        let what = format!("{viewers:?} 看见 {name} 是 {v:?}");
        self.wait(&what, |p| viewers.iter().all(|w| p.sees("Alice", w) && p.read::<T>(w, "Alice", name) == v));
    }

    fn sees(&mut self, who: &str, viewer: &str) -> bool {
        self.seen(viewer, who, |_, _| ()).is_some()
    }
}

const BOTH: [&str; 2] = ["Alice", "Bob"];

/// Alice 在 0，Bob 在 4，互相看得见。
fn two() -> Party {
    let mut p = Party::new(&[&MOD]);
    p.enter("Alice", 0);
    p.enter("Bob", 4);
    p.wait("互相看得见", |p| p.sees("Alice", "Bob") && p.sees("Bob", "Alice"));
    p
}

// mod-attachments / 附件发给客户端 / 玩家的附件自己和别人都读得到
// mod-attachments / 玩家的附件什么时候发 / 进来以后变了
#[test]
fn 设了变了去掉了两边都跟着() {
    let mut p = two();
    p.set("secret", 9u8);
    p.set("mood", 3u8);
    p.all_see(&BOTH, "mood", Some(3u8));
    p.set("mood", 4u8);
    p.all_see(&BOTH, "mood", Some(4u8));
    p.there("Alice", |g| g.player.attachments.remove_data(key::<u8>(&g.lv.hooks, "mood")));
    p.all_see(&BOTH, "mood", None::<u8>);
    // 取默认值时建的也发
    p.there("Alice", |g| _ = g.player.attachments.get_data(key::<u8>(&g.lv.hooks, "mood")));
    p.all_see(&BOTH, "mood", Some(0u8));
    for w in BOTH {
        assert_eq!(p.read::<u8>(w, "Alice", "secret"), None, "{w}：没登记发给客户端的不该有");
    }
    assert_eq!(p.read::<u8>("Alice", "Bob", "mood"), None, "Bob 身上没设过");
}

// mod-attachments / 玩家的附件什么时候发 / 进来时已经有的
#[test]
fn 进来时已经有的() {
    let mut p = Party::new(&[&MOD]);
    p.enter("Alice", 0);
    p.set("kept", 3u8);
    p.all_see(&["Alice"], "kept", Some(3u8));
    p.enter("Bob", 4);
    p.all_see(&["Bob"], "kept", Some(3u8));
    // 自己重新进来也是全部
    p.leave("Alice");
    p.enter("Alice", 0);
    p.all_see(&BOTH, "kept", Some(3u8));
}

// mod-attachments / 玩家的附件什么时候发 / 直接改了值
// mod-attachments / 玩家的附件什么时候发 / 没变不发
#[test]
fn 直接改了值要说一声() {
    let mut p = two();
    p.set("mood", 3u8);
    p.all_see(&BOTH, "mood", Some(3u8));
    let reads = READS.get();
    p.there("Alice", |g| *g.player.attachments.get_data(key::<u8>(&g.lv.hooks, "mood")) = 8);
    p.run(20);
    assert_eq!(READS.get(), reads, "没说要发的不该发");
    assert_eq!(p.read::<u8>("Bob", "Alice", "mood"), Some(3));
    p.there("Alice", |g| g.player.attachments.sync_data(key::<u8>(&g.lv.hooks, "mood")));
    p.all_see(&BOTH, "mood", Some(8u8));
}

// mod-attachments / 玩家的附件什么时候发 / 重生
#[test]
fn 重生以后只剩保留的() {
    let mut p = two();
    p.set("kept", 4u8);
    p.set("mood", 3u8);
    p.all_see(&BOTH, "kept", Some(4u8));
    p.all_see(&BOTH, "mood", Some(3u8));
    p.server.execute_console("kill Alice");
    p.wait("死了", |p| !p.client("Alice").c.game.player.alive());
    p.client("Alice").c.local.ask_respawn();
    p.wait("重生了", |p| p.there("Alice", |g| g.player.alive()) && p.client("Alice").c.game.player.alive());
    p.all_see(&BOTH, "mood", None::<u8>);
    p.all_see(&BOTH, "kept", Some(4u8));
    // 新的身体上接着变
    p.set("mood", 5u8);
    p.all_see(&BOTH, "mood", Some(5u8));
}

// mod-attachments / 玩家的附件什么时候发 / 走远再回来
#[test]
fn 走远再回来() {
    let mut p = two();
    p.set("mood", 3u8);
    p.all_see(&BOTH, "mood", Some(3u8));
    p.tp("Alice", 1000);
    p.wait("Bob 看不见她了", |p| !p.sees("Alice", "Bob"));
    p.set("mood", 5u8);
    p.all_see(&["Alice"], "mood", Some(5u8));
    p.tp("Alice", 0);
    p.all_see(&BOTH, "mood", Some(5u8));
}

// mod-attachments / 发不发给某个人 / 只发给自己
#[test]
fn 只发给自己() {
    let mut p = two();
    p.set("mine", 3u8);
    // 后设的到了，先设的也早该到了
    p.set("mood", 1u8);
    p.all_see(&BOTH, "mood", Some(1u8));
    p.all_see(&["Alice"], "mine", Some(3u8));
    assert_eq!(p.read::<u8>("Bob", "Alice", "mine"), None, "变化不该发给 Bob");
    p.enter("Carol", 8);
    p.all_see(&["Carol"], "mood", Some(1u8));
    assert_eq!(p.read::<u8>("Carol", "Alice", "mine"), None, "刚看得见时也不该发给 Carol");
}

// mod-attachments / 发不发给某个人 / 只写变化
#[test]
fn 只写变化() {
    let mut p = Party::new(&[&MOD]);
    p.enter("Alice", 0);
    let push = |p: &mut Party, v: u8| {
        p.there("Alice", |g| {
            let k = key::<Vec<u8>>(&g.lv.hooks, "tail");
            g.player.attachments.get_data(k).push(v);
            g.player.attachments.sync_data(k);
        });
        p.run(1);
    };
    push(&mut p, 1);
    push(&mut p, 2);
    p.enter("Bob", 4);
    p.all_see(&BOTH, "tail", Some(vec![1u8, 2]));
    push(&mut p, 3);
    p.all_see(&BOTH, "tail", Some(vec![1u8, 2, 3]));
}
