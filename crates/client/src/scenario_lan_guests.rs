//! 场景测试：局域网来客进房主的世界，客户端这一半（openspec 变更 lan-guests，`specs/open-to-lan/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! `App` 要窗口，这里照它一帧里的次序自己走（[`Rig::frame`]，正好一刻）：房主是真的 `Controller` 和 `Streamer`，
//! 来客是真的 QUIC 连接加副本。超平坦，不读本机文件；只用回环地址，端口由系统分配，广播发到测试自己绑的回环端口。
//! 进来、再来、命令、踢人在 `crates/server/tests/scenario/lan_guests.rs`。

use std::collections::{BTreeSet, HashSet};
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::block::{ServerboundSignUpdate, SignTextSlot};
use protocol::game::player::{PlayerActionAction, ServerboundPlayerAction, ServerboundUseItemOn};
use protocol::game::types::{BlockHitResult, Direction, InteractionHand};
use protocol::{ClientConnection, ClientOptions, Component, GameProfile, HANDSHAKE_VERSION, Protocols};
use server::LanOptions;
use server::world::recipe::{Here, Recipe};
use sim::Blocks;
use sim::item::Stack;
use sim::mob::PLAYER;
use sim::player::{GameMode, Keys, Player};
use sim::uses::Menu;
use world::chunks::{Center, Columns};
use world::generator::{ChunkGenerator, DimensionType, LevelStem};
use world::lod::LodStreamer;
use world::stream::Streamer;
use world::terrain_gen::{Ground, Terrain};
use world::wire::View;
use world::{AIR, BlockId, Column, Identifier, STONE};

use crate::camera::Controller;
use crate::interact::EditWorld;
use crate::replica::inventory::Screen;
use crate::replica::{Replica, deliver};
use crate::scenario_chunk_sync::{Col, Meshes, POOLS, STILL, WAIT, collect, id, nap};
use crate::{WorldEdit, WorldView, guest_view};

/// 房主画多远（列）。
const DRAW: i32 = 4;
/// 房主、来客一开始站的地方。隔开几格，不互相挤。
const HOST: DVec3 = DVec3::new(0.5, 64.0, 0.5);
const NEAR: DVec3 = DVec3::new(4.5, 64.0, 0.5);
/// 离房主一千格的地方，和它在哪一列。
const FAR: DVec3 = DVec3::new(1000.5, 64.0, 0.5);
const FAR_COL: Col = (62, 0);
/// 房主的世界的种子，会发给来客（openspec 变更 gen-handshake）。
const SEED: i64 = 77;

/// 来客用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

// ---------------------------------------------------------------- 来客

struct Guest {
    connection: ClientConnection,
    replica: Replica,
    me: Player,
    /// 要走到哪，每刻走一小步。
    goal: Option<DVec3>,
}

impl Guest {
    fn connect(port: u16) -> Guest {
        Guest::connect_as(port, ClientOptions::new("Guest"))
    }

    fn connect_as(port: u16, mut options: ClientOptions) -> Guest {
        let address = Address { scheme: Scheme::Quic, host: "127.0.0.1".into(), port, path: "".into() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        config.quic_timeout = WAIT;
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        // 比客户端自己的时限多留一点，让它先报出原因
        let connection = pending.wait_timeout(WAIT + Duration::from_secs(5)).expect("连接一直没有结果").unwrap_or_else(|e| panic!("来客连不上：{e}"));
        options.timeouts.read = Duration::from_secs(600);
        // 要得比房主给的多，照房主给的
        options.information.view_distance = 12;
        let connection = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), options);
        assert!(!connection.handle().is_memory_connection(), "前提：来客走网络");
        let mut replica = Replica::default();
        // 和房主的一样，不读这台机器上装着的
        replica.generator.here = Some(Here::default());
        Guest { connection, replica, me: Player::new(DVec3::ZERO, GameMode::Creative), goal: None }
    }

    /// 客户端的一刻：收包进副本，照做传送，报自己走到哪了。
    fn step(&mut self) {
        self.replica.tick();
        deliver(&mut self.connection, &mut self.replica);
        self.replica.entities.settle(true);
        self.replica.chunk.out.clear();
        assert!(self.replica.chunk.fault.is_none(), "来客收到的区块不对：{:?}", self.replica.chunk.fault);
        for accept in self.replica.position.place(&mut self.me) {
            let _ = self.connection.send(accept);
        }
        if !self.replica.position.placed {
            return;
        }
        if let Some(goal) = self.goal {
            self.me.pos += (goal - self.me.pos).clamp_length_max(0.2);
        }
        self.me.on_ground = self.me.pos.y == 64.0;
        if let Some(walk) = self.replica.position.walk(&self.me, Keys::default()) {
            let _ = self.connection.send(walk);
        }
    }

    fn send<T: std::any::Any + Send + Sync>(&self, packet: T) {
        self.connection.send(packet).unwrap_or_else(|e| panic!("来客的包发不出去：{e}"));
    }

    /// 手里的副本这一格是什么；没有那一列是 None。
    fn block(&self, [x, y, z]: [i32; 3]) -> Option<BlockId> {
        Some(Columns::column(&self.replica.chunk, x >> 4, z >> 4)?.get((x & 15) as usize, y, (z & 15) as usize))
    }

    fn columns(&self) -> BTreeSet<Col> {
        self.replica.chunk.columns().collect()
    }

    /// 对着 `pos` 朝 `face` 的一面按使用键，点在 `point`。
    fn use_on(&self, pos: [i32; 3], face: Direction, point: [f64; 3], sequence: i32) {
        let hit_result = BlockHitResult { block_pos: pos, direction: face, location: point, inside: false, world_border_hit: false };
        self.send(ServerboundUseItemOn { hand: InteractionHand::MainHand, hit_result, sequence });
    }
}

