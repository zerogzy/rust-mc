//! 场景测试：物品冷却的包发给谁、冷却不存档（openspec 变更 vanilla-extra-shields，
//! `specs/vanilla-extra-shields/spec.md` 的「物品冷却」）。规则在 `crates/game/tests/scenario/item_cooldowns.rs`，
//! 客户端收下以后怎样在 `crates/client/src/scenario_item_cooldowns.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 写的时候还没有盾牌，用底层的面包代替（也是按住右键用）。
//! 发包的测试里两个人都从内存连接进来，刻由测试推进；存档的测试在临时目录里真的建世界、存、关、重新打开，世界是超平坦的，
//! 不读官方 jar。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use game::access::EditWorld;
use game::{Action, Game, NoHost, Someone};
use glam::DVec3;
use net::{ClientConfig, Listener, ServerConfig};
use protocol::game::misc::ClientboundCooldown;
use protocol::{ClientConnection, ClientEvent, ClientOptions, HANDSHAKE_VERSION, Protocols, ServerOptions, Uuid};
use server::world::session::{self, Config, Create, Info, Owner, Place};
use server::world::{StoreEdit, save};
use server::{EmbeddedHooks, Server, WorldSetup};
use sim::Blocks;
use sim::commands::Me;
use sim::item::{Slot, Stack};
use sim::mob::PLAYER;
use sim::player::{GameMode, Player};
use world::{AIR, BlockId, STONE};

fn bread() -> Stack {
    Stack::named("bread", 3).expect("前提：物品表里有面包")
}

/// 饿着、主手拿着面包。
fn hold_bread(g: &mut Game) {
    g.player.vitals.food = 10;
    (g.inv.items, g.inv.offhand, g.inv.selected) = ([const { None }; 36], None, 0);
    g.inv.items[0] = Some(bread());
}

/// 对着天右键一次，开始用了没有。
fn press(g: &mut Game, w: &mut impl EditWorld) -> bool {
    g.act(Action::UseItem, w);
    g.hands_on.eating.is_some()
}

// ---------------- 发给谁 ----------------

/// y < 64 是石头，不会变。
struct Flat;

impl Blocks for Flat {
    fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
        if y < 64 { STONE } else { AIR }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

/// 两个人隔 3 格站着，都拿着面包。
struct Rig {
    g: Game,
    w: Flat,
    s: Server,
    people: Vec<(u32, ClientConnection)>,
}

impl Rig {
    fn new() -> Rig {
        let mut g = Game::new(FEET, GameMode::Survival);
        g.spawned = true;
        let s = Server::new(Listener::memory(ServerConfig::new(HANDSHAKE_VERSION)), ServerOptions::default()).expect("服务端应建得起来");
        let mut r = Rig { g, w: Flat, s, people: Vec::new() };
        let mut p = Someone::new(Me::new("P1", Uuid::offline_player("P1").0), GameMode::Survival);
        p.player = Player::new(FEET + DVec3::X * 3.0, GameMode::Survival);
        p.spawned = true;
        let ids = [r.g.id, r.g.join(p)];
        for (name, id) in ["P0", "P1"].into_iter().zip(ids) {
            let c = r.connect(name, id);
            r.people.push((id, c));
        }
        (0..2).for_each(|who| r.on(who, |g, _| hold_bread(g)));
        assert!(r.tick().iter().all(Vec::is_empty), "前提：还没有冷却，不发");
        r
    }

