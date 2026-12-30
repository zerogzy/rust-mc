//! 场景测试：局域网来客进房主的世界，服务端这一半（openspec 变更 lan-guests，`specs/open-to-lan/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 世界是真的超平坦存档，内嵌服务端和 `Lan` 是真的，来客走真的 QUIC。只用回环地址，端口由系统分配；广播发到测试自己绑的
//! 回环端口。一刻的次序照单人客户端（[`Rig::step`]）。挖和放、离得很远、开着菜单、等地形在
//! `crates/client/src/scenario_lan_guests.rs`。

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use game::{Game, NoHost};
use glam::DVec3;
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chat::{ClientboundSystemChat, ServerboundChatCommand};
use protocol::game::chunk::{ClientboundChunkBatchFinished, ClientboundLevelChanges, ClientboundLevelChunk, ServerboundChunkBatchReceived};
use protocol::game::entity::ClientboundAddEntity;
use protocol::game::login::ClientboundLogin;
use protocol::game::level::ClientboundLevelEvent;
use protocol::game::misc::ClientboundBlockDestruction;
use protocol::game::player::{ClientboundPlayerPosition, PlayerActionAction, ServerboundAcceptTeleportation, ServerboundPlayerAction};
use protocol::game::types::Direction;
use protocol::{ClientConnection, ClientEvent, ClientOptions, Component, GameProfile, HANDSHAKE_VERSION, Protocols, Received};
use server::sync::entity::{Class, wire};
use server::world::StoreEdit;
use server::world::save::{self, Save};
use server::world::session::{self, Config, Create, Place};
use server::{Lan, LanOptions, Server, WorldSetup};
use sim::Blocks;
use sim::commands::Me;
use sim::gamerules::{Difficulty, Rule};
use sim::item::Stack;
use sim::mob::PLAYER;
use sim::player::{GameMode, Keys};
use world::chunks::Center;
use world::wire::View;
use super::dedicated_world::{turned, walk};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(60);
/// 房主、来客的名字。
const OWNER: &str = "Player";
const GUEST: &str = "Guest";
const HOME: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
/// 房主加载多远，来客最多看多远（`client/src/main.rs` 的 `guest_view`：小一圈）。
const LOADED: i32 = 4;
const SEEN: i32 = LOADED - 1;

/// 来客用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

fn nap() {
    std::thread::sleep(Duration::from_millis(1));
}

fn column(p: DVec3) -> (i32, i32) {
    ((p.x.floor() as i32) >> 4, (p.z.floor() as i32) >> 4)
}

// ---------------------------------------------------------------- 临时目录

/// 放存档的目录，丢掉时删掉（断言失败也算）。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-lan-guests-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("建不了临时目录");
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

// ---------------------------------------------------------------- 来客

struct Guest {
    inner: ClientConnection,
    /// 断开的原因。
    reason: Option<Component>,
    /// 进游戏以后收到的包。
    packets: Vec<Received>,
    /// 自己在哪；照做过传送才知道。
    pos: Option<DVec3>,
    /// 要走到哪，每刻走一小步。
    goal: Option<DVec3>,
    /// 朝着哪、照做过的最后一次传送、报到第几个。
    rot: [f32; 2],
    teleport: i32,
    seq: i32,
}