// ---------------------------------------------------------------- 房主

struct Rig {
    c: Controller,
    st: Streamer,
    lod: LodStreamer,
    fx: crate::fx::Fx,
    /// 渲染端手里的网格。
    drawn: Meshes,
    /// 强制加载的列（游戏里是 `forceload`、区块加载器）。
    forced: HashSet<Col>,
    /// 来客和他的编号；还没来、走了是 None。
    guest: Option<(Guest, u32)>,
    /// 走过几帧。
    frames: u64,
    /// 广播发到这里，不看。
    _ears: UdpSocket,
}

impl Rig {
    /// 创造的世界，对局域网开放着，来客站在 [`NEAR`]。
    #[track_caller]
    fn new(terrain: Terrain) -> Rig {
        let mut r = Rig::closed(terrain, GameProfile::offline(sim::hooks::command::PLAYER_NAME), None);
        let port = r.c.game.publish(0).expect("应能开放");
        r.guest = Some((Guest::connect(port), PLAYER));
        r.wait("来客进到世界里", |r| r.c.game.ids().len() == 2 && r.guest().replica.position.placed);
        let id = r.c.game.ids()[1];
        assert_ne!(id, PLAYER);
        r.guest.as_mut().unwrap().1 = id;
        r.put(NEAR);
        r.wait("来客站到房主旁边", |r| r.there().distance(NEAR) < 1e-3 && r.guest().me.pos.distance(NEAR) < 1e-3 && r.guest().block([4, 63, 0]).is_some());
        r
    }

    /// 同上，还没有开放，也没有来客。
    #[track_caller]
    fn closed(terrain: Terrain, owner: GameProfile, verifier: Option<Arc<dyn protocol::SessionVerifier>>) -> Rig {
        let mut st = Streamer::new(Arc::new(terrain), DRAW, POOLS.clone());
        st.wired = true;
        let lod = LodStreamer::new(Arc::new(Terrain::flat()), ((DRAW - 1) * 16) as f32, 0, POOLS.clone());
        let mut c = Controller::new(HOST, GameMode::Creative);
        c.game.lv.default_mode = GameMode::Creative;
        c.game.lv.difficulty = sim::gamerules::Difficulty::Peaceful;
        // 不让动物挡着要放的格子
        assert!(c.game.lv.game_rules.set(sim::gamerules::Rule::SPAWN_MOBS, 0));
        (c.game.time.speed, c.game.time.paused) = (1.0, false);
        c.game.place(HOST, 0.0, 0.0);
        let ears = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        c.set_me(owner.clone()).expect("应能换成房主的角色");
        let mut options = LanOptions::new(owner, "World".into());
        options.verifier = verifier;
        (options.ip, options.announce) = (Ipv4Addr::LOCALHOST.into(), ears.local_addr().unwrap());
        c.set_lan(options, Recipe::new(SEED, st.terrain(), Here::default()));
        let fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        let mut r = Rig { c, st, lod, fx, drawn: Meshes::default(), forced: HashSet::new(), guest: None, frames: 0, _ears: ears };
        r.wait("房主的世界加载好、开始走刻", |r| r.c.game.ticks > 0);
        assert!(r.c.game.lan.port().is_none() && r.st.near().is_none(), "前提：还没有开放");
        r
    }

