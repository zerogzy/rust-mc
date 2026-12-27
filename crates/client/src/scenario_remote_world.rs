//! 场景测试：进网络上的服务器的世界（openspec 变更 remote-world，`specs/remote-world/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! `App` 要窗口，这里照它的次序自己走（[`Remote::enter`]、[`Remote::frame`]）：连接走 `Multiplayer`，世界走 `Streamer`、
//! `Controller`。服务器是同一个线程里真的专用服务器，超平坦，不读官方 jar；只用回环地址，端口由系统分配。
//! 服务器收什么、不收什么在 `crates/server/tests/scenario/remote_world.rs`。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use glam::DVec3;
use net::Scheme;
use protocol::game::player::ClientboundPlayerPosition;
use protocol::game::types::{PositionMoveRotation, Relative};
use protocol::{ClientOptions, Component};
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::player::{GameMode, Player};
use world::chunks::Change;
use world::lod::LodStreamer;
use world::stream::Streamer;
use world::terrain_gen::Terrain;
use world::{AIR, BlockId};

use crate::WorldEdit;
use crate::camera::Controller;
use crate::multiplayer::{Link, Multiplayer};
use crate::options::Act;
use crate::replica::position::{Move, Position};
use crate::scenario_chunk_sync::{POOLS, id};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
pub(crate) const LONG: Duration = Duration::from_secs(60);
/// 规格「走了一段」：两边最多差这么多。
const CLOSE: f64 = 0.001;
/// 逐格比区块时比到哪一层。超平坦的地面是 -61，测试放的方块都在 100。
const COMPARED: i32 = 128;

pub(crate) fn nap() {
    std::thread::sleep(Duration::from_millis(1));
}

// ---------------------------------------------------------------- 准备

/// 测试自己的临时目录，丢掉时删掉（断言失败也算）。要比服务器先建，这样服务器先丢。
pub(crate) struct TempDir(pub(crate) PathBuf);

impl TempDir {
    pub(crate) fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-remote-client-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    /// 同 [`Self::server`]，世界是厚平地（地面 y = 63）：测试里的高度都照它写。
    pub(crate) fn thick(extra: &str) -> TempDir {
        TempDir::server(&format!("level-type=rmc:thick_flat\n{extra}"))
    }

    /// 专用服务器的目录；`extra` 里写了的键以它为准。创造、和平：和场景无关的人不会摔死、被打死。
    pub(crate) fn server(extra: &str) -> TempDir {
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
        let key = |line: &str| line.split('=').next().unwrap_or_default().to_owned();
        let mut text = format!("{extra}\n");
        for line in BASE.into_iter().filter(|line| !extra.lines().any(|l| key(l) == key(line))) {
            text.push_str(line);
            text.push('\n');
        }
        let dir = TempDir::new();
        std::fs::write(dir.0.join("server.properties"), text).unwrap();
        dir
    }

    pub(crate) fn start(&self) -> DedicatedServer {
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

/// 服务器那边的 Alice；不在世界里是 None。
pub(crate) fn person<R>(server: &mut DedicatedServer, f: impl FnOnce(&mut game::Game) -> R) -> Option<R> {
    let g = server.game_mut();
    let id = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == "Alice") == Some(true))?;
    g.as_player(id, f)
}

/// 服务器那边她在哪。
#[track_caller]
fn there(server: &mut DedicatedServer) -> DVec3 {
    person(server, |g| g.player.pos).expect("Alice 不在服务器的世界里")
}

fn online(server: &DedicatedServer) -> Vec<String> {
    server.online().into_iter().map(|p| p.name).collect()
}

/// 控制台放一个方块，确认放上了。
#[track_caller]
fn set_block(server: &mut DedicatedServer, [x, y, z]: [i32; 3], name: &str) {
    let out = server.execute_console(&format!("setblock {x} {y} {z} {name}"));
    assert_eq!(server.block(x, y, z), Some(id(name)), "前提：放上了：{out:?}");
}

// ---------------------------------------------------------------- 客户端

/// Alice 的客户端，进了服务器的世界。
pub(crate) struct Remote {
    pub(crate) c: Controller,
    st: Streamer,
    lod: LodStreamer,
    pub(crate) far: crate::far::Far,
    fx: crate::fx::Fx,
    /// 网络线程在它手里，要比连接后丢。
    _online: Multiplayer,
}

impl Remote {
    /// 从连接到进世界：`Multiplayer::join` 到 `take_ready`，再照 `App::start_remote`。`home` 放证书的指纹。
    #[track_caller]
    pub(crate) fn enter(server: &mut DedicatedServer, home: &TempDir, scheme: Scheme) -> Remote {
        Remote::enter_as("Alice", server, home, scheme)
    }

