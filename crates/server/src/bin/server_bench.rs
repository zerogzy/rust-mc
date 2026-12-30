//! 专用服务器的性能数字，两种用法，各约一分钟：
//!
//! - `server_bench [每项几次，默认 10]`：从连上到进游戏多久、一刻多久。
//! - `server_bench tick [几刻，默认 2000]`：四种场面里一刻的各段各花多久（openspec 变更 parallel-tick 1.2）。

// 连 engine.dll：和装进来的模组用同一份引擎（openspec 变更 mod-dll，design.md D1）
use engine as _;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use net::netsim::{Conditions, TcpRelay, UdpRelay};
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chunk::{ClientboundChunkBatchFinished, ServerboundChunkBatchReceived};
use protocol::game::login::ClientboundLogin;
use protocol::{ClientConnection, ClientEvent, ClientHooks, ClientOptions, HANDSHAKE_VERSION, Protocols};
use server::{DedicatedServer, Tuning, WorldSetup};

const LOCAL: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

struct NoHooks;
impl ClientHooks for NoHooks {}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (phases, count) = match args[..] {
        [] => (false, Ok(10)),
        ["tick"] => (true, Ok(2000)),
        ["tick", n] => (true, n.parse::<usize>()),
        [n] => (false, n.parse()),
        _ => (false, "".parse()),
    };
    let Some(count) = count.ok().filter(|&n| n > 0) else {
        eprintln!("用法：server_bench [每项几次]\n      server_bench tick [几刻]");
        return ExitCode::from(2);
    };
    let jar = assets::find_jar(None);
    // 有官方 jar 就用原版地形
    println!("地形：{}", if jar.is_some() { "minecraft:normal" } else { "minecraft:flat" });
    if phases {
        for scene in SCENES {
            in_world(&jar, |dir, setup| measure(dir, setup, scene, count));
        }
    } else {
        in_world(&jar, |dir, setup| bench(dir, count, setup));
    }
    ExitCode::SUCCESS
}

