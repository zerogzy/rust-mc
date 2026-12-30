//! 场景测试：玩家自己走路，服务器这一半（openspec 变更 remote-world，`specs/remote-world/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 在临时目录起真的服务器，用真的 QUIC 客户端连，只用回环地址，端口由系统分配。世界是超平坦的，不读官方 jar。
//! 客户端报什么由测试定；真的客户端怎么报在 `crates/client/src/scenario_remote_world.rs`。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use game::Game;
use glam::DVec3;
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chunk::{ClientboundChunkBatchFinished, ServerboundChunkBatchReceived};
use protocol::game::player::{
    ClientboundPlayerPosition, ServerboundAcceptTeleportation, ServerboundMovePlayerPos, ServerboundMovePlayerPosRot, ServerboundMovePlayerRot,
    ServerboundMovePlayerStatusOnly,
};
use protocol::game::types::Relative;
use protocol::{ClientConnection, ClientEvent, ClientOptions, Component, HANDSHAKE_VERSION, Protocols, Received};
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::player::GameMode;

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(60);
/// 确认某件事没有发生时走多少刻。
const QUIET: usize = 60;

/// 客户端用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

fn nap() {
    std::thread::sleep(Duration::from_millis(1));
}

// ---------------------------------------------------------------- 临时目录

/// 服务器的启动目录，丢掉时删掉（断言失败也算）。要比服务器先建，这样服务器先丢。
struct TempDir(PathBuf);

impl TempDir {
    /// `extra` 里写了的键以它为准。创造、和平：和场景无关的人不会摔死、被打死。
    fn new(extra: &str) -> TempDir {
        const BASE: [&str; 9] = [
            "server-ip=127.0.0.1",
            "server-port=0",
            "rmc-websocket-port=0",
            "online-mode=false",
            "white-list=false",
            "level-type=minecraft:flat",
            "gamemode=creative",
            "difficulty=peaceful",
            "view-distance=4",
        ];
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-remote-world-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let dir = TempDir(path);
        let key = |line: &str| line.split('=').next().unwrap_or_default().to_owned();
        let mut text = format!("{extra}\n");
        for line in BASE.into_iter().filter(|line| !extra.lines().any(|l| key(l) == key(line))) {
            text.push_str(line);
            text.push('\n');
        }
        std::fs::write(dir.0.join("server.properties"), text).unwrap();
        dir
    }

    fn start(&self) -> DedicatedServer {
        DedicatedServer::start(&self.0, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain()).unwrap_or_else(|e| panic!("服务器起不来：{e}"))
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

// ---------------------------------------------------------------- 客户端

/// 只记收到的传送，不自己回执、不自己报位置。
struct Client {
    name: String,
    inner: ClientConnection,
    /// 断开的原因。
    reason: Option<Component>,
    /// 收到过的传送，按先后。
    teleports: Vec<ClientboundPlayerPosition>,
}

impl Client {
    fn connect(server: &DedicatedServer, name: &str) -> Client {
        let addr = server.quic_addr().expect("没有听 QUIC");
        let address = Address { scheme: Scheme::Quic, host: addr.ip().to_string(), port: addr.port(), path: "".into() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        config.quic_timeout = LONG;
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        // 比客户端自己的时限多留一点，让它先报出原因
        let connection = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果").unwrap_or_else(|e| panic!("连不上：{e}"));
        let mut options = ClientOptions::new(name);
        options.timeouts.read = Duration::from_secs(600);
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), options);
        Client { name: name.into(), inner, reason: None, teleports: Vec::new() }
    }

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
                self.teleports.push(t.clone());
            } else if p.get::<ClientboundChunkBatchFinished>().is_some() {
                // 每批都要回话，不然服务器只发一批就停下等
                let _ = self.inner.send(ServerboundChunkBatchReceived { desired_chunks_per_tick: 64.0 });
            }
        }
    }

    fn send<T: std::any::Any + Send + Sync>(&self, packet: T) {
        self.inner.send(packet).unwrap_or_else(|e| panic!("{} 的包发不出去：{e:?}", self.name));
    }

    /// 报走到了哪。
    fn walk(&self, to: DVec3, on_ground: bool) {
        self.send(ServerboundMovePlayerPos { x: to.x, y: to.y, z: to.z, on_ground, horizontal_collision: false });
    }

    /// 回最后一次传送的执。
    fn accept(&self) {
        let t = self.teleports.last().expect("前提：收到过传送");
        self.accept_as(t.id);
    }

    fn accept_as(&self, id: i32) {
        let c = &self.teleports.last().expect("前提：收到过传送").change;
        let [x, y, z] = c.position;
        self.send(ServerboundAcceptTeleportation { id, x, y, z, y_rot: c.y_rot, x_rot: c.x_rot });
    }
}