    /// [`Self::enter`]，换一个名字。
    #[track_caller]
    pub(crate) fn enter_as(name: &str, server: &mut DedicatedServer, home: &TempDir, scheme: Scheme) -> Remote {
        let address = match scheme {
            Scheme::Quic => format!("quic://{}", server.quic_addr().expect("没有听 QUIC")),
            _ => format!("ws://{}/", server.ws_addr().expect("没有听 WebSocket")),
        };
        let mut options = ClientOptions::new(name);
        options.information.view_distance = 4;
        options.timeouts.read = Duration::from_secs(600);
        let mut online_ = Multiplayer::new(home.0.clone());
        online_.join(&address, options);
        let end = Instant::now() + LONG;
        let s = loop {
            server.tick();
            online_.poll();
            if let Some(s) = online_.take_ready() {
                break s;
            }
            let at = match &online_.link {
                Link::Failed(f) => panic!("{address} 没连上：{f:?}"),
                Link::None => "没在连".to_owned(),
                Link::Connecting(_, step) => format!("还在连，{step:?}"),
                Link::Joined(s) => {
                    let r = &s.replica;
                    format!("进了游戏阶段，世界多高 {:?}，登录包 {}，传送 {} 次", r.chunk.height(), r.login.is_some(), r.position.teleports.len())
                }
            };
            assert!(Instant::now() < end, "{address} 一直进不了世界：{at}\n服务器日志：{:#?}", server.log_lines());
            nap();
        };

        let height = s.replica.chunk.height().expect("ready() 看过");
        let view = s.replica.chunk.radius.max(2);
        let st = Streamer::receiver(Arc::new(Terrain::elsewhere(height).unwrap()), view, POOLS.clone());
        let lod = LodStreamer::new(Arc::new(Terrain::flat()), ((view - 1) * 16) as f32, 0, POOLS.clone());
        // 占位的位置和模式都和服务器的不同，要由服务器改过来
        let mut c = Controller::new(DVec3::new(0.5, 150.0, 0.5), GameMode::Survival);
        c.join(s.connection, s.replica);
        let mut r = Remote { c, st, lod, far: Default::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)), _online: online_ };
        r.wait(server, "脚下的区块到了，开始走刻", |_, r| r.c.replica.position.placed && r.st.column_loaded(r.pos().x.floor() as i32, r.pos().z.floor() as i32));
        r
    }

    /// `App::deliver_chunks`。
    fn deliver(&mut self) {
        let c = &mut self.c;
        let changes = c.local.chunks(&mut self.st.store, &mut c.replica);
        let loads: Vec<_> = changes.iter().filter_map(|c| if let Change::Load(k, _) = c { Some(*k) } else { None }).collect();
        self.far.frame(&mut self.st, &mut self.lod, &mut c.replica, &changes, 0);
        self.st.receive(changes);
        for k in loads {
            if let Some(climate) = self.c.replica.chunk.climate(k.0, k.1) {
                self.st.store.set_climate(k, climate);
            }
        }
        assert!(self.c.replica.chunk.fault.is_none(), "{:?}", self.c.replica.chunk.fault);
    }

    /// 只走客户端的一帧，正好一刻。
    pub(crate) fn alone(&mut self) {
        // 自己不该生成，所以照 `App` 那样每帧都问一遍
        self.st.update_data(self.c.column(), (0.0, 0.0));
        self.deliver();
        self.c.frame(0.05, &mut WorldEdit(&mut self.st, &self.lod), &mut self.fx);
        self.deliver();
        // 收到的背包写进影子；没有界面，要开的不管
        self.c.remote_menus();
    }

    /// 服务器一刻，客户端一帧。
    pub(crate) fn frame(&mut self, server: &mut DedicatedServer) {
        server.tick();
        self.alone();
        assert_eq!(self.c.replica.lost, None, "客户端断开了");
    }

    #[track_caller]
    pub(crate) fn wait(&mut self, server: &mut DedicatedServer, what: &str, mut done: impl FnMut(&mut DedicatedServer, &Remote) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            self.frame(server);
            if done(server, self) {
                return;
            }
            let there = person(server, |g| g.player.pos);
            assert!(Instant::now() < end, "等不到：{what}\n客户端在 {}，服务器那边在 {there:?}\n服务器日志：{:#?}", self.pos(), server.log_lines());
            nap();
        }
    }

    pub(crate) fn pos(&self) -> DVec3 {
        self.c.game.player.pos
    }

    /// 镜头在哪。
    pub(crate) fn view(&self) -> DVec3 {
        self.c.camera(&crate::WorldView(&self.st)).0
    }

    /// 等人停稳，再等两边的位置一致。返回停在哪。
    #[track_caller]
    pub(crate) fn settle(&mut self, server: &mut DedicatedServer) -> DVec3 {
        let (mut last, mut still) = (self.pos(), 0);
        // 比隔 20 刻报一次长，停下以后至少又报过一次
        self.wait(server, "客户端停稳", |_, r| {
            still = if r.pos() == last && r.c.game.player.on_ground { still + 1 } else { 0 };
            last = r.pos();
            still >= 30
        });
        self.wait(server, "两边的位置一致", |s, r| there(s).distance(r.pos()) < CLOSE);
        self.pos()
    }

    /// 按住前进走出 3 格以上，松开。返回停在哪。
    #[track_caller]
    pub(crate) fn walk(&mut self, server: &mut DedicatedServer) -> DVec3 {
        let from = self.settle(server);
        self.c.act(Act::Forward, true);
        self.wait(server, "往前走出 3 格", |_, r| r.pos().distance(from) > 3.0);
        self.c.act(Act::Forward, false);
        let to = self.settle(server);
        assert!(there(server).distance(from) > 3.0, "服务器那边也走了：从 {from} 到 {to}");
        to
    }

    /// 服务器用 `tp` 传送她，等两边都落到那里的地面上。
    #[track_caller]
    fn teleported(&mut self, server: &mut DedicatedServer, to: DVec3) {
        let out = server.execute_console(&format!("tp Alice {:?} {:?} {:?}", to.x, to.y, to.z));
        assert_eq!(there(server), to, "前提：tp 成了：{out:?}");
        // 超平坦的地面是 -61
        let ground = to.with_y(-60.0);
        self.wait(server, "客户端到了传送的地方，落到地面", |_, r| r.pos().distance(ground) < CLOSE);
        self.settle(server);
        assert!(there(server).distance(ground) < CLOSE, "服务器那边在 {}，应当在 {ground}", there(server));
    }

    /// 断开，等服务器那边没有她了。
    #[track_caller]
    fn leave(self, server: &mut DedicatedServer) {
        let mut me = self;
        me.c.leave_server();
        let end = Instant::now() + LONG;
        while !online(server).is_empty() {
            assert!(Instant::now() < end, "离开以后服务器的在线名单里还有 {:?}", online(server));
            server.tick();
            nap();
        }
    }

    fn block(&self, [x, y, z]: [i32; 3]) -> Option<BlockId> {
        self.st.block(x, y, z)
    }
}