    #[track_caller]
    fn guest(&self) -> &Guest {
        &self.guest.as_ref().expect("来客在").0
    }

    #[track_caller]
    fn guest_mut(&mut self) -> &mut Guest {
        &mut self.guest.as_mut().expect("来客在").0
    }

    /// 房主的世界里来客在哪。
    #[track_caller]
    fn there(&self) -> DVec3 {
        let id = self.guest.as_ref().expect("来客在").1;
        self.c.game.body_of(id).expect("来客不在房主的世界里").pos
    }

    /// 把来客传送过去。到没到由调用方等。
    fn put(&mut self, at: DVec3) {
        let id = self.guest.as_ref().expect("来客在").1;
        self.c.game.as_player(id, |g| g.teleport(at.x, Some(at.y), at.z)).expect("来客在");
    }

    /// `App::deliver_chunks`。
    fn deliver(&mut self) {
        let c = &mut self.c;
        self.st.light_others();
        c.local.look(&c.game, self.st.near(), guest_view(&self.st));
        let changes = c.local.chunks(&mut self.st.store, &mut c.replica);
        c.local.block_entities(&c.game, &self.st.store, &mut c.replica);
        self.st.receive(changes);
        assert!(self.c.replica.chunk.fault.is_none(), "{:?}", self.c.replica.chunk.fault);
    }

    /// 房主的一帧，正好一刻，次序照 `App`；来客跟着走一刻。
    fn frame(&mut self) {
        self.frames += 1;
        let view = guest_view(&self.st);
        self.c.admit(None, &mut WorldEdit(&mut self.st, &self.lod), view);
        self.c.frame(0.05, &mut WorldEdit(&mut self.st, &self.lod), &mut self.fx);
        self.deliver();
        // `App::pump_world`
        let col = self.c.column();
        self.st.set_forced(self.forced.clone());
        self.st.others = self.c.local.server.guest_views(&self.c.game, view).iter().map(|g| Center { col: g.1.center, speed: STILL }).collect();
        self.st.update_data(col, STILL);
        self.deliver();
        self.st.update_view(col, STILL);
        collect(&mut self.st.mesh, &mut self.drawn);
        assert_eq!(self.c.replica.lost, None, "房主断开了");
        if let Some((g, _)) = &mut self.guest {
            g.step();
            assert_eq!(g.replica.lost, None, "来客断开了");
        }
    }

    #[track_caller]
    fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Rig) -> bool) {
        let end = Instant::now() + WAIT;
        loop {
            self.frame();
            if done(self) {
                return;
            }
            let guest = self.guest.as_ref().map(|(g, id)| (g.me.pos, self.c.game.body_of(*id).map(|p| p.pos), g.replica.position.placed, g.columns().len()));
            assert!(
                Instant::now() < end,
                "等不到：{what}\n房主在 {}，手里 {} 列，世界里的人 {:?}\n来客（自己以为在哪、房主那边在哪、放好没有、几列）：{guest:?}",
                self.c.game.player.pos,
                self.c.replica.chunk.columns().count(),
                self.c.game.ids()
            );
            nap();
        }
    }

    /// 房主手里的列。
    fn mine(&self) -> BTreeSet<Col> {
        self.c.replica.chunk.columns().collect()
    }

    /// 世界里加载着的列。
    fn loaded(&self) -> BTreeSet<Col> {
        self.st.store.columns().map(|(c, _)| c).collect()
    }

    /// 世界里、房主的画面、来客手里，这一格都是 `want`。
    fn all_see(&self, p: [i32; 3], want: BlockId) -> bool {
        self.st.block(p[0], p[1], p[2]) == Some(want) && WorldView(&self.st).block(p[0], p[1], p[2]) == want && self.guest().block(p) == Some(want)
    }

    /// 房主放一格。
    fn set(&mut self, p: [i32; 3], to: BlockId) {
        assert!(WorldEdit(&mut self.st, &self.lod).apply(&[(p, to)]), "前提：真的改了");
    }

    /// 来客已经在 [`FAR`]，拿到了周围的列，脚边有一支火把、照亮了。房主还在 [`HOST`]。
    /// 从传送起每一帧房主手里都没有来客那边的列。返回火把在哪。
    #[track_caller]
    fn part(&mut self) -> [i32; 3] {
        self.put(FAR);
        let view = guest_view(&self.st);
        let square = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| (FAR_COL.0 + x, FAR_COL.1 + z)));
        self.wait("来客到了远处，有了周围的列，原来的都忘掉", |r| {
            assert!(r.mine().iter().all(|c| c.0 < 30), "房主收到了来客那边的列：{:?}", r.mine());
            let has = r.guest().columns();
            r.guest().me.pos.distance(FAR) < 1e-3 && square(view - 1).all(|c| has.contains(&c)) && has.iter().all(|c| c.0 > 30)
        });
        let torch = [1002, 64, 2];
        self.set(torch, id("torch"));
        self.wait("火把送到了来客手里，照亮了", |r| {
            assert!(r.mine().iter().all(|c| c.0 < 30), "房主收到了来客那边的列：{:?}", r.mine());
            r.guest().block(torch) == Some(id("torch")) && r.st.lights.light_at(torch[0], torch[1], torch[2]).1 == 14
        });
        assert!(self.c.game.player.pos.distance(HOST) < 0.01, "前提：房主没动，在 {}", self.c.game.player.pos);
        torch
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        // 断开来客，放掉端口
        self.c.game.unpublish();
    }
}