// ---------------------------------------------------------------- 推进

fn step(server: &mut DedicatedServer, c: &mut Client) {
    server.tick();
    c.step();
    assert_eq!(c.reason, None, "{} 断开了", c.name);
}

/// 轮流推进服务器和客户端，直到条件成立。
#[track_caller]
fn wait(server: &mut DedicatedServer, c: &mut Client, what: &str, mut done: impl FnMut(&mut DedicatedServer, &Client) -> bool) {
    let end = Instant::now() + LONG;
    loop {
        step(server, c);
        if done(server, c) {
            return;
        }
        assert!(Instant::now() < end, "等不到：{what}\n收到的传送：{:?}\n服务器日志：{:#?}", c.teleports, server.log_lines());
        nap();
    }
}

/// 换到叫 `name` 的人身上看一眼、做点什么；他得在世界里。
#[track_caller]
fn on<R>(server: &mut DedicatedServer, name: &str, f: impl FnOnce(&mut Game) -> R) -> R {
    let g = server.game_mut();
    let found = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == name) == Some(true));
    let id = found.unwrap_or_else(|| panic!("{name} 不在世界里"));
    g.as_player(id, f).unwrap()
}

/// 服务器那边他在哪。
#[track_caller]
fn at(server: &mut DedicatedServer, c: &Client) -> DVec3 {
    on(server, &c.name, |g| g.player.pos)
}

/// 进来一个人，等到告诉他在哪；还没回执。
#[track_caller]
fn arrive(server: &mut DedicatedServer, name: &str) -> Client {
    let mut c = Client::connect(server, name);
    wait(server, &mut c, "进来以后服务器告诉他在哪", |_, c| !c.teleports.is_empty());
    c
}

/// 回最后一次传送的执，等到服务器收下。回执走可靠通道，位置走不可靠通道，先后不保证：紧跟着报的位置可能先到，
/// 当成传送以前的扔掉。真的客户端每刻都报，下一刻就补上了；这里只报一次，扔了就再也等不到。
#[track_caller]
fn accept(server: &mut DedicatedServer, c: &mut Client) {
    c.accept();
    wait(server, c, "服务器收到传送的回执", |s, c| on(s, &c.name, |g| g.walks.as_ref().is_some_and(|w| w.receipted())));
}

/// 进来一个人，回了执，服务器认他报的了。返回他站的地方。
#[track_caller]
fn enter(server: &mut DedicatedServer, name: &str) -> (Client, DVec3) {
    let mut c = arrive(server, name);
    accept(server, &mut c);
    let home = at(server, &c);
    let near = home + DVec3::X * 0.25;
    c.walk(near, true);
    wait(server, &mut c, "回执以后采用他报的位置", |s, c| at(s, c) == near);
    (c, near)
}

/// 最后一次传送说的就是服务器那边他在的地方，而且是绝对的。`turned` = 朝向也是；假的时候说的是保持他自己的。
#[track_caller]
fn assert_told(server: &mut DedicatedServer, c: &Client, turned: bool) {
    let t = c.teleports.last().expect("一次传送都没收到");
    let (pos, y_rot, x_rot) = on(server, &c.name, |g| (g.player.pos, g.player.y_rot, g.player.x_rot));
    assert_eq!(t.relatives, if turned { Relative::NONE } else { Relative::ROTATION }, "位置是绝对的");
    assert_eq!(DVec3::from_array(t.change.position), pos, "位置");
    assert_eq!((t.change.y_rot, t.change.x_rot), if turned { (y_rot, x_rot) } else { (0.0, 0.0) }, "朝向");
}

// ---------------------------------------------------------------- 进服务器的世界