// ---------------------------------------------------------------- 进服务器的世界

// remote-world / 进服务器的世界 / 看到的方块和服务器一样
#[test]
fn 看到的方块和服务器一样() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let (placed, dug) = ([5, 100, 5], [6, -61, 5]);

    // 有人在，那里才加载着，才改得了
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    alice.wait(&mut server, "服务器加载好要改的地方", |s, _| s.block(5, 100, 5).is_some());
    assert_ne!(server.block(dug[0], dug[1], dug[2]), Some(AIR), "前提：这里原来是地面");
    set_block(&mut server, placed, "gold_block");
    set_block(&mut server, dug, "air");
    alice.leave(&mut server);

    // 再进来：改过的随整列来
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    let (cx, cz) = alice.c.column();
    let around: Vec<(i32, i32)> = (-2..=2).flat_map(|dx| (-2..=2).map(move |dz| (cx + dx, cz + dz))).collect();
    alice.wait(&mut server, "周围的列都到了", |_, r| around.iter().all(|c| r.st.column_loaded(c.0 * 16, c.1 * 16)));
    for (cx, cz) in around {
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (cx * 16 + x, cz * 16 + z))) {
            for y in alice.st.height().ys().filter(|&y| y < COMPARED) {
                let (want, got) = (server.block(x, y, z), alice.block([x, y, z]));
                assert!(want.is_some() && want == got, "({x}, {y}, {z}) 服务器是 {want:?}，客户端是 {got:?}");
            }
        }
    }
    // 改的那两格真的在比过的里面
    assert_eq!((alice.block(placed), alice.block(dug)), (Some(id("gold_block")), Some(AIR)));

    // 客户端的列都是服务器发来的，没有自己生成的
    let sorted = |mut v: Vec<(i32, i32)>| {
        v.sort_unstable();
        v
    };
    let held = sorted(alice.st.store.columns().map(|(c, _)| c).collect());
    assert_eq!(held, sorted(alice.c.replica.chunk.columns().collect()), "手里的列和收到的列");
}

// remote-world / 进服务器的世界 / 服务器改了方块
#[test]
fn 服务器改了方块() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Ws);
    let at = [5, 100, 5];
    // 客户端先有这一列，之后靠的才是改动，不是整列
    alice.wait(&mut server, "客户端有了要改的那一列", |_, r| r.block(at) == Some(AIR));

    for name in ["gold_block", "diamond_block", "air"] {
        set_block(&mut server, at, name);
        alice.wait(&mut server, &format!("客户端那一格变成 {name}"), |_, r| r.block(at) == Some(id(name)));
    }

    // 一次改一片
    let row: Vec<[i32; 3]> = (2..=8).map(|x| [x, 100, 7]).collect();
    let out = server.execute_console("fill 2 100 7 8 100 7 gold_block");
    assert!(row.iter().all(|p| server.block(p[0], p[1], p[2]) == Some(id("gold_block"))), "前提：填上了：{out:?}");
    alice.wait(&mut server, "客户端那一片跟着变", |_, r| row.iter().all(|&p| r.block(p) == Some(id("gold_block"))));
}