// ---------------------------------------------------------------- 房主用启动器传来的账号

// account-auth / 用传来的账号联机 / 对局域网开放
#[test]
fn 房主有账号时来客也要有() {
    use account::fake::{FakeProfile, FakeServer};
    let (alice, bob) = (protocol::Uuid(0xA11CE), protocol::Uuid(0xB0B));
    let fake = FakeServer::start();
    let user = |mail: &str, id, name: &str| {
        fake.add_user(mail, "right-password", vec![FakeProfile::new(id, name)]);
        let api = account::Api::at_root(&fake.root()).unwrap();
        let token = api.authenticate(mail, &account::Secret::new("right-password"), None).expect("启动器登录").access_token;
        crate::user::LaunchUser { name: name.into(), id, account: Some((fake.root(), token)) }.start()
    };
    let mut host = user("alice@example.test", alice, "Alice");
    let bobs = user("bob@example.test", bob, "Bob");

    let mut r = Rig::closed(Terrain::flat(), host.game_profile(), crate::user::verifier(&host));
    let port = r.c.game.publish(0).expect("应能开放");

    // 没有账号的：连得上，过不了验证
    let mut stranger = Guest::connect(port);
    let end = Instant::now() + WAIT;
    while stranger.replica.lost.is_none() {
        r.frame();
        stranger.step();
        assert!(Instant::now() < end, "没有账号的一直没被拒绝");
        nap();
    }
    assert_eq!(r.c.game.ids().len(), 1, "没有账号的进来了");

    let mut options = ClientOptions::new("Bob");
    options.joiner = bobs.joiner();
    r.guest = Some((Guest::connect_as(port, options), PLAYER));
    r.wait("有账号的进到世界里", |r| r.c.game.ids().len() == 2 && r.guest().replica.position.placed);
    let people: Vec<_> = r.c.local.server.players.iter().map(|p| (p.profile.name.clone(), p.profile.id)).collect();
    assert_eq!(people, [("Alice".to_string(), alice), ("Bob".to_string(), bob)]);
    // 对照：房主离线时不验证
    assert!(crate::user::verifier(&crate::user::LaunchUser::default().start()).is_none());
}

// ---------------------------------------------------------------- 来客的命令和模式

// open-to-lan / 来客的命令和模式 / 打开以后（来客那边也知道自己几级：F3 + F4 打不打得开）
#[test]
fn 来客知道自己的权限() {
    let mut r = Rig::new(Terrain::flat());
    let opens = |r: &Rig| {
        let g = r.guest();
        assert!(g.replica.unknown.is_empty(), "有没人认的包：{:?}", g.replica.unknown);
        crate::gui::modes::Modes::open(&g.me, g.replica.own.level).is_some()
    };
    assert_eq!(r.guest().me.mode, GameMode::Creative, "前提：创造模式也不等于有权限");
    assert!(!r.c.game.lan.guest_commands && !opens(&r), "默认没有权限");
    r.c.game.set_guest_commands(true);
    r.wait("打开以后来客打得开切模式的界面", |r| opens(r));
    r.c.game.set_guest_commands(false);
    r.wait("关掉以后又打不开", |r| !opens(r));
}

// ---------------------------------------------------------------- 来客进房主的世界