impl Guest {
    fn connect(port: u16) -> Guest {
        let address = Address { scheme: Scheme::Quic, host: HOME.to_string(), port, path: "".into() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        config.quic_timeout = LONG;
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        // 比客户端自己的时限多留一点，让它先报出原因
        let connection = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果").unwrap_or_else(|e| panic!("来客连不上：{e}"));
        let mut options = ClientOptions::new(GUEST);
        options.timeouts.read = Duration::from_secs(600);
        options.information.view_distance = SEEN as u8;
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), options);
        Guest { inner, reason: None, packets: Vec::new(), pos: None, goal: None, rot: [0.0; 2], teleport: 0, seq: 0 }
    }

    /// 收包、回执，像真的客户端那样报自己走到哪了。
    fn step(&mut self) {
        self.inner.tick(&mut ());
        let reason = &mut self.reason;
        let mut got: Vec<Received> = Vec::new();
        self.inner.process(&mut got, |got: &mut Vec<Received>, e| match e {
            ClientEvent::Packet(p) => got.push(p),
            ClientEvent::Bundle(all) => got.extend(all),
            ClientEvent::Disconnected { reason: r, .. } => *reason = Some(r),
            ClientEvent::Joined { .. } | ClientEvent::Reconfiguring => {}
        });
        for p in &got {
            if let Some(t) = p.get::<ClientboundPlayerPosition>() {
                let [x, y, z] = t.change.position;
                self.pos = Some(DVec3::new(x, y, z));
                self.rot = turned(self.rot, t);
                self.teleport = t.id;
                let [y_rot, x_rot] = self.rot;
                let _ = self.inner.send(ServerboundAcceptTeleportation { id: t.id, x, y, z, y_rot, x_rot });
            } else if p.get::<ClientboundChunkBatchFinished>().is_some() {
                // 每批都要回话，不然服务器只发一批就停下等
                let _ = self.inner.send(ServerboundChunkBatchReceived { desired_chunks_per_tick: 64.0 });
            }
        }
        self.packets.append(&mut got);
        if let (Some(p), Some(goal)) = (&mut self.pos, self.goal) {
            *p += (goal - *p).clamp_length_max(0.2);
            self.seq += 1;
            let _ = self.inner.send(walk(self.teleport, self.seq, *p, self.rot, true));
        }
    }

    /// 发一条命令，不带 `/`。
    fn command(&self, line: &str) {
        self.inner.send(ServerboundChatCommand { command: line.into() }).unwrap_or_else(|e| panic!("命令发不出去：{e:?}"));
    }

    fn login(&self) -> Option<&ClientboundLogin> {
        self.packets.iter().find_map(|p| p.get())
    }

    /// 收到过这一列。
    fn got_column(&self, (x, z): (i32, i32)) -> bool {
        self.packets.iter().filter_map(|p| p.get::<ClientboundLevelChunk>()).any(|c| (c.x, c.z) == (x, z))
    }
}

/// 收到过编号是 `id` 的玩家进视野。
fn sees(list: &[Received], id: u32) -> bool {
    list.iter().filter_map(|p| p.get::<ClientboundAddEntity>()).any(|e| e.id == wire(Class::Player, id))
}

/// 聊天栏里收到过键是 `key` 的话。
fn told(list: &[Received], key: &str) -> bool {
    list.iter().filter_map(|p| p.get::<ClientboundSystemChat>()).any(|m| m.content.key() == Some(key))
}

fn said(list: &[Received]) -> Vec<String> {
    list.iter().filter_map(|p| p.get::<ClientboundSystemChat>()).map(|m| m.content.to_string()).collect()
}

// ---------------------------------------------------------------- 房主的世界

struct Rig {
    g: Game,
    w: StoreEdit,
    s: Server,
    local: ClientConnection,
    /// 房主收到的包。
    heard: Vec<Received>,
    save: Option<Save>,
    /// 广播发到这里，不看。
    _ears: UdpSocket,
    /// 最后丢：存档写完才能删。
    _dir: TempDir,
}