// remote-world / 进服务器的世界：时间、天气、游戏模式由服务器说
#[test]
fn 时间天气和模式由服务器说() {
    let (dir, home) = (TempDir::server("gamemode=creative"), TempDir::new());
    let mut server = dir.start();
    server.execute_console("time set 9000");
    server.execute_console("weather thunder");
    assert!(server.game().time.now() >= 9000.0, "前提：改成了");

    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    // `enter` 里先摆成了生存
    assert_eq!(alice.c.game.player.mode, GameMode::Creative);
    // 路上差几刻
    alice.wait(&mut server, "时间和服务器的一样", |s, r| (s.game().time.now() - r.c.replica.level.clock.now()).abs() <= 5.0);
    // 雨是慢慢下大的
    alice.wait(&mut server, "两边都下起雨来", |s, r| s.game().lv.weather.is_raining() && r.c.replica.level.weather.is_raining());
}

// ---------------------------------------------------------------- 自己走路

/// 站着不动的一个人，已经照传送放好。
fn placed(at: DVec3) -> (Position, Player) {
    let (mut position, mut p) = (Position::default(), Player::new(DVec3::ZERO, GameMode::Survival));
    (p.on_ground, p.horizontal_collision) = (false, false);
    let change = PositionMoveRotation { position: at.to_array(), delta_movement: [0.0; 3], y_rot: 90.0, x_rot: 10.0 };
    position.teleports.push(ClientboundPlayerPosition { id: 7, change, relatives: Relative::NONE });
    let accepted = position.place(&mut p);
    assert_eq!((p.pos, p.y_rot, p.x_rot), (at, 90.0, 10.0), "照传送的放");
    let a = &accepted[0];
    assert_eq!((accepted.len(), a.id, [a.x, a.y, a.z]), (1, 7, at.to_array()), "回执带着那次传送的编号");
    (position, p)
}

// remote-world / 自己走路：每刻动过就报，没动也隔 20 刻报一次
#[test]
fn 多久报一次() {
    let at = DVec3::new(8.5, 64.0, 8.5);
    let (mut position, mut p) = placed(at);
    for round in 0..3 {
        for tick in 1..20 {
            assert!(position.walked(&p).is_none(), "第 {round} 轮第 {tick} 刻：没动不报");
        }
        let Some(Move::Pos(m)) = position.walked(&p) else { panic!("第 {round} 轮：隔了 20 刻没有报位置") };
        assert_eq!([m.x, m.y, m.z], at.to_array());
    }
    for tick in 0..30 {
        p.pos.x += 0.1;
        let Some(Move::Pos(m)) = position.walked(&p) else { panic!("动了的第 {tick} 刻没有报位置") };
        assert_eq!([m.x, m.y, m.z], p.pos.to_array());
    }
    p.y_rot = 45.0;
    assert!(matches!(position.walked(&p), Some(Move::Rot(m)) if m.y_rot == 45.0), "只转了头也要报");
}

// remote-world / 自己走路 / 走了一段；multiplayer-screens / 连接服务器 / 走完登录
#[test]
fn 走了一段() {
    for scheme in [Scheme::Quic, Scheme::Ws] {
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start();
        let mut alice = Remote::enter(&mut server, &home, scheme);
        assert_eq!(online(&server), ["Alice"], "{scheme:?}：在线名单里有她");

        // 朝西走，再转向北走
        for y_rot in [90.0, 180.0] {
            alice.c.game.player.y_rot = y_rot;
            alice.walk(&mut server);
            assert_eq!(person(&mut server, |g| g.player.y_rot), Some(y_rot), "{scheme:?}：朝向也跟着");
        }
    }
}

// remote-world / 自己走路 / 被传送
#[test]
fn 被传送() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    alice.settle(&mut server);
    // 近处；远处的区块要等服务器重新发
    for to in [DVec3::new(20.5, -54.0, -10.5), DVec3::new(300.5, -54.0, -200.5)] {
        alice.teleported(&mut server, to);
        // 之后接着自己走，两边还是一致
        alice.walk(&mut server);
    }
}