// open-to-lan / 来客进房主的世界（来客在里面改渲染距离，不用重连）
#[test]
fn 来客改渲染距离() {
    let mut r = Rig::new(Terrain::flat());
    let most = guest_view(&r.st);
    r.wait("来客看得和房主给的一样远", |r| r.guest().replica.chunk.radius == most);
    assert!(most > 2, "前提：还能变近");
    for (asked, radius) in [(2, 2), (12, most)] {
        let g = r.guest_mut();
        let information = protocol::ClientInformation { view_distance: asked, ..g.connection.information().clone() };
        g.connection.broadcast_client_information(information).expect("发得出去");
        r.wait("来客看多远跟着变", |r| {
            let want = View { center: ((r.guest().me.pos.x as i32) >> 4, (r.guest().me.pos.z as i32) >> 4), radius };
            r.guest().replica.chunk.radius == radius && r.guest().columns() == want.columns().collect()
        });
    }
}

// 设置页的主手（原版 `mainHand`）：来客选了左手，房主这边看到的他也是左手，改回来也一样
#[test]
fn 来客改主手() {
    let mut r = Rig::new(Terrain::flat());
    let id_ = r.guest.as_ref().unwrap().1;
    let left = |r: &mut Rig| r.c.game.as_player(id_, |g| g.player.left_handed).unwrap();
    assert!(!left(&mut r), "默认右手");
    for main_hand in [0, 1] {
        let g = r.guest_mut();
        let information = protocol::ClientInformation { main_hand, ..g.connection.information().clone() };
        g.connection.broadcast_client_information(information).expect("发得出去");
        r.wait("房主看到他换了手", |r| r.c.game.as_player(id_, |g| g.player.left_handed) == Some(main_hand == 0));
    }
}

// open-to-lan / 来客进房主的世界 / 来客挖和放（反过来，房主放的来客也看得到）
#[test]
fn 来客挖和放() {
    let mut r = Rig::new(Terrain::flat());
    let (dug, under, placed) = ([6, 63, 0], [4, 63, 2], [4, 64, 2]);
    let ground = r.st.block(6, 63, 0).expect("前提：加载了");
    assert!(ground != AIR && r.all_see(dug, ground) && r.all_see(placed, AIR), "前提：两边原来一样");
    let id_ = r.guest.as_ref().unwrap().1;
    let stones = Stack::named("stone", 5);
    r.c.game.as_player(id_, |g| (g.inv.items[0], g.inv.selected) = (stones, 0)).unwrap();

    r.guest().send(ServerboundPlayerAction { action: PlayerActionAction::StartDestroyBlock, pos: dug, direction: Direction::Up, sequence: 1 });
    r.wait("来客挖掉的那格两边都没了", |r| r.all_see(dug, AIR));

    r.guest().use_on(under, Direction::Up, [4.5, 64.0, 2.5], 2);
    r.wait("来客放上的那格两边都有了", |r| r.all_see(placed, STONE));

    let (at, gold) = ([2, 64, 3], id("gold_block"));
    r.set(at, gold);
    r.wait("房主放上的那格两边都有了", |r| r.all_see(at, gold));
}

// open-to-lan / 来客进房主的世界（互相打得到）：房主的准星指得着来客，左键打得疼他
#[test]
fn 房主打来客() {
    let mut r = Rig::new(Terrain::flat());
    let id_ = r.guest.as_ref().unwrap().1;
    r.c.game.as_player(id_, |g| g.player.set_mode(GameMode::Survival)).unwrap();
    r.put(HOST + DVec3::new(0.0, 0.0, 2.0));
    r.wait("来客站到房主面前，房主的画面里也是", |r| {
        let people = r.c.replica.entities.people.list();
        people.len() == 1 && people[0].player.mode == GameMode::Survival && people[0].player.pos.distance(HOST + DVec3::new(0.0, 0.0, 2.0)) < 0.1
    });
    let health = |r: &Rig| r.c.game.body_of(id_).unwrap().vitals.health;
    assert_eq!(health(&r), 20.0, "前提：没受伤");
    // 朝南平视
    (r.c.game.player.y_rot, r.c.game.player.x_rot) = (0.0, 0.0);
    r.c.interact.press_attack();
    r.wait("来客掉血", |r| health(r) < 20.0);
}

