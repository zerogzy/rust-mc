//! 一个人每秒收多少字节：旁边有人走路、有生物走动、有机器在跑（openspec 变更 net-compact）。
//! 用法：`traffic_bench [每项几秒，默认 8]`。走真的 QUIC，按真的节奏，每 50 毫秒一刻。
//!
//! "线上"是传输层实际收到的字节（UDP 负载，含确认和加密）；各种包的字节是压缩以前的内容。

// 连 engine.dll：和装进来的模组用同一份引擎（openspec 变更 mod-dll，design.md D1）
use engine as _;

use std::collections::BTreeMap;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::DVec3;
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chunk::{ClientboundChunkBatchFinished, ServerboundChunkBatchReceived};
use protocol::game::player::{ClientboundPlayerPosition, Input, ServerboundAcceptTeleportation, ServerboundWalk};
use protocol::{ClientConnection, ClientEvent, ClientOptions, ConnectionProtocol, HANDSHAKE_VERSION, PacketFlow, ProtocolInfo, Protocols, Received};
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::mob::Kind;
use sim::player::GameMode;

const TICK: Duration = Duration::from_millis(50);
const COWS: usize = 20;
/// 太阳能发电机连着能量立方、烤着东西的营火，各几个。
const EACH: i32 = 4;

struct Client {
    name: &'static str,
    inner: ClientConnection,
    /// 最后一次传送：编号、位置。
    at: Option<(i32, [f64; 3])>,
    seq: i32,
    got: Vec<Received>,
}

impl Client {
    fn join(server: &mut DedicatedServer, net: &Net, name: &'static str) -> Client {
        let addr = server.quic_addr().expect("QUIC");
        let address = Address { scheme: Scheme::Quic, host: addr.ip().to_string(), port: addr.port(), path: "".into() };
        let mut pending = net.connect(vec![Target { address, auth: ServerAuth::Insecure }], ClientConfig::new(HANDSHAKE_VERSION));
        let connection = pending.wait_timeout(Duration::from_secs(20)).expect("一直没有结果").expect("连接");
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).expect("包表"), ClientOptions::new(name));
        let mut c = Client { name, inner, at: None, seq: 0, got: Vec::new() };
        let end = Instant::now() + Duration::from_secs(30);
        while c.at.is_none() {
            assert!(Instant::now() < end, "{name} 进不去");
            server.tick();
            c.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        c
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let from = self.got.len();
        self.inner.process(&mut self.got, |got: &mut Vec<Received>, e| match e {
            ClientEvent::Packet(p) => got.push(p),
            ClientEvent::Bundle(all) => got.extend(all),
            ClientEvent::Disconnected { reason, .. } => panic!("断开：{reason:?}"),
            ClientEvent::Joined { .. } | ClientEvent::Reconfiguring => {}
        });
        for p in &self.got[from..] {
            if let Some(t) = p.get::<ClientboundPlayerPosition>() {
                let c = &t.change;
                let [x, y, z] = c.position;
                self.at = Some((t.id, c.position));
                let _ = self.inner.send(ServerboundAcceptTeleportation { id: t.id, x, y, z, y_rot: c.y_rot, x_rot: c.x_rot });
            } else if p.is::<ClientboundChunkBatchFinished>() {
                let _ = self.inner.send(ServerboundChunkBatchReceived { desired_chunks_per_tick: 64.0 });
            }
        }
    }

    /// 照走路的速度来回走，边走边慢慢转头。
    fn walk(&mut self, t: u32) {
        let (teleport, [x, y, z]) = self.at.expect("进来了");
        self.seq += 1;
        let _ = self.inner.send(ServerboundWalk {
            teleport,
            seq: self.seq,
            x: x + stroll(t),
            y,
            z,
            y_rot: t as f32 * 1.3,
            x_rot: 10.0,
            on_ground: true,
            horizontal_collision: false,
            input: Input { forward: true, ..Default::default() },
            crawl: false,
        });
    }
}

/// 第 `t` 刻离起点多远：走 40 刻，回头。
fn stroll(t: u32) -> f64 {
    let n = t % 80;
    n.min(80 - n) as f64 * 0.2159
}