// remote-world / 进服务器的世界：自己的位置、朝向由服务器说
#[test]
fn 进来就告诉他在哪() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let mut alice = arrive(&mut server, "Alice");
    assert_told(&mut server, &alice, true);
    // 落脚以后才说，不是等地形时占位的半空
    assert!(on(&mut server, "Alice", |g| g.spawned), "已经落脚");
    assert_eq!(at(&mut server, &alice).y, -60.0, "超平坦的地面是 -61，人站在上面");

    // 回了执，没报也没动：不再传送
    alice.accept();
    for _ in 0..QUIET {
        step(&mut server, &mut alice);
        nap();
    }
    assert_eq!(alice.teleports.len(), 1, "没动却又传送了：{:?}", alice.teleports);
}

// ---------------------------------------------------------------- 自己走路

// remote-world / 自己走路 / 走了一段：四种上报服务器都照着放，不把他拉回来
#[test]
fn 报了就跟着走() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let (mut alice, home) = enter(&mut server, "Alice");

    let mut pos = home;
    for _ in 0..10 {
        pos += DVec3::new(0.21, 0.0, -0.13);
        alice.walk(pos, true);
        wait(&mut server, &mut alice, "跟到报来的位置", |s, c| at(s, c) == pos);
    }

    pos += DVec3::new(-0.2, 0.42, 0.0);
    alice.send(ServerboundMovePlayerPosRot { x: pos.x, y: pos.y, z: pos.z, y_rot: 90.0, x_rot: 30.0, on_ground: false, horizontal_collision: false });
    wait(&mut server, &mut alice, "位置和朝向一起报", |s, _| on(s, "Alice", |g| (g.player.pos, g.player.y_rot, g.player.x_rot, g.player.on_ground)) == (pos, 90.0, 30.0, false));

    alice.send(ServerboundMovePlayerRot { y_rot: -45.0, x_rot: -10.0, on_ground: false, horizontal_collision: false });
    wait(&mut server, &mut alice, "只报朝向", |s, _| on(s, "Alice", |g| (g.player.pos, g.player.y_rot, g.player.x_rot, g.player.on_ground)) == (pos, -45.0, -10.0, false));

    alice.send(ServerboundMovePlayerStatusOnly { on_ground: true, horizontal_collision: false });
    wait(&mut server, &mut alice, "只报着地", |s, _| on(s, "Alice", |g| (g.player.pos, g.player.on_ground)) == (pos, true));

    // 他自己走的，服务器不用传送他
    for _ in 0..QUIET {
        step(&mut server, &mut alice);
        assert_eq!(at(&mut server, &alice), pos, "没再报就不动");
        nap();
    }
    assert_eq!(alice.teleports.len(), 1, "自己走的却被传送了：{:?}", alice.teleports);
}

// remote-world / 自己走路 / 被传送
#[test]
fn 被传送就告诉他() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let (mut alice, _) = enter(&mut server, "Alice");

    let target = DVec3::new(20.5, 70.0, -10.5);
    let out = server.execute_console("tp Alice 20.5 70 -10.5");
    assert_eq!(at(&mut server, &alice), target, "前提：tp 成了：{out:?}");
    wait(&mut server, &mut alice, "tp 以后又一次传送", |_, c| c.teleports.len() == 2);
    assert_told(&mut server, &alice, false);
    assert_eq!(DVec3::from_array(alice.teleports[1].change.position), target);
    assert_ne!(alice.teleports[0].id, alice.teleports[1].id, "每次传送的编号不同，才分得清回执是哪次的");

    // 回执以后接着走
    accept(&mut server, &mut alice);
    let next = target + DVec3::new(0.2, -0.1, 0.0);
    alice.walk(next, false);
    wait(&mut server, &mut alice, "传送以后采用他报的位置", |s, c| at(s, c) == next);
    assert_eq!(alice.teleports.len(), 2, "只传送了一次");

    // spreadplayers 说的朝向是绝对的，和服务器以为的一样也说
    let out = server.execute_console("spreadplayers 0 0 1 20 false Alice");
    wait(&mut server, &mut alice, &format!("spreadplayers 以后又一次传送：{out:?}"), |_, c| c.teleports.len() == 3);
    assert_told(&mut server, &alice, true);
}