// open-to-lan / 来客进房主的世界 / 离得很远
#[test]
fn 离得很远() {
    let mut r = Rig::new(Terrain::flat());
    // 每一帧房主都没有来客那边的列，在 `part` 里查
    let torch = r.part();
    assert!(r.st.store.column(FAR_COL.0, FAR_COL.1).is_some(), "前提：世界里那边加载着");
    assert!(!r.st.mesh.has_column(FAR_COL.0, FAR_COL.1), "房主的画面也没有");

    // 来客手里的和世界里的一样，脚下有地
    for (x, z) in (992..1008).flat_map(|x| (0..16).map(move |z| (x, z))) {
        for y in 50..80 {
            assert_eq!(r.guest().block([x, y, z]), r.st.block(x, y, z), "({x}, {y}, {z})");
        }
    }
    assert!(r.guest().block([1000, 63, 0]).is_some_and(|b| b != AIR), "来客脚下有地");
    // 只收自己视野里的
    let his = View { center: FAR_COL, radius: guest_view(&r.st) };
    assert!(r.guest().columns().iter().all(|c| his.contains(*c)), "来客收到了视野外面的列：{:?}", r.guest().columns());

    // 房主自己周围的一列不少，也照样跟着变
    let near: BTreeSet<Col> = r.loaded().into_iter().filter(|c| c.0 < 30).collect();
    assert_eq!(r.mine(), near);
    r.set([2, 64, 3], STONE);
    r.wait("房主看到自己这边改的", |r| WorldView(&r.st).block(2, 64, 3) == STONE);
    assert_eq!(WorldView(&r.st).block(torch[0], torch[1], torch[2]), AIR, "来客那边改的不会漏过来");
}

// open-to-lan / 来客进房主的世界 / 离得很远（房主走过去以后：来客那边早就加载、改过、算好光照的列要递给他）
#[test]
fn 房主走到来客那边() {
    let mut r = Rig::new(Terrain::flat());
    let torch = r.part();
    r.c.game.teleport(1004.5, Some(64.0), 0.5);
    let draw: Vec<Col> = (-DRAW..=DRAW).flat_map(|x| (-DRAW..=DRAW).map(move |z| (x, z))).filter(|c| c.0 * c.0 + c.1 * c.1 <= DRAW * DRAW).map(|c| (FAR_COL.0 + c.0, FAR_COL.1 + c.1)).collect();
    r.wait("房主手里有了那边的列，网格也有了数据和光照", |r| {
        let has = r.mine();
        draw.iter().all(|c| has.contains(c) && r.st.mesh.has_column(c.0, c.1) && r.st.mesh.column_light(c.0, c.1).is_some())
    });
    assert_eq!(r.c.column(), FAR_COL, "前提：房主在那边");
    assert_eq!(WorldView(&r.st).block(torch[0], torch[1], torch[2]), id("torch"), "他来之前改的也在里面");
    assert_eq!(r.st.mesh.light_at(torch[0], torch[1], torch[2]).1, 14, "火把照亮着");
    assert_eq!(r.st.mesh.light_at(1000, 70, 8).0, 15, "露天的地方是亮的");
    r.wait("那边画出来了，原来那边的列卸了", |r| r.drawn.keys().any(|p| (p[0], p[2]) == FAR_COL) && r.mine().iter().all(|c| c.0 > 30));

    // 之后接着改，照样跟得上
    r.set(torch, AIR);
    r.wait("火把拿掉以后暗下来", |r| WorldView(&r.st).block(torch[0], torch[1], torch[2]) == AIR && r.st.mesh.light_at(torch[0], torch[1], torch[2]).1 == 0);
}

// open-to-lan / 来客进房主的世界 / 没有来客（来客走光以后：加载着的又全是房主的，和没人来过一样）
#[test]
fn 来客走光以后() {
    let mut r = Rig::new(Terrain::flat());
    r.part();
    // 一列强制加载的：有来客时它在房主周围以外，不给他；没有来客时加载着的都给
    let forced: Col = (0, 200);
    r.forced.insert(forced);
    r.wait("强制加载的那一列加载好", |r| r.st.store.column(forced.0, forced.1).is_some());
    for _ in 0..5 {
        r.frame();
        assert!(!r.mine().contains(&forced), "前提：有来客时房主只收自己周围的");
    }

    let (mut guest, _) = r.guest.take().unwrap();
    guest.connection.disconnect(Component::translatable("multiplayer.disconnect.generic"));
    r.wait("来客走了，房主手里又是加载着的全部列", |r| {
        // 断开的话要送出去
        guest.connection.tick(&mut ());
        r.c.game.ids() == [PLAYER] && !r.c.local.server.has_guests() && r.mine() == r.loaded()
    });
    assert!(r.mine().contains(&forced));
    assert!(r.loaded().iter().all(|c| c.0 < 30), "来客那边的卸了：{:?}", r.loaded());
    assert!(r.st.near().is_none() && !r.c.game.waits);
    for (c, col) in r.st.store.columns() {
        let mesh = r.st.mesh.column(c.0, c.1).unwrap_or_else(|| panic!("画面没有 {c:?}"));
        assert!(Arc::ptr_eq(col, &mesh), "画面里的 {c:?} 是另一份");
    }

    // 方块和光照接着跟得上
    let torch = [2, 64, 3];
    r.set(torch, id("torch"));
    r.wait("放上火把，亮起来", |r| WorldView(&r.st).block(2, 64, 3) == id("torch") && r.st.mesh.light_at(2, 64, 3).1 == 14);
}