// remote-world / 自己走路 / 摔下来：客户端真的落下去
#[test]
fn 摔下来() {
    // 不用和平：和平每 20 刻回一点血
    let (dir, home) = (TempDir::server("gamemode=survival\ndifficulty=easy"), TempDir::new());
    let mut server = dir.start();
    // 掉的血只能是摔的，不能是怪打的
    server.execute_console("gamerule spawn_mobs false");
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    assert_eq!(alice.c.game.player.mode, GameMode::Survival, "前提：生存");
    let ground = alice.settle(&mut server);
    let health = |server: &mut DedicatedServer| person(server, |g| g.player.vitals.health).expect("Alice 不在服务器的世界里");
    assert_eq!((ground.y, health(&mut server)), (-60.0, 20.0), "前提：站在地面上，满血");

    let up = ground + DVec3::Y * 10.0;
    server.execute_console(&format!("tp Alice {:?} {:?} {:?}", up.x, up.y, up.z));
    assert_eq!(there(&mut server), up, "前提：tp 成了");
    // 血会慢慢回，所以看刚掉的那一刻
    let mut left = 20.0;
    alice.wait(&mut server, "落地掉血", |s, _| {
        left = health(s);
        left != 20.0
    });
    assert_eq!(left, 20.0 - 7.0, "从 10 格高落地掉 7 点");
    assert_eq!(alice.settle(&mut server).y, -60.0);
}

// ---------------------------------------------------------------- 离开服务器的世界

// remote-world / 离开服务器的世界 / 服务器关了
#[test]
fn 服务器关了() {
    for scheme in [Scheme::Quic, Scheme::Ws] {
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start();
        let mut alice = Remote::enter(&mut server, &home, scheme);
        alice.settle(&mut server);

        server.halt();
        let end = Instant::now() + LONG;
        while alice.c.replica.lost.is_none() {
            assert!(Instant::now() < end, "{scheme:?}：服务器停了，客户端一直不知道");
            alice.alone();
            nap();
        }
        assert_eq!(alice.c.replica.lost, Some(Component::translatable("multiplayer.disconnect.server_shutdown")), "{scheme:?}");
        // `App` 接着关世界，会再说一次离开
        alice.c.leave_server();
    }
}

// remote-world / 进服务器的世界 / 看到的方块和服务器一样（连着的时候改渲染距离，不用重连）
#[test]
fn 改渲染距离() {
    let (dir, home) = (TempDir::server("view-distance=8"), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    let sorted = |v: &mut dyn Iterator<Item = (i32, i32)>| v.collect::<std::collections::BTreeSet<_>>();
    // 手里的列正好是服务器该给的：多了少了都不行
    let seen = |alice: &mut Remote, server: &mut DedicatedServer, radius: i32| {
        alice.wait(server, &format!("手里正好是视距 {radius} 的列"), |_, r| {
            let want = world::wire::View { center: r.c.column(), radius };
            r.c.replica.chunk.radius == radius && sorted(&mut r.c.replica.chunk.columns()) == sorted(&mut want.columns())
        });
    };
    seen(&mut alice, &mut server, 4);

    // 变远、变近，超过服务器给的最多到 8
    for (set, radius) in [(7, 7), (3, 3), (20, 8), (5, 5)] {
        let options = crate::options::Options { render_distance: set, ..Default::default() };
        alice.st.set_view(set);
        alice.c.apply_options(&options);
        seen(&mut alice, &mut server, radius);
        // 再应用一次同样的，不会又发一遍
        let told = alice.c.local.connection.information().clone();
        alice.c.apply_options(&options);
        assert_eq!(*alice.c.local.connection.information(), told);
        assert_eq!(i32::from(told.view_distance), set);
    }
    assert_eq!(online(&server), ["Alice"], "一直是同一次连接");
}

// remote-world / 离开服务器的世界 / 自己离开、离开再进
#[test]
fn 离开再进() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    // 离出生的地方远远的，才看得出不是重新出生
    alice.teleported(&mut server, DVec3::new(60.5, -54.0, -40.5));
    let left = alice.walk(&mut server);
    alice.leave(&mut server);

    // 换一种连法也一样；第二次进来后不动就走，位置不能变
    for scheme in [Scheme::Ws, Scheme::Quic] {
        let mut alice = Remote::enter(&mut server, &home, scheme);
        assert_eq!(online(&server), ["Alice"], "{scheme:?}");
        let back = alice.settle(&mut server);
        assert!(back.distance(left) < CLOSE, "{scheme:?}：离开时在 {left}，再进来在 {back}");
        alice.leave(&mut server);
    }
}