impl Rig {
    /// 新建的超平坦世界，房主站在出生点，能开放、还没开放。世界的默认模式是 `mode`。
    fn new(mode: GameMode) -> Rig {
        let dir = TempDir::new();
        let WorldSetup { hooks, pools, .. } = WorldSetup::plain();
        let cfg = Config { dir: Some(dir.0.join("World")), jar: None, extra_packs: &[], hooks, debug: None };
        let new = Create { name: "World".into(), seed: 42, mode, allow_commands: true, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None };
        let loaded = save::open(&dir.0, "World").unwrap_or_else(|e| panic!("打不开存档：{e}"));
        let prepared = session::prepare(&cfg, Some(loaded), &new, "World").unwrap_or_else(|e| panic!("建不了世界：{e}"));
        let mut w = StoreEdit::new(prepared.terrain.clone(), LOADED, pools);
        let mut g = Game::new(DVec3::new(0.5, 150.0, 0.5), mode);
        let save = prepared.restore(&cfg, Place::Last, Some(6000.0), &mut w.store, &mut g).save;
        session::fire_load(&mut g, &mut w);
        (g.time.speed, g.time.paused) = (1.0, false);
        // 和场景无关的生物、作物不来搅和
        g.lv.difficulty = Difficulty::Peaceful;
        assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0) && g.lv.game_rules.set(Rule::RANDOM_TICK_SPEED, 0));

        let owner = GameProfile::offline(OWNER);
        g.set_me(Me::new(OWNER, owner.id.0));
        let (mut s, local) = Server::embedded(owner.clone()).expect("内嵌的服务端应建得起来");
        let ears = UdpSocket::bind((HOME, 0)).unwrap();
        let mut options = LanOptions::new(owner, "World".into());
        (options.ip, options.announce) = (HOME, ears.local_addr().unwrap());
        let lan = Lan::new(options);
        g.lan.host = Some(Box::new(lan.clone()));
        s.lan = Some(lan);
        let mut r = Rig { g, w, s, local, heard: Vec::new(), save, _ears: ears, _dir: dir };
        // 先加载好再走第一刻，之后走几刻就是几刻
        let end = Instant::now() + LONG;
        loop {
            r.stream();
            let (n, w) = (LOADED * 16, &r.w);
            let all = (-n..=n).step_by(16).all(|x| (-n..=n).step_by(16).all(|z| w.column_loaded(x, z)));
            if all && r.w.lit() && r.g.ready(&r.w) {
                break r;
            }
            assert!(Instant::now() < end, "出生点一直没加载好");
            nap();
        }
    }

    fn publish(&mut self) -> u16 {
        self.g.publish(0).expect("应能开放")
    }

    /// 围着每个人加载。
    fn stream(&mut self) {
        let still = |col| Center { col, speed: (0.0, 0.0) };
        let mut centers = vec![still(column(self.g.player.pos))];
        centers.extend(self.s.guest_views(&self.g, SEEN).iter().map(|v| still(v.1.center)));
        self.w.update(&centers);
    }

    /// 房主的一刻，次序照单人客户端。
    fn tick(&mut self) {
        self.s.admit(&mut self.g, self.save.as_mut(), &mut self.w, SEEN);
        // 房主脚下的地形没到时，有来客才走刻
        if self.g.ready(&self.w) || self.s.has_guests() {
            self.s.receive_embedded(&mut self.g);
            self.s.requests_embedded(&mut self.g, &mut self.w);
            let mut t = self.g.tick(&mut self.w, &mut NoHost::default());
            self.s.chat(&mut self.g);
            let w = &self.w;
            self.s.effects(&mut self.g, Some(&mut t), w);
            self.s.send(&mut self.g);
            self.s.send_positions(&mut self.g);
        }
        self.stream();
        let guests = self.s.guest_views(&self.g, SEEN);
        let mine = match guests.is_empty() {
            // 半径 0 = 加载着的全给
            true => View { center: (0, 0), radius: 0 },
            false => View { center: column(self.g.player.pos), radius: LOADED + 2 },
        };
        self.s.send_chunks(&mut self.w.store, |p| match p.connection.is_memory_connection() {
            true => Some(mine),
            false => guests.iter().find(|v| Some(v.0) == p.id).map(|v| v.1),
        });
        self.local.tick(&mut ());
        self.local.process(&mut self.heard, |heard: &mut Vec<Received>, e| match e {
            ClientEvent::Disconnected { reason, .. } => panic!("房主断开了：{reason}"),
            ClientEvent::Packet(p) => heard.push(p),
            ClientEvent::Bundle(all) => heard.extend(all),
            _ => {}
        });
    }

    /// 两边轮流推进，直到条件成立。
    #[track_caller]
    fn wait(&mut self, c: &mut Guest, what: &str, mut done: impl FnMut(&mut Rig, &Guest) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            self.tick();
            c.step();
            if done(self, c) {
                return;
            }
            let ids = self.g.ids();
            assert!(Instant::now() < end, "等不到：{what}\n来客断开的原因：{:?}，听到的：{:?}\n世界里的人：{ids:?}，房主听到的：{:?}", c.reason, said(&c.packets), said(&self.heard));
            nap();
        }
    }

    /// 来客连上来，等他知道自己在哪、手里有脚下的区块。
    #[track_caller]
    fn join(&mut self, port: u16) -> Guest {
        let mut c = Guest::connect(port);
        self.wait(&mut c, "来客进到世界里，收到脚下的区块", |_, c| {
            assert_eq!(c.reason, None, "没进世界就断开了");
            c.login().is_some() && c.pos.is_some_and(|p| c.got_column(column(p)))
        });
        c
    }

    /// 来客自己离开，等他从世界里消失。
    #[track_caller]
    fn leave(&mut self, mut c: Guest) {
        c.inner.disconnect(Component::translatable("multiplayer.disconnect.generic"));
        self.wait(&mut c, "来客从世界里消失", |r, _| r.g.ids() == [PLAYER] && r.s.players.len() == 1);
        assert!(!self.s.has_guests());
    }

    /// 来客在世界里的编号。
    #[track_caller]
    fn guest(&mut self) -> u32 {
        let id = self.g.ids().into_iter().find(|&id| self.g.name_of(id) == GUEST);
        id.unwrap_or_else(|| panic!("来客不在世界里"))
    }

    /// 换到来客身上看一眼、做点什么。
    #[track_caller]
    fn on_guest<R>(&mut self, f: impl FnOnce(&mut Game) -> R) -> R {
        let id = self.guest();
        self.g.as_player(id, f).expect("在场")
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.g.unpublish();
        // 等后台写完，不然删不掉目录
        if let Some(mut s) = self.save.take() {
            s.finish();
        }
    }
}