// open-to-lan / 来客进房主的世界（没有单独的场景，需求里写着来客能开容器）
#[test]
fn 来客开箱子() {
    let mut r = Rig::new(Terrain::flat());
    let chest = [6, 64, 0];
    r.set(chest, id("chest"));
    r.c.game.lv.restore(IVec3::from(chest), sim::level::Kind::Chest, sim::level::BlockEntity::default());
    r.wait("两边都看到箱子", |r| r.all_see(chest, id("chest")));
    r.guest().use_on(chest, Direction::West, [6.0, 64.5, 0.5], 1);
    r.wait("来客那边打开了箱子的界面", |r| r.guest().replica.inventory.screens.contains(&Screen::Open));
    let id_ = r.guest.as_ref().unwrap().1;
    let opened = r.c.game.as_player(id_, |g| g.menu.id).unwrap();
    assert_ne!(opened, 0, "世界里也算他开着");
    assert_eq!(r.c.game.menu.id, 0, "房主没有跟着打开");
}

// net-screens / 服务端打开页面 / 局域网的来客
#[test]
fn 来客写告示牌() {
    let mut r = Rig::new(Terrain::flat());
    let (sign, at) = ([6, 64, 0], IVec3::new(6, 64, 0));
    r.set(sign, id("oak_sign"));
    let old = sim::level::Sign { text: [["旧的".into(), String::new(), String::new(), String::new()], Default::default()], ..Default::default() };
    r.c.game.lv.restore(at, sim::level::Kind::Sign, sim::level::BlockEntity { sign: Some(Box::new(old)), ..Default::default() });
    r.wait("两边都看到告示牌", |r| r.all_see(sign, id("oak_sign")));
    r.guest().use_on(sign, Direction::West, [6.0, 64.5, 0.5], 1);
    r.wait("来客那边打开了编辑界面", |r| !r.guest().replica.inventory.pages.is_empty());
    let pages = r.guest().replica.inventory.pages.clone();
    let [Menu::Sign(p, back)] = pages[..] else { panic!("打开的是 {pages:?}") };
    assert_eq!(p, at);
    assert_eq!(r.guest().replica.block_entities.get(at).and_then(|b| b.sign.as_ref()).expect("字先到了").text[0][0], "旧的");
    let slot = if back { SignTextSlot::Back } else { SignTextSlot::Front };
    r.guest().send(ServerboundSignUpdate { pos: sign, slot, lines: ["来客写的".into(), String::new(), String::new(), String::new()] });
    r.wait("房主的世界里是来客写的字", |r| r.c.game.lv.entities[&at].sign.as_ref().is_some_and(|s| s.text[back as usize][0] == "来客写的"));
}

// ---------------------------------------------------------------- 开放时世界不停

/// 走到来客走到 `to` 为止，每一帧先跑 `check`；世界要一帧一刻地走，时刻也一刻走 1。
#[track_caller]
fn keeps_running(r: &mut Rig, to: DVec3, check: impl Fn(&Rig)) {
    let (frames, ticks, world, now) = (r.frames, r.c.game.ticks, r.c.game.lv.time, r.c.game.time.now());
    assert!(r.there().distance(to) > 1.0, "前提：还没到");
    r.guest_mut().goal = Some(to);
    r.wait("来客走到了", |r| {
        check(r);
        r.there().distance(to) < 1e-6 && r.frames - frames >= 40
    });
    let n = r.frames - frames;
    let near = |got: f64, what: &str| assert!((got - n as f64).abs() <= 1.5, "走了 {n} 帧，{what}走了 {got}");
    near((r.c.game.ticks - ticks) as f64, "刻数");
    near((r.c.game.lv.time - world) as f64, "世界的刻数");
    near(r.c.game.time.now() - now, "时刻");
}

