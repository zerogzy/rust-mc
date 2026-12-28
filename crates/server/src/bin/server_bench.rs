//! 专用服务器的性能数字：从连上到进游戏多久、一刻多久。用法：`server_bench [每项几次，默认 10]`，约一分钟。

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
    let mut args = std::env::args().skip(1);
    let rounds = match (args.next().map(|a| a.parse::<usize>()), args.next()) {
        (None, _) => 10,
        (Some(Ok(n)), None) if n > 0 => n,
        _ => {
            eprintln!("用法：server_bench [每项几次]");
            return ExitCode::from(2);
        }
    };
    let dir = std::env::temp_dir().join(format!("rmc-test-server-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let jar = assets::find_jar(None);
    // 有官方 jar 就用原版地形
    let kind = if jar.is_some() { "minecraft:normal" } else { "minecraft:flat" };
    println!("地形：{kind}");
    let config = format!("server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=0\nwhite-list=false\nlevel-type={kind}\nlevel-seed=42\nmax-players=200\npause-when-empty-seconds=0\n");
    std::fs::write(dir.join("server.properties"), config).expect("写配置");
    bench(&dir, rounds, WorldSetup { jar, ..WorldSetup::plain() });
    std::fs::remove_dir_all(&dir).expect("删临时目录");
    ExitCode::SUCCESS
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
                g.moved();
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