// world-objects-sync / 物件由包更新 / 连着服务器时看得见
#[test]
fn 看得见展示框和盔甲架() {
    use sim::things::{Frame, Stand};
    for scheme in [Scheme::Quic, Scheme::Ws] {
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start();
        let mut alice = Remote::enter(&mut server, &home, scheme);
        let at = there(&mut server).floor() + DVec3::new(3.5, 0.0, 0.5);
        let frame = Frame { pos: at.floor().as_ivec3() + glam::IVec3::Y, dir: 5, glow: true, item: sim::item::Stack::named("compass", 1), rot: 3 };
        // 背后要有东西挂着，没有的话服务器每 10 刻查一次支撑，查到就拆掉
        set_block(&mut server, (frame.pos + glam::IVec3::Z).to_array(), "stone");
        let lv = &mut server.game_mut().lv;
        lv.frames.push(frame);
        lv.stands.push(Stand { pos: at, old: at, vel: DVec3::ZERO, yaw: 90.0, gear: [None; 3], hit: 0, on_ground: true, key: 0 });
        lv.tnt.push(sim::level::Tnt { pos: at + DVec3::Y * 40.0, old: at + DVec3::Y * 40.0, vel: DVec3::ZERO, fuse: 30000, barrel: false, key: 0 });
        // 引信很长：这里的刻比真的时间快得多，按平常的 80 刻，包还没到客户端就炸完了。看见以后再叫它炸

        alice.wait(&mut server, "三样都看得见", |_, r| {
            let lv = &r.c.game.lv;
            lv.frames.contains(&frame) && lv.stands.iter().any(|s| s.yaw == 90.0 && s.pos.distance(at) < CLOSE) && lv.tnt.len() == 1
        });
        server.game_mut().lv.frames.clear();
        server.game_mut().lv.stands.clear();
        server.game_mut().lv.tnt[0].fuse = 1;
        alice.wait(&mut server, "拿掉的、炸掉的都没了", |_, r| {
            let lv = &r.c.game.lv;
            lv.frames.is_empty() && lv.stands.is_empty() && lv.tnt.is_empty()
        });
    }
}

// world-objects-sync / 点绳结和奶桶走包 / 连着服务器时指得到奶桶
#[test]
fn 指得到奶桶() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    let at = there(&mut server) + DVec3::X * 2.0;
    server.game_mut().mobs.pails.push(sim::mob::farm::Pail::new(at, 2));
    alice.wait(&mut server, "准星读的那份里有奶桶", |_, r| r.c.game.mobs.pails.iter().any(|p| p.milk == 2 && p.id != 0));
    server.game_mut().mobs.pails.clear();
    alice.wait(&mut server, "拿掉以后没了", |_, r| r.c.game.mobs.pails.is_empty());
}

// ---------------------------------------------------------------- 轻松建造（openspec 变更 effortless-net）

impl Remote {
    /// 看着 `x_rot` 那么低的地方按一下 `act`，走几刻让它点完、发出去。
    fn eff_click(&mut self, server: &mut DedicatedServer, act: Act, x_rot: f32) {
        self.eff_click_at(server, act, [0.0, x_rot]);
    }

    fn eff_click_at(&mut self, server: &mut DedicatedServer, act: Act, turn: [f32; 2]) {
        [self.c.game.player.y_rot, self.c.game.player.x_rot] = turn;
        self.frame(server);
        self.c.act(act, true);
        self.c.act(act, false);
        (0..3).for_each(|_| self.frame(server));
    }

    /// 准备好的 Alice：服务器上这个模式，手里拿着 `n` 个石头，两边都看见了。
    fn builder(server: &mut DedicatedServer, home: &TempDir, scheme: Scheme, mode: GameMode, n: u8) -> Remote {
        let mut alice = Remote::enter(server, home, scheme);
        alice.settle(server);
        server.execute_console(&format!("gamemode {} Alice", if mode == GameMode::Creative { "creative" } else { "survival" }));
        let stone = sim::item::Stack::named("stone", n);
        person(server, |g| (g.inv.items, g.inv.selected) = ({ let mut i = [None; 36]; i[0] = stone; i }, 0));
        alice.wait(server, "模式和石头都到了", |_, r| r.c.game.player.mode == mode && r.c.game.inv.items[0] == stone && r.c.game.inv.selected == 0);
        // 直线，只沿着地面（不然会照视线选成竖着的）
        let line = crate::effortless::shape::Mode::Line;
        alice.c.eff_cfg.features[line.index()].line_direction = 1;
        alice.c.eff.set_mode(line);
        alice
    }

    /// 聊天栏里要出的那几行的语言键。
    fn eff_chat(&mut self) -> Vec<String> {
        let out = std::mem::take(&mut self.c.eff.out);
        out.into_iter().filter_map(|o| if let crate::effortless::Out::Chat(l) = o { Some(l) } else { None }).flat_map(|l| l.0.into_iter().map(|p| p.0)).collect()
    }
}

/// 服务器上脚下附近的石头。
fn stones(server: &DedicatedServer, around: DVec3) -> Vec<[i32; 3]> {
    let c = around.floor().as_ivec3();
    let all = (-3..=3).flat_map(|x| (0..3).flat_map(move |y| (-12..=12).map(move |z| [c.x + x, c.y + y, c.z + z])));
    all.filter(|p| server.block(p[0], p[1], p[2]) == Some(id("stone"))).collect()
}