    fn connect(&mut self, name: &str, id: u32) -> ClientConnection {
        let connection = self.s.listener().listener().connect_local(ClientConfig::new(HANDSHAKE_VERSION)).expect("内存连接应连得上");
        let mut c = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), ClientOptions::new(name));
        for _ in 0..64 {
            self.s.receive(&mut self.g, &mut EmbeddedHooks);
            drain(&mut c);
            if let Some(p) = self.s.players.iter_mut().find(|p| p.profile.name == name) {
                p.id = Some(id);
                return c;
            }
        }
        panic!("{name} 进不来");
    }

    /// 换到这个人身上做点什么。
    fn on<R>(&mut self, who: usize, f: impl FnOnce(&mut Game, &mut Flat) -> R) -> R {
        let (id, w) = (self.people[who].0, &mut self.w);
        self.g.as_player(id, |g| f(g, w)).expect("应在场")
    }

    /// 走一刻，返回每个人收到的冷却的包：哪一组、多久。
    fn tick(&mut self) -> Vec<Vec<(&'static str, i32)>> {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        let round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        assert!(round.ran, "前提：世界走了");
        self.s.send(&mut self.g);
        self.people.iter_mut().map(|(_, c)| drain(c)).collect()
    }
}

fn drain(c: &mut ClientConnection) -> Vec<(&'static str, i32)> {
    c.tick(&mut ());
    let mut out = Vec::new();
    c.process(&mut out, |out: &mut Vec<(&'static str, i32)>, e| {
        let all = match e {
            ClientEvent::Packet(p) => vec![p],
            ClientEvent::Bundle(all) => all,
            ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
            _ => Vec::new(),
        };
        out.extend(all.iter().filter_map(|p| p.get::<ClientboundCooldown>()).map(|p| (p.cooldown_group.as_str(), p.duration)));
    });
    out
}

// vanilla-extra-shields / 物品冷却 / 只告诉本人
#[test]
fn 只告诉本人() {
    // 房主、来客各当一次本人
    for who in [0, 1] {
        let mut r = Rig::new();
        r.on(who, |g, _| g.player.cooldowns.add(&bread(), 100));
        let mut got = [Vec::new(), Vec::new()];
        for n in 1..=120 {
            for (all, new) in got.iter_mut().zip(r.tick()) {
                all.extend(new.into_iter().map(|(group, duration)| (n, group, duration)));
            }
        }
        assert_eq!(got[who], [(1, "minecraft:bread", 100), (100, "minecraft:bread", 0)], "{who} 号自己：第几刻收到、哪一组、多久");
        assert!(got[1 - who].is_empty(), "另一个人一个都收不到：{:?}", got[1 - who]);
    }
}

// vanilla-extra-shields / 物品冷却（正文：给每个玩家各记各的）
#[test]
fn 一个人冷却另一个人照用() {
    for who in [0, 1] {
        let mut r = Rig::new();
        r.on(who, |g, _| g.player.cooldowns.add(&bread(), 100));
        r.tick();
        assert!(!r.on(who, |g, w| press(g, w)), "{who} 号在冷却");
        assert!(r.on(1 - who, |g, w| press(g, w)), "另一个人能用");
    }
}

// ---------------- 不存档 ----------------

/// 世界的目录名。
const WORLD: &str = "rmc-test-world";

/// 存档的根目录，丢掉时删掉（断言失败也算）。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-item-cooldowns-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("临时目录删不掉：{}", self.0.display());
    }
}

/// 打开着的世界，甲坐 0 号位。字段按这个次序丢：断言失败时先放开存档，再删目录。
struct Saved {
    save: Option<save::Save>,
    seed: i64,
    name: String,
    bare: Vec<(i32, i32)>,
    g: Game,
    w: StoreEdit,
    root: TempDir,
}