// ---------------------------------------------------------------- 来客进房主的世界

// open-to-lan / 来客进房主的世界 / 进来
#[test]
fn 进来() {
    let mut r = Rig::new(GameMode::Creative);
    r.g.lv.flat = true;
    let port = r.publish();
    // 收到 `login` 和脚下的区块在 `join` 里等
    let mut c = r.join(port);
    assert!(c.login().unwrap().common_player_spawn_info.is_flat, "`login` 里说世界是超平坦");
    assert_eq!(r.g.ids().len(), 2, "世界里两个人");
    let id = r.guest();
    assert_ne!(id, PLAYER, "来客是另一个人，不是房主");
    let login = c.login().unwrap();
    assert_eq!((login.player_id, login.chunk_radius), (id as i32, SEEN), "`login` 里是他自己的编号、最多看多远");
    assert_eq!(c.packets.iter().filter(|p| p.get::<ClientboundLogin>().is_some()).count(), 1);

    r.wait(&mut c, "房主和来客互相看得见", |r, c| sees(&r.heard, id) && sees(&c.packets, PLAYER));
    assert!(told(&r.heard, "multiplayer.player.joined"), "房主听到有人进来：{:?}", said(&r.heard));
    r.wait(&mut c, "来客落在超平坦的地面上，两边说的一样", |r, c| {
        let there = r.g.body_of(id).unwrap().pos;
        there.y == -60.0 && c.pos.is_some_and(|p| p.distance(there) < 1e-6)
    });
}