fn 联机放一排(scheme: Scheme) {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::builder(&mut server, &home, scheme, GameMode::Survival, 20);
    let at = there(&mut server);
    assert!(stones(&server, at).is_empty(), "前提：周围没有石头");

    alice.eff_click(&mut server, Act::Use, 45.0);
    assert!(alice.c.eff.building(), "前提：点了第一下");
    assert!(stones(&server, at).is_empty(), "点第一下不放");
    // 往侧面看着拉开，沿 x 放一排
    alice.eff_click_at(&mut server, Act::Use, [60.0, 20.0]);
    alice.wait(&mut server, "服务器放好了", |s, _| !stones(s, at).is_empty());
    let row = stones(&server, at);
    assert!(row.len() >= 3 && row.iter().all(|p| p[1..] == row[0][1..]), "应是一排：{row:?}");
    let left = 20 - row.len() as u8;
    assert_eq!(person(&mut server, |g| g.inv.items[0].map(|s| s.count)), Some(Some(left)), "放几个用几个");
    alice.wait(&mut server, "客户端看见了，手里也少了", |_, r| {
        row.iter().all(|&p| r.block(p) == Some(id("stone"))) && r.c.game.inv.items[0].map(|s| s.count) == Some(left)
    });
}

// mod-payloads / 轻松建造的动作走消息 / 联机放一排
#[test]
fn 联机放一排_quic() {
    联机放一排(Scheme::Quic);
}

// mod-payloads / 轻松建造的动作走消息 / 联机放一排
#[test]
fn 联机放一排_ws() {
    联机放一排(Scheme::Ws);
}

// mod-payloads / 轻松建造的动作走消息 / 联机撤销和重做
#[test]
fn 联机撤销和重做() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::builder(&mut server, &home, Scheme::Quic, GameMode::Creative, 1);
    let at = there(&mut server);
    alice.eff_click(&mut server, Act::Use, 45.0);
    alice.eff_click(&mut server, Act::Use, 20.0);
    alice.wait(&mut server, "放好了", |s, _| !stones(s, at).is_empty());
    let row = stones(&server, at);
    alice.eff_chat();

    let history = |alice: &mut Remote, server: &mut DedicatedServer, redo: bool| {
        let Remote { c, st, lod, .. } = alice;
        c.eff_history(redo, &mut WorldEdit(st, lod));
        let mut said = Vec::new();
        alice.wait(server, "服务器说了结果", |_, _| true);
        while said.is_empty() {
            said = alice.eff_chat();
            alice.wait(server, "再走一刻", |_, _| true);
        }
        said
    };
    let said = history(&mut alice, &mut server, false);
    assert!(said.iter().any(|k| k == "effortless.message.history.server.undo"), "{said:?}");
    assert!(stones(&server, at).is_empty(), "撤掉了");
    let said = history(&mut alice, &mut server, false);
    assert!(said.iter().any(|k| k == "effortless.history.nothing_to_undo"), "{said:?}");
    let said = history(&mut alice, &mut server, true);
    assert!(said.iter().any(|k| k == "effortless.message.history.server.redo"), "{said:?}");
    assert_eq!(stones(&server, at), row, "又放回来了");
}

// mod-payloads / 轻松建造的动作走消息 / 联机复制和粘贴
#[test]
fn 联机复制和粘贴() {
    use crate::effortless::Snapshot;
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::builder(&mut server, &home, Scheme::Quic, GameMode::Creative, 1);
    let at = there(&mut server);
    alice.c.eff.set_clip(true);
    let stairs = world::blocks::reg().parse("oak_stairs[facing=west]").expect("应有朝西的楼梯");
    alice.c.eff.snapshot = Snapshot::new(String::new(), 0, vec![(glam::IVec3::ZERO, id("stone")), (glam::IVec3::Y, stairs), (glam::IVec3::X * 2, id("gold_block"))]);
    alice.eff_click(&mut server, Act::Use, 45.0);
    alice.wait(&mut server, "贴上了", |s, _| stones(s, at).len() == 1);
    let p = stones(&server, at)[0];
    assert_eq!((server.block(p[0], p[1] + 1, p[2]), server.block(p[0] + 2, p[1], p[2])), (Some(stairs), Some(id("gold_block"))));

    // 复制在自己这边做：看着刚贴的那一块点两下，剪贴板里有它；服务器的历史里还是只有粘贴那一次
    alice.wait(&mut server, "自己也看见了", |_, r| r.block(p) == Some(id("stone")));
    alice.c.eff.snapshot = Snapshot::default();
    alice.eff_click(&mut server, Act::Attack, 45.0);
    alice.eff_click(&mut server, Act::Attack, 45.0);
    assert!(!alice.c.eff.snapshot.is_empty(), "复制到了");
    let Remote { c, st, lod, .. } = &mut alice;
    c.eff_history(false, &mut WorldEdit(st, lod));
    alice.wait(&mut server, "撤掉的是粘贴", |s, _| stones(s, at).is_empty());
}