fn on<R>(server: &mut DedicatedServer, name: &str, f: impl FnOnce(&mut game::Game) -> R) -> R {
    let g = server.game_mut();
    let id = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == name) == Some(true)).expect("在世界里");
    g.as_player(id, f).expect("在世界里")
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let seconds = match (args.next().map(|a| a.parse::<u32>()), args.next()) {
        (None, _) => 8,
        (Some(Ok(n)), None) if n > 0 => n,
        _ => {
            eprintln!("用法：traffic_bench [每项几秒]");
            return ExitCode::from(2);
        }
    };
    let dir = std::env::temp_dir().join(format!("rmc-test-traffic-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let config = "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=0\nwhite-list=false\nlevel-type=minecraft:flat\nlevel-seed=42\nview-distance=6\nspawn-protection=0\n";
    std::fs::write(dir.join("server.properties"), config).expect("写配置");
    bench(&dir, seconds);
    std::fs::remove_dir_all(&dir).expect("删临时目录");
    ExitCode::SUCCESS
}

fn bench(dir: &std::path::Path, seconds: u32) {
    let mut server = DedicatedServer::start(dir, Tuning { log: false, ..Default::default() }, WorldSetup::plain()).expect("起服务器");
    let net = Net::new(NetConfig::default()).expect("网络");
    let mut clients = [Client::join(&mut server, &net, "Still"), Client::join(&mut server, &net, "Walker")];
    for c in ["gamerule spawn_mobs false", "gamerule advance_weather false", "time set noon"] {
        server.execute_console(c);
    }
    let home = DVec3::from(clients[0].at.expect("进来了").1);
    for c in &clients {
        on(&mut server, c.name, |g| g.player.set_mode(GameMode::Creative));
    }
    server.game_mut().mobs.freeze = true;
    let info = Protocols::game(Arc::default()).expect("包表").get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);

    // 区块、出生这些发完
    run(&mut server, &mut clients, 60, |_, _, _| {});
    println!("| 场面 | 线上 下行 字节/秒 | 走的人 上行 字节/秒 |\n|---|---|---|");
    let ticks = seconds * 20;
    let mut tables = Vec::new();
    let mut measure = |what: &'static str, server: &mut DedicatedServer, clients: &mut [Client; 2], each: &mut dyn FnMut(&mut DedicatedServer, &mut [Client; 2], u32)| {
        run(server, clients, 20, &mut *each);
        clients.iter_mut().for_each(|c| c.got.clear());
        let before = [clients[0].inner.handle().transport().stats(), clients[1].inner.handle().transport().stats()];
        run(server, clients, ticks, |s, c, t| each(s, c, t + 20));
        let down = clients[0].inner.handle().transport().stats().bytes_received - before[0].bytes_received;
        let up = clients[1].inner.handle().transport().stats().bytes_sent - before[1].bytes_sent;
        println!("| {what} | {} | {} |", down / seconds as u64, up / seconds as u64);
        tables.push((what, by_type(&info, &clients[0].got)));
    };
    measure("都站着", &mut server, &mut clients, &mut |_, _, _| {});
    measure("一个人在旁边走", &mut server, &mut clients, &mut |_, c, t| c[1].walk(t));

    let from = home + DVec3::new(-10.0, 0.0, 6.0);
    let cows: Vec<(u32, DVec3)> = (0..COWS)
        .map(|i| {
            let p = from + DVec3::new((i % 10) as f64 * 2.0, 0.0, (i / 10) as f64 * 3.0);
            (server.game_mut().mobs.spawn(Kind::Cow, p, false, false), p)
        })
        .collect();
    measure("二十头牛在走", &mut server, &mut clients, &mut |s, _, t| {
        for (i, (id, p)) in cows.iter().enumerate() {
            let m = s.game_mut().mobs.list.iter_mut().find(|m| m.id == *id).expect("在");
            m.pos = *p + DVec3::new(0.0, 0.0, stroll(t + i as u32 * 3));
            (m.yaw, m.head) = (t as f32 * 0.7 + i as f32, t as f32 * 0.9);
        }
    });
    server.game_mut().mobs.list.clear();

    let base = home.floor().as_ivec3();
    let mut fires = Vec::new();
    for i in 0..EACH {
        let p = base + glam::IVec3::new(i * 2 - 4, 0, -6);
        for (q, block) in [(p, "ultimate_energy_cube[facing=down]"), (p + glam::IVec3::Y, "solar_generator[facing=north]"), (p + glam::IVec3::new(0, 0, 3), "campfire")] {
            let out = server.execute_console(&format!("setblock {} {} {} {block}", q.x, q.y, q.z));
            assert!(server.block(q.x, q.y, q.z).is_some_and(|b| b != world::AIR), "{block} 没放上：{out:?}");
        }
        fires.push(p + glam::IVec3::new(0, 0, 3));
    }
    measure("四台太阳能、四个能量立方在跑", &mut server, &mut clients, &mut |_, _, _| {});
    measure("再加四个烤着牛肉的营火", &mut server, &mut clients, &mut |s, _, _| {
        for p in &fires {
            let b = s.game_mut().lv.entities.entry(*p).or_default();
            if b.items.iter().all(Option::is_none) {
                b.items = vec![sim::item::Stack::named("beef", 1); 4];
                (b.data, b.total) = ([0; 4], [600; 4]);
            }
        }
    });
    for (what, table) in tables {
        println!("\n{what}，各种包（压缩以前）：\n\n| 包 | 个/秒 | 字节/秒 | 平均一个 |\n|---|---|---|---|");
        for (name, (n, bytes)) in table {
            println!("| `{name}` | {:.1} | {:.0} | {:.0} |", n as f64 / seconds as f64, bytes as f64 / seconds as f64, bytes as f64 / n as f64);
        }
    }
}

/// 走 `ticks` 刻，一刻 50 毫秒。
fn run(server: &mut DedicatedServer, clients: &mut [Client; 2], ticks: u32, mut each: impl FnMut(&mut DedicatedServer, &mut [Client; 2], u32)) {
    let mut next = Instant::now();
    for t in 0..ticks {
        each(server, clients, t);
        server.tick();
        clients.iter_mut().for_each(Client::step);
        next += TICK;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}

fn by_type(info: &ProtocolInfo, got: &[Received]) -> Vec<(String, (usize, usize))> {
    let mut out: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for p in got {
        let e = out.entry(p.packet_type.to_string()).or_default();
        e.0 += 1;
        e.1 += info.encode(&*p.packet).map_or(0, |b| b.len());
    }
    let mut out: Vec<_> = out.into_iter().collect();
    out.sort_by_key(|(_, (_, bytes))| std::cmp::Reverse(*bytes));
    out
}