// open-to-lan / 来客进房主的世界 / 再来
#[test]
fn 再来() {
    let mut r = Rig::new(GameMode::Creative);
    let port = r.publish();
    let mut c = r.join(port);
    let (sword, stones) = (Stack::named("diamond_sword", 1), Stack::named("stone", 17));
    assert!(sword.is_some() && stones.is_some(), "前提：物品表里有");
    r.on_guest(|g| (g.inv.items[3], g.inv.offhand) = (sword.clone(), stones.clone()));

    let start = c.pos.unwrap();
    let goal = start + DVec3::new(4.0, 0.0, 3.0);
    c.goal = Some(goal);
    r.wait(&mut c, "来客走开几步", |r, _| r.on_guest(|g| g.player.pos).distance(goal) < 1e-6);
    let id = r.guest();
    let left = r.g.body_of(id).unwrap().pos;
    let host = r.g.player.pos;
    r.leave(c);
    assert!(told(&r.heard, "multiplayer.player.left"), "房主听到他走了：{:?}", said(&r.heard));

    let c = r.join(port);
    assert!(c.pos.unwrap().distance(left) < 1e-6, "离开时在 {left}，再进来时告诉他在 {:?}", c.pos);
    let (pos, items, offhand) = r.on_guest(|g| (g.player.pos, g.inv.items.clone(), g.inv.offhand.clone()));
    assert!(pos.distance(left) < 1e-6, "离开时在 {left}，再进来在 {pos}");
    assert_eq!((items[3].clone(), offhand), (sword, stones), "背包和离开时一样");
    assert_eq!(items.iter().flatten().count(), 1, "没有多出东西");
    // 出生时可能挨着，会互相挤一点
    assert!(r.g.player.pos.distance(host) < 1.0, "房主从 {host} 被挪到了 {}", r.g.player.pos);
    assert!(r.g.inv.items[3].is_none(), "来客的东西没有到房主手里");
}

// net-effects / 别人挖的裂纹 / 看别人挖：来客挖，房主看见
#[test]
fn 来客挖方块房主看见裂纹() {
    let mut r = Rig::new(GameMode::Survival);
    let port = r.publish();
    let mut c = r.join(port);
    let id = wire(Class::Player, r.guest());
    let pos = (c.pos.unwrap() - DVec3::Y).floor().as_ivec3().to_array();
    c.inner.send(ServerboundPlayerAction { action: PlayerActionAction::StartDestroyBlock, pos, direction: Direction::Up, sequence: 1 }).unwrap_or_else(|e| panic!("发不出去：{e:?}"));
    r.wait(&mut c, "房主收到来客挖的裂纹和碎屑", |r, _| {
        let crack = r.heard.iter().filter_map(|p| p.get::<ClientboundBlockDestruction>()).any(|p| (p.id, p.pos) == (id, pos) && p.progress < 10);
        crack && r.heard.iter().filter_map(|p| p.get::<ClientboundLevelEvent>()).any(|p| p.ty == 2020 && p.pos == pos)
    });
    assert!(c.packets.iter().all(|p| p.get::<ClientboundBlockDestruction>().is_none()), "自己的裂纹不发给自己");
}

/// 走 `n` 刻，每刻记下房主的样子和收到了哪些包。整列到得早晚看后台线程，不记。
fn trace(r: &mut Rig, n: usize) -> Vec<String> {
    r.heard.clear();
    (0..n)
        .map(|_| {
            r.tick();
            let got: Vec<String> = std::mem::take(&mut r.heard).iter().filter(|p| p.get::<ClientboundLevelChanges>().is_none()).map(|p| format!("{p:?}")).collect();
            let (g, p) = (&r.g, &r.g.player);
            format!("第 {} 刻，世界 {}，时刻 {}，在 {} 速度 {}，{:?}，收到 {got:?}", g.ticks, g.lv.time, g.time.now(), p.pos, p.delta, p.mode)
        })
        .collect()
}

// open-to-lan / 来客进房主的世界 / 没有来客
#[test]
fn 没有来客() {
    let run = |publish: bool| {
        let mut r = Rig::new(GameMode::Creative);
        if publish {
            r.publish();
        }
        assert_eq!(r.g.lan.port().is_some(), publish, "前提");
        // 走动、跳：房主自己的一刻有事做
        r.g.hands_on.keys = Keys { forward: true, jump: true, ..Default::default() };
        let from = r.g.player.pos;
        let out = trace(&mut r, 60);
        assert!(r.g.player.pos.distance(from) > 2.0, "前提：走开了");
        assert_eq!(r.g.ticks, 60, "一次正好一刻");
        assert!(!r.s.has_guests() && r.s.guest_views(&r.g, SEEN).is_empty() && !r.g.waits);
        out
    };
    let (closed, opened) = (run(false), run(true));
    assert!(closed.iter().any(|l| !l.ends_with("收到 []")), "前提：这些刻里发过包");
    for (a, b) in closed.iter().zip(&opened) {
        assert_eq!(a, b, "左边没有开放，右边开放了、没有人来");
    }
}