impl Saved {
    /// 新建（目录是空的）或者打开存过的。
    fn open(root: TempDir) -> Saved {
        let WorldSetup { hooks, pools, .. } = WorldSetup::plain();
        let cfg = Config { dir: Some(root.0.join(WORLD)), jar: None, extra_packs: &[], hooks, debug: None };
        let new = Create { name: WORLD.into(), seed: 7, mode: GameMode::Survival, allow_commands: false, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None };
        let loaded = save::open(&root.0, WORLD).unwrap_or_else(|e| panic!("打不开存档：{e}"));
        let prepared = session::prepare(&cfg, Some(loaded), &new, WORLD).unwrap_or_else(|e| panic!("建不了世界：{e}"));
        let mut w = StoreEdit::new(prepared.terrain.clone(), 2, pools);
        let mut g = Game::new(DVec3::new(2.5, -60.0, 0.5), prepared.mode);
        // 存过的照平常那样回到上次的地方：跳到指定位置的不恢复血量、饥饿
        let place = if prepared.created() { Place::At([2.5, -60.0, 0.5, 0.0, 0.0]) } else { Place::Last };
        let session::Opened { save, seed, name, bare, .. } = prepared.restore(&cfg, place, None, &mut w.store, &mut g);
        assert!(save.is_some(), "前提：这个世界读写存档");
        session::fire_load(&mut g, &mut w);
        g.set_me(Me::new("甲", 1));
        Saved { save, seed, name, bare, g, w, root }
    }

    /// 进来一个人。
    fn join(&mut self, name: &str, uuid: u128) -> u32 {
        session::join(self.save.as_ref(), &mut self.g, Me::new(name, uuid)).unwrap_or_else(|e| panic!("应进得来：{e}"))
    }

    fn on<R>(&mut self, who: u32, f: impl FnOnce(&mut Game, &mut StoreEdit) -> R) -> R {
        let w = &mut self.w;
        self.g.as_player(who, |g| f(g, w)).expect("应在场")
    }

    /// 关闭世界，等存档写完。
    fn close(self) -> TempDir {
        let Saved { mut save, seed, name, bare, mut g, mut w, root } = self;
        session::close(&mut save, &mut g, &mut w, Info { name: &name, seed, bare: &bare, owner: Owner::Host });
        assert!(save.is_none(), "前提：存档写完、放开了");
        drop((g, w));
        assert!(root.0.join(WORLD).join("world.json").is_file(), "前提：世界存下来了");
        root
    }

    /// 拿上面包，开始很长的冷却。
    fn cool(&mut self, who: u32) {
        self.on(who, |g, w| {
            hold_bread(g);
            g.player.cooldowns.add(&bread(), 100_000);
            assert!(!press(g, w), "前提：{who} 在冷却，用不了");
        });
    }

    /// 面包、饥饿都存下来了，冷却没有。
    #[track_caller]
    fn fresh(&mut self, who: u32, what: &str) {
        self.on(who, |g, w| {
            let held: Slot = g.inv.items[0].clone();
            assert_eq!((held, g.player.vitals.food), (Some(bread()), 10), "前提：{what}，别的照原样存下来了");
            assert!(!g.player.cooldowns.is_on_cooldown(&bread()), "{what}，不在冷却");
            g.inv.selected = 0;
            assert!(press(g, w), "{what}，马上能用");
        });
    }
}

// vanilla-extra-shields / 物品冷却（正文：冷却不存档；退出服务器再进来）
#[test]
fn 退出再进来不在冷却() {
    let mut r = Saved::open(TempDir::new());
    let yi = r.join("乙", 2);
    r.cool(yi);
    session::leave(r.save.as_mut(), &mut r.g, yi, &mut r.w);
    assert!(r.g.body_of(yi).is_none(), "前提：乙走了");
    let yi = r.join("乙", 2);
    r.fresh(yi, "乙再进来以后");
    r.close();
}

// vanilla-extra-shields / 物品冷却（正文：冷却不存档；世界关闭再打开，房主和来客都在冷却）
#[test]
fn 重新打开世界不在冷却() {
    let mut r = Saved::open(TempDir::new());
    let yi = r.join("乙", 2);
    r.cool(PLAYER);
    r.cool(yi);
    let mut r = Saved::open(r.close());
    r.fresh(PLAYER, "再打开以后，甲");
    let yi = r.join("乙", 2);
    r.fresh(yi, "再打开以后，乙");
    r.close();
}