// remote-world / 自己走路 / 传送以前报的不算
#[test]
fn 传送以前报的不算() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let (mut alice, home) = enter(&mut server, "Alice");

    let target = DVec3::new(20.5, 70.0, -10.5);
    server.execute_console("tp Alice 20.5 70 -10.5");
    assert_eq!(at(&mut server, &alice), target, "前提：tp 成了");
    wait(&mut server, &mut alice, "tp 以后又一次传送", |_, c| c.teleports.len() == 2);

    // 还没回执：旧位置不算；回的是上一次传送的执，也不算回过
    let stays = |server: &mut DedicatedServer, alice: &mut Client, when: &str| {
        for _ in 0..QUIET {
            step(server, alice);
            assert_eq!(at(server, alice), target, "{when}");
            nap();
        }
    };
    alice.walk(home + DVec3::X * 0.2, true);
    stays(&mut server, &mut alice, "没回执就采用了旧位置");
    alice.accept_as(alice.teleports[0].id);
    alice.walk(home + DVec3::X * 0.4, true);
    stays(&mut server, &mut alice, "回的是上一次传送的执，却采用了旧位置");

    // 回了执才算，说明上面不是因为包没到
    accept(&mut server, &mut alice);
    let next = target + DVec3::Z * 0.3;
    alice.walk(next, false);
    wait(&mut server, &mut alice, "回执以后采用他报的位置", |s, c| {
        let pos = at(s, c);
        assert!(pos == target || pos == next, "去了别处：{pos}");
        pos == next
    });
}

// remote-world / 自己走路 / 摔下来
#[test]
fn 摔十格掉七点血() {
    // 不用和平：和平每 20 刻回一点血
    let dir = TempDir::new("gamemode=survival\ndifficulty=easy");
    let mut server = dir.start();
    // 掉的血只能是摔的，不能是怪打的
    server.execute_console("gamerule spawn_mobs false");
    let (mut alice, home) = enter(&mut server, "Alice");
    let health = |server: &mut DedicatedServer| on(server, "Alice", |g| g.player.vitals.health);
    assert_eq!(on(&mut server, "Alice", |g| g.player.mode), GameMode::Survival, "前提：生存");
    assert_eq!((home.y, health(&mut server)), (-60.0, 20.0), "前提：站在地面上，满血");

    let up = home + DVec3::Y * 10.0;
    on(&mut server, "Alice", |g| g.teleport(up.x, Some(up.y), up.z));
    wait(&mut server, &mut alice, "传送到半空", |_, c| c.teleports.len() == 2);
    assert_told(&mut server, &alice, false);
    accept(&mut server, &mut alice);
    // 一次落不到底：落差要攒起来
    for y in [-52.0, -55.0, -58.0] {
        let pos = up.with_y(y);
        alice.walk(pos, false);
        wait(&mut server, &mut alice, "跟着往下落", |s, c| at(s, c) == pos);
        assert_eq!(health(&mut server), 20.0, "还没落地，在 {y}");
    }
    alice.walk(home, true);
    wait(&mut server, &mut alice, "落到地面", |s, c| at(s, c) == home);
    // 原版：落差 10 减去安全高度 3
    assert_eq!(health(&mut server), 20.0 - 7.0);
}

// remote-world / 自己走路 / 位置不是数：NaN、朝向无穷大都断开
#[test]
fn 不是数就断开() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let bad: [(&str, fn(&Client, DVec3)); 4] = [
        ("位置是 NaN", |c, p| c.walk(p.with_x(f64::NAN), true)),
        ("带朝向的，高度是 NaN", |c, p| {
            c.send(ServerboundMovePlayerPosRot { x: p.x, y: f64::NAN, z: p.z, y_rot: 0.0, x_rot: 0.0, on_ground: true, horizontal_collision: false });
        }),
        ("带位置的，朝向无穷大", |c, p| {
            c.send(ServerboundMovePlayerPosRot { x: p.x, y: p.y, z: p.z, y_rot: f32::INFINITY, x_rot: 0.0, on_ground: true, horizontal_collision: false });
        }),
        ("只有朝向，俯仰是 NaN", |c, _| c.send(ServerboundMovePlayerRot { y_rot: 0.0, x_rot: f32::NAN, on_ground: true, horizontal_collision: false })),
    ];
    for (what, send) in bad {
        let (mut alice, home) = enter(&mut server, "Alice");
        send(&alice, home);
        let end = Instant::now() + LONG;
        while alice.reason.is_none() || !server.online().is_empty() {
            assert!(Instant::now() < end, "{what}：没有断开他，原因 {:?}，在线 {:?}", alice.reason, server.online());
            server.tick();
            alice.step();
            nap();
        }
        assert_eq!(alice.reason, Some(Component::translatable("multiplayer.disconnect.invalid_player_movement")), "{what}");
    }
}