// ---------------------------------------------------------------- 来客的命令和模式

// open-to-lan / 来客的命令和模式 / 关着
#[test]
fn 命令权限关着() {
    let mut r = Rig::new(GameMode::Creative);
    let port = r.publish();
    assert!(!r.g.lan.guest_commands, "前提：默认关着");
    assert!(r.g.allow_commands, "前提：房主有权限，按房主执行就会成功");
    let mut c = r.join(port);
    let before = r.g.time.now();
    // 一天的 1000 是 `day`，现在离它很远
    assert!(before > 5000.0, "前提：现在是 {before}");
    let ticks = r.g.ticks;
    c.command("time set day");
    r.wait(&mut c, "来客看到「未知或不完整的命令」", |_, c| told(&c.packets, "command.unknown.command"));
    // 时刻一刻走 1
    let walked = (r.g.ticks - ticks) as f64;
    assert!((r.g.time.now() - before - walked).abs() < 1.5, "命令执行了：从 {before} 走了 {walked} 刻，现在是 {}", r.g.time.now());
    assert_eq!(c.reason, None);
    assert!(!told(&r.heard, "command.unknown.command"), "只告诉来客自己");
}

// open-to-lan / 来客的命令和模式 / 打开以后
// 关掉当场收回权限，「强制来客用默认模式」开着，所以换回默认模式（同一条需求的说明）
#[test]
fn 打开命令权限以后() {
    let mut r = Rig::new(GameMode::Survival);
    let port = r.publish();
    let mut c = r.join(port);
    assert_eq!((r.g.player.mode, r.on_guest(|g| g.player.mode)), (GameMode::Survival, GameMode::Survival), "前提：都是生存");
    c.command("gamemode creative");
    r.wait(&mut c, "前提：没打开时不执行", |_, c| told(&c.packets, "command.unknown.command"));
    assert_eq!(r.on_guest(|g| g.player.mode), GameMode::Survival);

    r.g.set_guest_commands(true);
    c.command("gamemode creative");
    r.wait(&mut c, "来客变成创造", |r, _| r.on_guest(|g| g.player.mode) == GameMode::Creative);
    assert_eq!(r.g.player.mode, GameMode::Survival, "房主的模式不变");

    assert!(r.g.lan.force_mode, "前提：强制用默认模式开着");
    r.g.set_guest_commands(false);
    r.wait(&mut c, "关掉以后来客回到默认模式", |r, _| r.on_guest(|g| g.player.mode) == GameMode::Survival);
    c.packets.clear();
    c.command("gamemode creative");
    r.wait(&mut c, "又不执行了", |_, c| told(&c.packets, "command.unknown.command"));
    assert_eq!(r.on_guest(|g| g.player.mode), GameMode::Survival);
}

// open-to-lan / 来客的命令和模式 / 踢人
#[test]
fn 踢人() {
    let mut r = Rig::new(GameMode::Creative);
    let port = r.publish();
    let mut c = r.join(port);
    r.local.send(ServerboundChatCommand { command: format!("kick {GUEST} too noisy") }).expect("命令发不出去");
    r.wait(&mut c, "来客断开，从世界里消失", |r, c| c.reason.is_some() && r.g.ids() == [PLAYER] && r.s.players.len() == 1);
    assert_eq!(c.reason.as_ref().unwrap().to_string(), "too noisy", "带着原因断开");

    r.heard.clear();
    r.local.send(ServerboundChatCommand { command: format!("kick {OWNER}") }).expect("命令发不出去");
    // 房主断开的话 `tick` 里就失败了
    for _ in 0..20 {
        r.tick();
    }
    assert!(told(&r.heard, "commands.kick.owner.failed"), "踢自己要报错：{:?}", said(&r.heard));
    assert_eq!((r.g.ids(), r.s.players.len()), (vec![PLAYER], 1), "房主还在");
    assert!(r.g.lan.port().is_some(), "还开放着");
}