// mod-payloads / 轻松建造的动作走消息 / 转身就放
#[test]
fn 轻松建造转身就放() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::builder(&mut server, &home, Scheme::Quic, GameMode::Creative, 1);
    let stairs = sim::item::Stack::named("oak_stairs", 1);
    person(&mut server, |g| g.inv.items[0] = stairs);
    alice.wait(&mut server, "手里换成楼梯", |_, r| r.c.game.inv.items[0] == stairs);
    alice.c.eff.set_mode(crate::effortless::shape::Mode::Single);
    (alice.c.game.player.y_rot, alice.c.game.player.x_rot) = (90.0, 45.0);
    alice.c.act(Act::Use, true);
    alice.c.act(Act::Use, false);
    assert_eq!(person(&mut server, |g| g.player.y_rot), Some(0.0), "前提：服务器还不知道转身了");
    let west = world::blocks::reg().parse("oak_stairs[facing=west]");
    let at = there(&mut server).floor().as_ivec3();
    alice.wait(&mut server, "放出来的朝西", |s, _| (-4..0).any(|x| s.block(at.x + x, at.y, at.z) == west));
}

// remote-world / 进服务器的世界：时间由服务器说。客户端停了一阵（等区块、卡住），之后对得回来
#[test]
fn 停了一阵时间补得回来() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    let behind = |s: &DedicatedServer, r: &Remote| s.game().time.now() - r.c.replica.level.clock.now();
    alice.wait(&mut server, "先对上", |s, r| behind(s, r).abs() <= 5.0);
    // 不到下一次对时，客户端不知道
    (0..100).for_each(|_| server.tick());
    assert!(behind(&server, &alice) > 50.0, "前提：落下了一截");
    alice.wait(&mut server, "又对上了", |s, r| behind(s, r).abs() <= 5.0);
}

// ---------------------------------------------------------------- 刻速

/// 两边世界的刻数：服务器的、客户端手里的。
fn times(server: &DedicatedServer, r: &Remote) -> (i64, i64) {
    (server.game().lv.time as i64, r.c.replica.level.game_time)
}

// commands-world-rules / 联机时的刻速 / 客户端跟着慢下来
#[test]
fn 刻速低于二十() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    let count = |r: &mut Remote| {
        let before = r.c.game.ticks;
        (0..20).for_each(|_| r.alone());
        r.c.game.ticks - before
    };
    assert!((19..=21).contains(&count(&mut alice)), "前提：平常 1 秒 20 刻");
    server.execute_console("tick rate 10");
    alice.wait(&mut server, "客户端知道了", |_, r| r.c.replica.level.tick_rate.rate() == 10.0);
    // 头一刻可能还照原来的长短
    alice.alone();
    let n = count(&mut alice);
    assert!((9..=11).contains(&n), "1 秒走了 {n} 刻");
}

// commands-world-rules / 联机时的刻速 / 冻结和走几刻
#[test]
fn 冻结和走几刻() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    alice.settle(&mut server);
    server.execute_console("tick freeze");
    let start = server.game().lv.time as i64;
    alice.wait(&mut server, "客户端也停了", |s, r| r.c.replica.level.tick_rate.is_frozen() && times(s, r) == (start, start));
    let from = alice.pos();
    let to = alice.walk(&mut server);
    assert!((to - from).length() > 0.5, "冻结着人照常走，走了 {}", (to - from).length());
    assert_eq!(times(&server, &alice), (start, start), "走路的时候世界没动");

    server.execute_console("tick step 5");
    alice.wait(&mut server, "两边都多了 5", |s, r| times(s, r) == (start + 5, start + 5));
    (0..20).for_each(|_| alice.frame(&mut server));
    assert_eq!(times(&server, &alice), (start + 5, start + 5), "走完又停下");
}

// commands-world-rules / 联机时的刻速 / 冻结以后才进来
#[test]
fn 冻结以后才进来() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    server.execute_console("tick rate 10");
    server.execute_console("tick freeze");
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    (0..10).for_each(|_| alice.frame(&mut server));
    let t = &alice.c.replica.level.tick_rate;
    assert_eq!((t.rate(), t.is_frozen()), (10.0, true));
    let (a, b) = times(&server, &alice);
    assert_eq!(a, b);
}

// ---------------------------------------------------------------- 世界边界

// net-hud / 世界边界发给客户端 / 联机时被挡住
#[test]
fn 边界挡住自己() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    let from = alice.settle(&mut server);
    server.execute_console(&format!("worldborder center {} {}", from.x, from.z));
    // 他站在一格正中，这么宽四条边都落在整格上：墙是往外取整的
    server.execute_console("worldborder set 9");
    alice.wait(&mut server, "边界到了", |_, r| r.c.game.lv.border.size() == 9.0);
    let told = alice.c.replica.position.teleport;
    alice.c.act(Act::Forward, true);
    (0..60).for_each(|_| alice.frame(&mut server));
    let at = alice.pos();
    let away = (at - from).abs().max_element();
    assert!((3.0..5.0).contains(&away), "走到边上停下，走了 {away}");
    assert!(alice.c.game.lv.border.bounds().has(at.x, at.z), "还在里面：{at}");
    assert_eq!(alice.c.replica.position.teleport, told, "没有被拉回");
}