/// 在一个新世界的目录里做，做完删掉。
fn in_world(jar: &Option<std::path::PathBuf>, work: impl FnOnce(&std::path::Path, WorldSetup)) {
    let dir = std::env::temp_dir().join(format!("rmc-test-server-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let kind = if jar.is_some() { "minecraft:normal" } else { "minecraft:flat" };
    let config = format!("server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=0\nwhite-list=false\nlevel-type={kind}\nlevel-seed=42\nmax-players=200\npause-when-empty-seconds=0\n");
    std::fs::write(dir.join("server.properties"), config).expect("写配置");
    work(&dir, WorldSetup { jar: jar.clone(), ..WorldSetup::plain() });
    std::fs::remove_dir_all(&dir).expect("删临时目录");
}

/// `tick` 量的一种场面。
struct Scene {
    name: &'static str,
    people: usize,
    prepare: fn(&mut DedicatedServer),
}

const SCENES: [Scene; 4] = [
    Scene { name: "一个人", people: 1, prepare: |_| {} },
    Scene { name: "八个人，相隔 1000 格", people: 8, prepare: |_| {} },
    Scene { name: "一个人，加 500 只生物", people: 1, prepare: herd },
    Scene { name: "一个人，加一片农场、100 个漏斗、100 个熔炉", people: 1, prepare: farm },
];

/// 一只一只摆在第一个人周围 40 格里的地面上。都不吃别的动物，只数不会越量越少。
fn herd(server: &mut DedicatedServer) {
    use sim::mob::Kind;
    const KINDS: [Kind; 4] = [Kind::Cow, Kind::Sheep, Kind::Pig, Kind::Chicken];
    for i in 0..500 {
        let (x, z) = ((i % 25) as i32 * 3 - 36, (i / 25) as i32 * 4 - 38);
        let at = glam::DVec3::new(x as f64 + 0.5, ground(server, x, z), z as f64 + 0.5);
        server.game_mut().mobs.spawn(KINDS[i % KINDS.len()], at, false, false);
    }
}

/// 空中的一块地：65 × 65 的小麦，每 9 行一条水；上面一层是 100 个熔炉，各有一个装满粗铁的漏斗往里送。
fn farm(server: &mut DedicatedServer) {
    let mut run = |line: String| server.execute_console(&line).join(" ");
    run("fill -32 199 -32 32 199 32 stone".into());
    for z in -32..=32 {
        if z % 9 == 0 {
            run(format!("fill -32 200 {z} 32 200 {z} water"));
        } else {
            run(format!("fill -32 200 {z} 32 200 {z} farmland[moisture=7]"));
            run(format!("fill -32 201 {z} 32 201 {z} wheat"));
        }
    }
    let machines = || (0..100).map(|i| (i % 10 * 3 - 15, i / 10 * 3 - 15));
    for (x, z) in machines() {
        run(format!("setblock {x} 206 {z} furnace"));
        run(format!("setblock {x} 207 {z} hopper"));
        run(format!("item replace block {x} 206 {z} container.1 with coal 64"));
        for slot in 0..5 {
            run(format!("item replace block {x} 207 {z} container.{slot} with raw_iron 64"));
        }
    }
    for _ in 0..40 {
        server.tick();
    }
    // 没摆对就没有东西可量
    let lit = machines().filter(|&(x, z)| server.game().lv.entities.get(&glam::IVec3::new(x, 206, z)).is_some_and(|b| b.data[0] > 0)).count();
    assert_eq!(lit, 100, "烧着的熔炉");
    let wheat = world::id_of("wheat").expect("小麦");
    let block = |id| world::reg().state(id).block;
    let grown = server.block(1, 201, 1).map(block);
    assert_eq!(grown, Some(block(wheat)), "地里种的");
}

/// 这一列最高的方块上面。
fn ground(server: &DedicatedServer, x: i32, z: i32) -> f64 {
    let top = (0..200).rev().find(|&y| server.block(x, y, z).is_some_and(|b| b != world::AIR));
    top.expect("这一列加载好了") as f64 + 1.0
}

/// 一种场面走 `ticks` 刻，打印一刻的各段。
fn measure(dir: &std::path::Path, setup: WorldSetup, scene: Scene, ticks: usize) {
    let mut server = DedicatedServer::start(dir, Tuning { log: false, ..Default::default() }, setup).expect("起服务器");
    let net = Net::new(NetConfig::default()).expect("网络");
    let quic = server.quic_addr().expect("QUIC");
    let mut clients: Vec<ClientConnection> = (0..scene.people).map(|n| join(&mut server, &net, Scheme::Quic, quic, &format!("Bench{n}")).0).collect();
    let mut settle = |server: &mut DedicatedServer| {
        for _ in 0..400 {
            server.tick();
            clients.iter_mut().for_each(listen);
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    spread(&mut server, sim::player::GameMode::Spectator, |_, _| 120.0);
    settle(&mut server);
    // 创造：周围照样生成生物，又打不死
    spread(&mut server, sim::player::GameMode::Creative, |server, x| ground(server, x, 0));
    (scene.prepare)(&mut server);
    settle(&mut server);

    let mut spent: Vec<(&'static str, Vec<f32>)> = Vec::new();
    let mut note = |name, nanos: u64| {
        let i = spent.iter().position(|s| s.0 == name).unwrap_or_else(|| {
            spent.push((name, Vec::new()));
            spent.len() - 1
        });
        spent[i].1.push(nanos as f32 / 1e3);
    };
    for _ in 0..ticks {
        let start = Instant::now();
        server.tick();
        let all = start.elapsed().as_nanos() as u64;
        let g = server.game();
        let world = g.lv.tick.last_nanos();
        let mut inside = 0;
        for (name, nanos) in g.lv.laps.iter().chain(g.mobs.laps.iter()) {
            note(name, nanos);
            inside += nanos;
        }
        note("game: rest", world.saturating_sub(inside));
        note("server: rest", all.saturating_sub(world));
        note("total", all);
        clients.iter_mut().for_each(listen);
    }
    let whole = profile::Dist::of(&spent.iter().find(|s| s.0 == "total").expect("量过").1).avg;
    println!("\n{}，{ticks} 刻，量完时有 {} 只生物。微秒：\n\n| 段 | 平均 | 占一刻 | 中位 | 99% |\n|---|---|---|---|---|", scene.name, server.game().mobs.list.len());
    for (name, v) in &spent {
        let d = profile::Dist::of(v);
        println!("| {name} | {:.1} | {:.1}% | {:.1} | {:.1} |", d.avg, d.avg / whole * 100.0, d.p50, d.p99);
    }
    server.halt();
}

/// 各人换模式，站到相隔 1000 格的地方；`y` 给出那里（x, 0）的高度。
fn spread(server: &mut DedicatedServer, mode: sim::player::GameMode, y: impl Fn(&DedicatedServer, i32) -> f64) {
    for (n, id) in server.game().ids().into_iter().enumerate() {
        let x = n as i32 * 1000;
        let at = glam::DVec3::new(x as f64, y(server, x), 0.0);
        server.game_mut().as_player(id, |g| {
            g.player.set_mode(mode);
            (g.player.pos, g.player.old_pos) = (at, at);
            g.moved(sim::commands::Turn::KEEP);
        });
    }
}

fn bench(dir: &std::path::Path, rounds: usize, setup: WorldSetup) {
    let mut server = DedicatedServer::start(dir, Tuning { log: false, ..Default::default() }, setup).expect("起服务器");
    let net = Net::new(NetConfig::default()).expect("网络");
    let bad = Conditions { delay: Duration::from_millis(100), loss: 0.05, ..Default::default() };
    let quic = server.quic_addr().expect("QUIC");
    let ws = server.ws_addr().expect("WebSocket");
    let bad_quic = UdpRelay::start(quic, bad.clone()).expect("中继");
    let bad_ws = TcpRelay::start(ws, Conditions { seed: 2, ..bad }).expect("中继");

    println!("从开始连到收到 login 包，毫秒，{rounds} 次（服务器每 50 毫秒一刻，客户端每 1 毫秒推进一次）：");
    println!("| 线路 | 中位 | 最慢 |\n|---|---|---|");
    let lines: [(&str, Scheme, SocketAddr); 4] = [
        ("QUIC 直连", Scheme::Quic, quic),
        ("WebSocket 直连", Scheme::Ws, ws),
        ("QUIC，100 毫秒、丢 5%", Scheme::Quic, bad_quic.addr()),
        ("WebSocket，100 毫秒、丢 5%", Scheme::Ws, bad_ws.addr()),
    ];
    for (name, scheme, addr) in lines {
        let mut times: Vec<f64> = (0..rounds).map(|_| join(&mut server, &net, scheme, addr, "Bench").1).collect();
        times.sort_by(f64::total_cmp);
        println!("| {name} | {:.0} | {:.0} |", times[rounds / 2], times[rounds - 1]);
    }

    println!("\n一刻多少微秒，2000 刻，各人相隔 1000 格、周围加载好了站着不动：\n\n| 在线 | 中位 | 99% | 加载用了几秒 |\n|---|---|---|---|");
    let mut clients: Vec<ClientConnection> = Vec::new();
    for online in [0, 1, 10] {
        while clients.len() < online {
            let name = format!("Bench{}", clients.len());
            clients.push(join(&mut server, &net, Scheme::Quic, quic, &name).0);
        }
        // 上一项的人离开（经坏线路的要等一会儿）、各人的广播都处理完再量
        let end = Instant::now() + Duration::from_secs(20);
        let mut settled = 0;
        while settled < 20 {
            assert!(Instant::now() < end, "在线 {}，应该是 {online}", server.online().len());
            server.tick();
            settled = if server.online().len() == online { settled + 1 } else { 0 };
            std::thread::sleep(Duration::from_millis(5));
        }
        let g = server.game_mut();
        for (n, id) in g.ids().into_iter().enumerate() {
            g.as_player(id, |g| {
                g.player.set_mode(sim::player::GameMode::Spectator);
                let at = glam::DVec3::new(n as f64 * 1000.0, 120.0, 0.0);
                (g.player.pos, g.player.old_pos) = (at, at);
                g.moved(sim::commands::Turn::KEEP);
            });
        }
        // 生成、算光照、发完区块；再走 100 刻，让最后几批发出去
        let (start, mut after) = (Instant::now(), 0);
        while after < 100 {
            server.tick();
            clients.iter_mut().for_each(listen);
            after += (after > 0 || server.loaded()) as i32;
            assert!(start.elapsed() < Duration::from_secs(600), "在线 {online}：十分钟还没加载好");
            std::thread::sleep(Duration::from_millis(10));
        }
        let loading = start.elapsed().as_secs_f64();
        let mut ticks: Vec<f64> = (0..2000)
            .map(|_| {
                let start = Instant::now();
                server.tick();
                let spent = start.elapsed().as_secs_f64() * 1e6;
                clients.iter_mut().for_each(listen);
                spent
            })
            .collect();
        ticks.sort_by(f64::total_cmp);
        println!("| {online} | {:.1} | {:.1} | {loading:.0} |", ticks[1000], ticks[1980]);
    }
}

/// 收包，区块收完一批就要下一批。
fn listen(c: &mut ClientConnection) {
    c.tick(&mut NoHooks);
    let mut batches = 0;
    c.process(&mut (), |_, e| batches += matches!(&e, ClientEvent::Packet(p) if p.is::<ClientboundChunkBatchFinished>()) as usize);
    for _ in 0..batches {
        let _ = c.send(ServerboundChunkBatchReceived { desired_chunks_per_tick: 64.0 });
    }
}

/// 进一次游戏，返回连接和用了多少毫秒。
fn join(server: &mut DedicatedServer, net: &Net, scheme: Scheme, addr: SocketAddr, name: &str) -> (ClientConnection, f64) {
    let start = Instant::now();
    let path = if let Scheme::Ws = scheme { "/" } else { "" };
    let address = Address { scheme, host: LOCAL.to_string(), port: addr.port(), path: path.into() };
    let mut config = ClientConfig::new(HANDSHAKE_VERSION);
    config.quic_timeout = Duration::from_secs(20);
    config.ws_timeout = Duration::from_secs(20);
    let mut pending = net.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
    let protocols = Protocols::game(Arc::default()).expect("包表");
    let mut client: Option<ClientConnection> = None;
    let mut next_tick = start;
    loop {
        if Instant::now() >= next_tick {
            server.tick();
            next_tick += Duration::from_millis(50);
        }
        if let Some(r) = pending.try_take() {
            client = Some(ClientConnection::new(r.expect("连接"), protocols.clone(), ClientOptions::new(name)));
        }
        if let Some(c) = &mut client {
            c.tick(&mut NoHooks);
            let mut joined = false;
            c.process(&mut (), |_, e| {
                joined |= matches!(&e, ClientEvent::Packet(p) if p.is::<ClientboundLogin>());
            });
            if joined {
                return (client.expect("刚用过"), start.elapsed().as_secs_f64() * 1e3);
            }
            assert!(c.closed().is_none(), "断开：{:?}", c.closed());
        }
        assert!(start.elapsed() < Duration::from_secs(30), "进不去");
        std::thread::sleep(Duration::from_millis(1));
    }
}