// open-to-lan / 开放时世界不停 / 房主开着菜单
//
// 停不停由 `App::frozen` 定，它要整个 `App`，这里建不起来。它看的是 `Game::lan` 的端口，不停时 `App` 照常把时间交给
// `Controller::frame`；这里测的就是这两样：端口看得到，房主什么也不按时世界和来客照走。「菜单开着、`frozen` 返回假」这一步测不到。
#[test]
fn 房主开着菜单() {
    let mut r = Rig::new(Terrain::flat());
    assert!(r.c.game.lan.port().is_some(), "`frozen` 看的端口");
    // 打开菜单时 `App` 松开全部按键
    r.c.release_all();
    keeps_running(&mut r, NEAR + DVec3::new(3.0, 0.0, 3.0), |_| {});
    assert!(r.c.game.unpublish());
    assert!(r.c.game.lan.port().is_none(), "关了以后 `frozen` 照旧停");
    // 关闭时来客被断开，不再推进他
    r.guest = None;
}

/// 超平坦，东边从 [`Late::FROM`] 列起的，`open` 之前一直说数据还没到。
struct Late {
    flat: Terrain,
    open: Arc<AtomicBool>,
}

impl Late {
    const FROM: i32 = 300;

    fn terrain(open: Arc<AtomicBool>) -> Terrain {
        let flat = Terrain::flat();
        let name = Identifier::of("rmc_test", "late").unwrap();
        let dimension = DimensionType::new(name, flat.height().min_y(), flat.height().height()).unwrap();
        Terrain::new(name, LevelStem { dimension, generator: name, settings: Default::default() }, Box::new(Late { flat, open }))
    }
}

impl ChunkGenerator for Late {
    fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Arc<Column>> {
        (cx < Late::FROM || self.open.load(Ordering::Relaxed)).then(|| self.flat.column(cx, cz, open))?
    }

    fn grounds(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        self.flat.grounds(x0, z0, step, n)
    }
}

// gen-handshake / 服务器默认把种子给客户端 / 局域网来客
#[test]
fn 来客收到种子() {
    let mut r = Rig::new(Terrain::flat());
    r.wait("来客的地形建好了，房主知道", |r| r.c.local.server.players.iter().any(|p| p.seen.chunk.generates));
    assert!(r.guest().replica.generator.terrain().is_some());
    assert!(!r.c.replica.generator.offered(), "房主自己收到了种子");

    // 游戏里的那一份是打开世界时给的
    let options = crate::options::Options::default();
    let cfg = crate::session::Config {
        root: std::path::Path::new(""),
        view: 2,
        lod_levels: 0,
        pools: POOLS.clone(),
        options: &options,
        seed: SEED,
        preset: "minecraft:flat",
        settings: None,
        bench: false,
        eye: 0.0,
        start: None,
        time: None,
        hooks: sim::hooks::Hooks::shared_empty(),
    };
    let o = crate::session::open(&cfg, None, None, "").unwrap_or_else(|e| panic!("{e}"));
    assert!(o.recipe.is_some(), "超平坦的世界能给");
}

// open-to-lan / 开放时世界不停 / 房主在等地形
#[test]
fn 房主在等地形() {
    let open = Arc::new(AtomicBool::new(false));
    let mut r = Rig::new(Late::terrain(open.clone()));
    let away = DVec3::new(5000.5, 64.0, 0.5);
    r.c.game.teleport(away.x, Some(away.y), away.z);
    assert!(r.c.column().0 >= Late::FROM, "前提：去的地方没有数据");
    keeps_running(&mut r, NEAR + DVec3::new(3.0, 0.0, 3.0), |r| {
        assert!(!r.st.column_loaded(5000, 0), "前提：一直没加载好");
        assert_eq!(r.c.game.player.pos, away, "房主自己等着，不往下掉");
    });

    // 数据到了，房主接着玩
    open.store(true, Ordering::Relaxed);
    r.wait("房主脚下的地形到了，画面里也有", |r| WorldView(&r.st).column_loaded(5000, 0));
    let to = NEAR + DVec3::new(0.0, 0.0, 6.0);
    keeps_running(&mut r, to, |_| {});
    assert!(r.c.game.player.pos.distance(away) < 0.01, "房主站在 {}", r.c.game.player.pos);
}
