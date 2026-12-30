//! 能力 multiplayer-screens「服务器列表」「服务器状态」「连接服务器」的场景测试（openspec 变更 multiplayer-screens），
//! 和能力 server-transfer 客户端这边的（openspec 变更 server-transfer）。
//!
//! 不带界面，直接测 `multiplayer` 模块。服务器是进程里真的专用服务器，走真的 QUIC、WebSocket。
//! 只用回环地址，端口由系统分配；文件都在自己的临时目录里。

use std::collections::BTreeMap;
use std::net::{SocketAddr, TcpListener, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use net::{Bytes, FilePins, Identity, Net, NetConfig, PinStore, QuicBind, ServerAuth, ServerConfig, TransportKind, WsBind};
use protocol::game::login::ClientboundLogin;
use protocol::status::{StatusPlayers, StatusVersion};
use protocol::{
    ClientEvent, ClientOptions, Component, GameProfile, HANDSHAKE_VERSION, PROTOCOL_MAJOR, PROTOCOL_MINOR, Protocols,
    ServerConnectionListener, ServerHooks, ServerOptions, ServerStatus,
};
use server::{DedicatedServer, Tuning, WorldSetup};

use crate::camera::Controller;
use crate::multiplayer::connect::{Connector, Failure, Progress, RemoteSession, Step, addresses};
use crate::multiplayer::list::{ServerData, ServerList};
use crate::multiplayer::pinger::{Pinged, Pinger};
use crate::multiplayer::{Link, Multiplayer};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(20);

/// 客户端和假服务器用的网络线程，各条测试共用。
static NET: LazyLock<Arc<Net>> = LazyLock::new(|| Arc::new(Net::new(NetConfig::default()).unwrap()));

// ---------------------------------------------------------------- 准备

/// 测试自己的临时目录，丢掉就删。要比服务器先建，这样服务器先丢。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-multiplayer-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    /// 专用服务器的目录：只听回环、端口由系统分配、关着白名单、超平坦（没有官方 jar 只开得了它）；
    /// 视距取最小的，少加载些用不着的；`extra` 里写了的键以它为准。
    fn server(extra: &str) -> TempDir {
        let key = |line: &str| line.split('=').next().unwrap_or_default().to_owned();
        let mut text = format!("{extra}\n");
        for line in ["server-ip=127.0.0.1", "server-port=0", "rmc-websocket-port=0", "white-list=false", "level-type=minecraft:flat", "view-distance=2"] {
            if !extra.lines().any(|l| key(l) == key(line)) {
                text.push_str(line);
                text.push('\n');
            }
        }
        let dir = TempDir::new();
        std::fs::write(dir.path("server.properties"), text).unwrap();
        dir
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn list(&self) -> ServerList {
        ServerList::load(self.path("servers.json"))
    }

    fn pins(&self) -> Arc<FilePins> {
        Arc::new(FilePins::open(self.path("known_servers.txt")).unwrap())
    }

    fn try_start(&self) -> Result<DedicatedServer, server::StartError> {
        DedicatedServer::start(&self.0, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain())
    }

    fn start(&self) -> DedicatedServer {
        self.try_start().unwrap_or_else(|e| panic!("服务器起不来：{e}"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 每毫秒看一次，一直不成就失败。
#[track_caller]
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + LONG;
    while !done() {
        assert!(Instant::now() < end, "等不到：{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 推进固定的一段时间，用来确认某件事没有发生。
fn settle(mut step: impl FnMut()) {
    let end = Instant::now() + Duration::from_millis(200);
    while Instant::now() < end {
        step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn protocols() -> Protocols {
    Protocols::game(Arc::default()).unwrap()
}

fn loopback() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

fn identity() -> Identity {
    Identity::self_signed(&["localhost"]).unwrap()
}

/// 一个没有服务器的地址。套接字占着端口、从不回答，所以别的测试也不会正好在这里开服务器。
fn dead_address() -> (UdpSocket, String) {
    let socket = UdpSocket::bind(loopback()).unwrap();
    let address = format!("quic://{}", socket.local_addr().unwrap());
    (socket, address)
}

/// 玩家会写的 `主机:端口`，端口是 QUIC 的。
fn address(server: &DedicatedServer) -> String {
    server.quic_addr().expect("没有听 QUIC").to_string()
}

fn online(server: &DedicatedServer) -> Vec<String> {
    server.online().into_iter().map(|p| p.name).collect()
}

/// 一张真的 PNG。
fn png(size: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, size, size);
    e.set_color(png::ColorType::Grayscale);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&vec![90; (size * size) as usize]).unwrap();
    out
}

// ---------------------------------------------------------------- 服务器列表

/// （名字，地址），按次序。
fn entries(all: &[ServerData]) -> Vec<(&str, &str)> {
    all.iter().map(|s| (s.name.as_str(), s.ip.as_str())).collect()
}

/// 能力 multiplayer-screens / 需求「服务器列表」 / 场景「重开还在」
#[test]
fn list_survives_reopening() {
    let dir = TempDir::new();
    let mut list = dir.list();
    assert!(list.servers().is_empty(), "没有文件是空的");
    list.add(ServerData::new("甲", "a.example.test"), false);
    list.add(ServerData { icon: Some(vec![0, 1, 254, 255]), ..ServerData::new("乙", "ws://b.example.test:7000/mc") }, false);
    list.add(ServerData::new("丙", "c.example.test"), true);
    list.save();
    list.swap(1, 0);

    let again = dir.list();
    assert_eq!(entries(again.servers()), [("乙", "ws://b.example.test:7000/mc"), ("甲", "a.example.test")]);
    assert_eq!(again.servers(), list.servers(), "图标也要一样");
    assert_eq!(entries(again.hidden()), [("丙", "c.example.test")]);
}

/// 能力 multiplayer-screens / 需求「服务器列表」 / 场景「重开还在」：编辑、删除也留得住
#[test]
fn edits_and_removals_survive_reopening() {
    let dir = TempDir::new();
    let mut list = dir.list();
    for (name, ip) in [("甲", "a.example.test"), ("乙", "b.example.test"), ("丙", "c.example.test")] {
        list.add(ServerData::new(name, ip), false);
    }
    let edited = list.get_mut(2).unwrap();
    (edited.name, edited.ip) = ("丁".into(), "d.example.test:7000".into());
    list.remove(0);
    list.save();
    assert_eq!(entries(dir.list().servers()), [("乙", "b.example.test"), ("丁", "d.example.test:7000")]);
}

/// 能力 multiplayer-screens / 需求「服务器列表」 / 场景「重开还在」：文件的样子照 design.md D1
#[test]
fn list_file_layout() {
    let dir = TempDir::new();
    let mut list = dir.list();
    list.add(ServerData { icon: Some(b"icon".to_vec()), ..ServerData::new("甲", "a.example.test") }, false);
    list.add(ServerData::new("乙", "b.example.test"), true);
    list.save();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path("servers.json")).unwrap()).unwrap();
    // aWNvbg== 是 icon 的 base64
    let want = serde_json::json!([
        { "name": "甲", "ip": "a.example.test", "icon": "aWNvbg==", "hidden": false },
        { "name": "乙", "ip": "b.example.test", "hidden": true },
    ]);
    assert_eq!(saved, want);
}

/// 能力 multiplayer-screens / 需求「服务器列表」 / 场景「隐藏条目有上限」
#[test]
fn hidden_entries_are_limited() {
    let dir = TempDir::new();
    let mut m = Multiplayer::new(dir.0.clone());
    // 都是回环地址，每一个马上被下一个取代
    let ips: Vec<String> = (1..=17).map(|n| format!("quic://127.0.0.{n}:1")).collect();
    for ip in &ips {
        m.direct("直接连接".into(), ip, ClientOptions::new("Alice"));
    }
    // 已经有的不再存一条
    m.direct("直接连接".into(), &ips[10], ClientOptions::new("Alice"));
    m.leave();

    let newest_first: Vec<&str> = ips[1..].iter().rev().map(String::as_str).collect();
    assert_eq!(newest_first.len(), 16);
    let saved = dir.list();
    for list in [&m.list, &saved] {
        let hidden: Vec<&str> = list.hidden().iter().map(|s| s.ip.as_str()).collect();
        assert_eq!(hidden, newest_first, "留 16 个，新的在前，最早的没有了");
        assert!(list.servers().is_empty(), "列表页上一个都不显示");
    }
}

/// 能力 multiplayer-screens / 需求「服务器列表」 / 场景「添加隐藏过的地址」
#[test]
fn adding_a_hidden_address_shows_it() {
    let dir = TempDir::new();
    let (_socket, ip) = dead_address();
    let mut list = dir.list();
    list.add(ServerData::new("甲", "quic://127.0.0.1:1"), true);
    list.add(ServerData::new("直接连接", ip.as_str()), true);
    list.save();

    let mut m = Multiplayer::new(dir.0.clone());
    m.refresh();
    m.add(ServerData::new("乙", ip.as_str()));
    m.close();
    let saved = dir.list();
    for list in [&m.list, &saved] {
        assert_eq!(entries(list.servers()), [("乙", ip.as_str())]);
        assert_eq!(entries(list.hidden()), [("甲", "quic://127.0.0.1:1")], "别的隐藏条目不动");
    }
}

/// 能力 multiplayer-screens / 需求「服务器列表」 / 场景「文件坏了」
#[test]
fn broken_file_is_kept_aside() {
    for broken in [&b"\xff\xfe\x00"[..], b"", br#"[{"name": "A", "ip": "a.example.test"}"#] {
        let dir = TempDir::new();
        std::fs::write(dir.path("servers.json"), broken).unwrap();
        let mut list = dir.list();
        assert!(list.servers().is_empty() && list.hidden().is_empty(), "{broken:?}：要是空的");

        list.add(ServerData::new("甲", "a.example.test"), false);
        list.save();
        assert_eq!(entries(dir.list().servers()), [("甲", "a.example.test")], "{broken:?}：之后要能正常保存");

        // 规格没有定改成什么名字，只要求原来的内容还在旁边
        let kept = std::fs::read_dir(&dir.0).unwrap().any(|f| {
            let path = f.unwrap().path();
            path.file_name().is_some_and(|n| n != "servers.json") && std::fs::read(&path).is_ok_and(|b| b == broken)
        });
        assert!(kept, "{broken:?}：坏文件没有留下");
    }
}

// ---------------------------------------------------------------- 服务器状态

/// 按给定的内容回答状态，记下被问了几次。
struct StatusHooks {
    status: ServerStatus,
    asked: usize,
}

impl ServerHooks for StatusHooks {
    fn server_data(&mut self, _: &GameProfile) -> Arc<protocol::ServerData> {
        Arc::default()
    }

    fn status(&mut self) -> Option<ServerStatus> {
        self.asked += 1;
        Some(self.status.clone())
    }
}

/// 只回答状态的服务器。不 `tick` 就不回答：连得上，但是查不完。
struct StatusServer {
    inner: ServerConnectionListener,
    hooks: StatusHooks,
}

impl StatusServer {
    fn new(status: ServerStatus) -> StatusServer {
        let mut config = ServerConfig::new(HANDSHAKE_VERSION);
        config.quic = Some(QuicBind { addr: loopback(), identity: identity() });
        let listener = NET.listen(config).unwrap();
        StatusServer {
            inner: ServerConnectionListener::new(listener, protocols(), ServerOptions::default()),
            hooks: StatusHooks { status, asked: 0 },
        }
    }

    fn address(&self) -> String {
        self.inner.listener().quic_addr().unwrap().to_string()
    }

    /// 现在开着几条连接，含还没理会的。
    fn connections(&self) -> usize {
        self.inner.listener().connection_count()
    }

    fn tick(&mut self) {
        self.inner.tick(&mut self.hooks);
        self.inner.process(&mut (), |_, _| {});
    }
}

fn sample_status() -> ServerStatus {
    ServerStatus {
        description: Component::literal("你好"),
        players: Some(StatusPlayers { max: 20, online: 0, sample: Vec::new() }),
        version: StatusVersion::current(),
        favicon: None,
        enforces_secure_chat: false,
    }
}

/// 收 `n` 个结果，每次先做 `step`。
#[track_caller]
fn collect(pinger: &Pinger, n: usize, mut step: impl FnMut()) -> BTreeMap<usize, Pinged> {
    let mut got = BTreeMap::new();
    wait("查询的结果", || {
        step();
        while let Some((key, result)) = pinger.poll() {
            assert!(got.insert(key, result).is_none(), "第 {key} 个给了两次结果");
        }
        got.len() >= n
    });
    got
}

#[track_caller]
fn successful(result: &Pinged) -> &ServerStatus {
    match result {
        Pinged::Successful { status, .. } => status,
        other => panic!("应当连得上：{other:?}"),
    }
}

/// 能力 multiplayer-screens / 需求「服务器状态」 / 场景「查到了」
#[test]
fn status_of_a_running_server() {
    let (dir, client) = (TempDir::server("motd=测试服\nmax-players=5"), TempDir::new());
    let mut server = dir.start();
    let _alice = join(&mut server, &client.pins(), "Alice");

    let pinger = Pinger::new(NET.clone(), protocols());
    pinger.ping(7, &address(&server));
    let got = collect(&pinger, 1, || server.tick());
    let status = successful(&got[&7]);
    assert_eq!(status.description, Component::literal("测试服"));
    let players = status.players.as_ref().expect("要有人数");
    assert_eq!((players.online, players.max), (1, 5));
    assert_eq!(online(&server), ["Alice"], "查状态不算进游戏");
}

/// 能力 multiplayer-screens / 需求「服务器状态」 / 场景「连不上」
///
/// 要 3 秒：等 QUIC 的时限，没有人回答时没有别的办法知道。
#[test]
fn unreachable_server_does_not_affect_others() {
    let mut server = StatusServer::new(sample_status());
    let (_socket, dead) = dead_address();
    let pinger = Pinger::new(NET.clone(), protocols());
    pinger.ping(0, &dead);
    pinger.ping(1, "这不是地址");
    pinger.ping(2, &server.address());
    let got = collect(&pinger, 3, || server.tick());
    for key in [0, 1] {
        assert!(matches!(got[&key], Pinged::Unreachable(_)), "第 {key} 个应当连不上：{:?}", got[&key]);
    }
    assert_eq!(successful(&got[&2]), &sample_status());
}

/// 能力 multiplayer-screens / 需求「服务器状态」 / 场景「版本不同」：握手就被拒绝，问不到状态
#[test]
fn incompatible_at_the_handshake() {
    const OTHER: &str = "25.9/1";
    let mut config = ServerConfig::new(OTHER);
    config.quic = Some(QuicBind { addr: loopback(), identity: identity() });
    config.ws = Some(WsBind::new(loopback()));
    let listener = NET.listen(config).unwrap();

    let pinger = Pinger::new(NET.clone(), protocols());
    pinger.ping(0, &listener.quic_addr().unwrap().to_string());
    pinger.ping(1, &format!("ws://{}", listener.ws_addr().unwrap()));
    let got = collect(&pinger, 2, || {});
    for (key, result) in &got {
        let Pinged::Incompatible { version, .. } = result else { panic!("第 {key} 个应当是不兼容：{result:?}") };
        assert!(version.contains(OTHER), "第 {key} 个要显示服务器的版本：{version}");
    }
}

/// 能力 multiplayer-screens / 需求「服务器状态」 / 场景「版本不同」：查到了状态，里面的协议版本不同，大版本和小版本各算
#[test]
fn incompatible_by_the_status() {
    for (major, minor) in [(PROTOCOL_MAJOR, PROTOCOL_MINOR + 1), (PROTOCOL_MAJOR + 1, PROTOCOL_MINOR)] {
        let version = StatusVersion { name: "27.0".into(), major, minor };
        let mut server = StatusServer::new(ServerStatus { version, ..sample_status() });
        let pinger = Pinger::new(NET.clone(), protocols());
        pinger.ping(0, &server.address());
        let got = collect(&pinger, 1, || server.tick());
        let Pinged::Incompatible { version, .. } = &got[&0] else { panic!("{major}.{minor} 应当是不兼容：{:?}", got[&0]) };
        assert_eq!(version, &format!("27.0/{major}.{minor}"));
    }
}

/// 能力 multiplayer-screens / 需求「服务器状态」：不卡住画面，最多 5 个同时进行
#[test]
fn at_most_five_queries_at_once() {
    let mut server = StatusServer::new(sample_status());
    let start = Instant::now();
    let pinger = Pinger::new(NET.clone(), protocols());
    for key in 0..8 {
        pinger.ping(key, &server.address());
    }
    assert!(pinger.poll().is_none(), "服务器还没有回答");
    // 等回答的时限是几十秒，在这里等了就远不止这点
    assert!(start.elapsed() < Duration::from_secs(2), "排查询和取结果不该等网络：{:?}", start.elapsed());

    // 服务器不回答，开着的查询就一直开着
    wait("开满 5 个", || server.connections() >= 5);
    settle(|| assert_eq!(server.connections(), 5, "同时最多 5 个"));

    let got = collect(&pinger, 8, || server.tick());
    assert!(got.keys().copied().eq(0..8), "每个都要有结果：{:?}", got.keys());
    got.values().for_each(|r| assert_eq!(successful(r), &sample_status()));
}

/// 能力 multiplayer-screens / 需求「服务器状态」 / 场景「关掉列表页」
#[test]
fn late_result_does_not_change_the_list() {
    let icon = png(64);
    let mut server = StatusServer::new(ServerStatus { favicon: Some(Bytes::from(icon.clone())), ..sample_status() });
    let dir = TempDir::new();
    let mut list = dir.list();
    list.add(ServerData::new("甲", server.address()), false);
    list.save();
    let before = std::fs::read(dir.path("servers.json")).unwrap();

    let mut m = Multiplayer::new(dir.0.clone());
    m.refresh();
    wait("查询连上", || server.connections() == 1);
    m.close();
    // 现在才回答，直到那条连接没了
    wait("查询结束", || {
        server.tick();
        m.poll();
        server.connections() == 0
    });
    settle(|| m.poll());
    assert!(m.status(0).is_none(), "关掉以后不该有结果：{:?}", m.status(0));
    assert_eq!(m.list.servers(), [ServerData::new("甲", server.address())]);
    assert_eq!(std::fs::read(dir.path("servers.json")).unwrap(), before, "文件也不该动");

    // 重新打开，同样的回答会改列表：说明上面不是因为回答里没有东西
    m.refresh();
    wait("重新查到", || {
        server.tick();
        m.poll();
        m.status(0).is_some()
    });
    successful(m.status(0).unwrap());
    assert_eq!(m.list.servers()[0].icon.as_ref(), Some(&icon));
    m.close();
}

/// 能力 multiplayer-screens / 需求「服务器状态」 / 场景「关掉列表页」：没开始的不查了，线程收干净
#[test]
fn closing_drops_the_queries_not_started() {
    let mut server = StatusServer::new(sample_status());
    let net = Arc::new(Net::new(NetConfig::default()).unwrap());
    let closed = Pinger::new(net.clone(), protocols());
    for key in 0..8 {
        closed.ping(key, &server.address());
    }
    wait("开满 5 个", || server.connections() == 5);
    drop(closed);

    // 马上重新打开，只收到自己的结果
    let reopened = Pinger::new(net.clone(), protocols());
    reopened.ping(100, &server.address());
    let got = collect(&reopened, 1, || server.tick());
    assert_eq!(got.keys().copied().collect::<Vec<_>>(), [100]);
    drop(reopened);
    // 每个查询线程拿着一份 `net`
    wait("查询线程都结束", || {
        server.tick();
        Arc::strong_count(&net) == 1
    });
    settle(|| server.tick());
    assert!(server.hooks.asked <= 6, "关掉时开着的 5 个加后来的 1 个，问了 {} 次", server.hooks.asked);
}

// ---------------------------------------------------------------- 连接服务器

/// 开始连，像按了「加入服务器」。
#[track_caller]
fn dial(pins: &Arc<FilePins>, address: &str, name: &str) -> Connector {
    Connector::start(&NET, ServerAuth::Pinned(pins.clone()), address, protocols(), ClientOptions::new(name))
        .unwrap_or_else(|f| panic!("{address} 没有开始连：{f:?}"))
}

/// 推进服务器和连接，直到有结果。返回经过的各步。
#[track_caller]
fn finish(server: &mut DedicatedServer, mut c: Connector) -> (Vec<Step>, Result<Box<RemoteSession>, Failure>) {
    let mut steps = Vec::new();
    let mut result = None;
    wait("连接有结果", || {
        server.tick();
        match c.poll() {
            Progress::Going(step) => {
                if steps.last() != Some(&step) {
                    steps.push(step);
                }
            }
            Progress::Joined(session) => result = Some(Ok(session)),
            Progress::Failed(failure) => result = Some(Err(failure)),
        }
        result.is_some()
    });
    (steps, result.unwrap())
}

#[track_caller]
fn joined(result: Result<Box<RemoteSession>, Failure>) -> Box<RemoteSession> {
    result.unwrap_or_else(|f| panic!("应当连上：{f:?}"))
}

#[track_caller]
fn failed(result: Result<Box<RemoteSession>, Failure>) -> Failure {
    match result {
        Ok(_) => panic!("不该连上"),
        Err(f) => f,
    }
}

/// 走 QUIC 连上，直到服务器的在线名单里有这个人。
#[track_caller]
fn join(server: &mut DedicatedServer, pins: &Arc<FilePins>, name: &str) -> Box<RemoteSession> {
    let c = dial(pins, &address(server), name);
    let session = joined(finish(server, c).1);
    wait_online(server, name);
    session
}

#[track_caller]
fn wait_online(server: &mut DedicatedServer, name: &str) {
    wait("服务器的在线名单里有这个人", || {
        server.tick();
        online(server).iter().any(|n| n == name)
    });
}

/// 玩家写的地址要依次试哪几个，写成网址。
fn tried(text: &str) -> Vec<String> {
    let all = addresses(text).unwrap_or_else(|e| panic!("「{text}」应当是对的：{e}"));
    all.iter().map(ToString::to_string).collect()
}

/// 能力 multiplayer-screens / 需求「连接服务器」：没写协议时先试 QUIC 再试 WebSocket（端口照 design.md D3）
#[test]
fn addresses_to_try() {
    assert_eq!(tried("play.example.test"), ["quic://play.example.test:25565", "ws://play.example.test:25566/"]);
    assert_eq!(tried(" play.example.test:7000 "), ["quic://play.example.test:7000", "ws://play.example.test:7000/"]);
    assert_eq!(tried("[::1]"), ["quic://[::1]:25565", "ws://[::1]:25566/"]);
    assert_eq!(tried("[::1]:7000"), ["quic://[::1]:7000", "ws://[::1]:7000/"]);
    // 写了协议的只试那一个
    assert_eq!(tried("quic://play.example.test"), ["quic://play.example.test:25565"]);
    assert_eq!(tried("quic://[::1]"), ["quic://[::1]:25565"]);
    assert_eq!(tried("quic://play.example.test:7000"), ["quic://play.example.test:7000"]);
    assert_eq!(tried("ws://play.example.test:7000/mc"), ["ws://play.example.test:7000/mc"]);
    assert_eq!(tried("wss://play.example.test/mc"), ["wss://play.example.test:443/mc"]);
}

/// 能力 multiplayer-screens / 需求「连接服务器」：地址不对时断开页显示原因
#[test]
fn bad_addresses_fail_with_a_reason() {
    let dir = TempDir::new();
    for text in [
        "", "  ", "a b", "::1", "[::1", "[zz]:1", "a.example.test:", "a.example.test:0", "a.example.test:65536",
        "a.example.test:x", "http://a.example.test", "quic://", "quic://a.example.test/x", "ws://",
    ] {
        assert!(addresses(text).is_err(), "「{text}」不该是对的");
        let started = Connector::start(&NET, ServerAuth::Pinned(dir.pins()), text, protocols(), ClientOptions::new("Alice"));
        let failure = started.err().unwrap_or_else(|| panic!("「{text}」不该开始连"));
        assert_eq!(failure.title, "connect.failed", "「{text}」");
        assert!(!failure.reason.to_string().is_empty(), "「{text}」要有原因");
        assert_eq!(failure.changed_certificate, None, "「{text}」");
    }
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「走完登录」
#[test]
fn login_goes_all_the_way() {
    let (dir, client) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let c = dial(&client.pins(), &address(&server), "Alice");
    let (steps, result) = finish(&mut server, c);
    let mut session = joined(result);
    // 最前面的 Connecting 在「取消」那条里看：这里机器快的话第一次看就已经过了
    let steps: Vec<Step> = steps.into_iter().filter(|s| *s != Step::Connecting).collect();
    assert_eq!(steps, [Step::LoggingIn, Step::Configuring]);
    wait_online(&mut server, "Alice");
    assert_eq!(online(&server), ["Alice"]);

    // 交出来的连接接着能用，进游戏以后的第一个包没有丢
    let mut login = false;
    wait("收到 login 包", || {
        server.tick();
        session.connection.tick(&mut ());
        session.connection.process(&mut (), |_, e| match e {
            ClientEvent::Packet(p) => login |= p.is::<ClientboundLogin>(),
            ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
            _ => {}
        });
        login
    });
}

/// 只听 WebSocket 的服务器。同一个号的 UDP 端口占着，别的测试的 QUIC 服务器不会正好在那里。
///
/// 号轮流按 UDP、TCP 要：系统给的号是挨着的，两种协议各有几百个连着的保留端口，
/// 只按一种要，会一直撞在另一种的同一段保留端口里。
fn websocket_only() -> (UdpSocket, TempDir, DedicatedServer) {
    // 不能用的也先占着，下一次才换别的号
    let (mut taken, mut taken_tcp) = (Vec::new(), Vec::new());
    let mut why = String::new();
    for i in 0..20 {
        let socket = if i % 2 == 0 {
            UdpSocket::bind("127.0.0.1:0").unwrap()
        } else {
            let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
            match UdpSocket::bind(tcp.local_addr().unwrap()) {
                // `tcp` 到这里放掉，服务器才听得了
                Ok(socket) => socket,
                Err(e) => {
                    why = e.to_string();
                    taken_tcp.push(tcp);
                    continue;
                }
            }
        };
        let address = socket.local_addr().unwrap();
        let dir = TempDir::server(&format!("rmc-quic=false\nrmc-websocket-port={}", address.port()));
        match dir.try_start() {
            Ok(server) => {
                assert_eq!((server.quic_addr(), server.ws_addr()), (None, Some(address)), "前提：只听 WebSocket，和占着的 UDP 同号");
                return (socket, dir, server);
            }
            Err(e) => why = e.to_string(),
        }
        taken.push(socket);
    }
    panic!("找不到两种都空着的端口，最后一次：{why}");
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「只开了 WebSocket」
///
/// 要 3 秒：先等 QUIC 的时限。
#[test]
fn falls_back_to_websocket() {
    let client = TempDir::new();
    let (_socket, _dir, mut server) = websocket_only();
    let address = server.ws_addr().unwrap().to_string();
    assert!(!address.contains("://"), "前提：没写协议");
    let c = dial(&client.pins(), &address, "Alice");
    let session = joined(finish(&mut server, c).1);
    assert_eq!(session.connection.handle().transport().info().transport, TransportKind::WebSocket);
    wait_online(&mut server, "Alice");
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「取消」
#[test]
fn cancelling_leaves_no_player_behind() {
    let (dir, client) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let pins = client.pins();
    // 刚开始连、正在登录、正在配置时各取消一次
    for stop_at in [None, Some(Step::LoggingIn), Some(Step::Configuring)] {
        let mut c = dial(&pins, &address(&server), "Alice");
        if let Some(stop_at) = stop_at {
            wait("走到要取消的那一步", || {
                server.tick();
                match c.poll() {
                    Progress::Going(step) => step == stop_at,
                    Progress::Joined(_) => panic!("{stop_at:?}：没停住就连上了"),
                    Progress::Failed(f) => panic!("{stop_at:?}：{f:?}"),
                }
            });
        }
        c.cancel();

        // 后来的人走完了整个登录，前面的取消早就到了
        let bob = join(&mut server, &pins, "Bob");
        wait("在线的只有 Bob", || {
            server.tick();
            online(&server) == ["Bob"]
        });
        settle(|| {
            server.tick();
            assert_eq!(online(&server), ["Bob"], "{stop_at:?}：取消了的又进来了");
        });
        drop(bob);
        wait("Bob 走了", || {
            server.tick();
            online(&server).is_empty()
        });
    }

    // 对面一直没有回答，也能取消
    let (_socket, dead) = dead_address();
    let mut c = dial(&pins, &dead, "Alice");
    assert!(matches!(c.poll(), Progress::Going(Step::Connecting)), "还没连上时显示正在连接");
    c.cancel();
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「被拒绝」
#[test]
fn refusal_shows_the_reason_from_the_server() {
    let (dir, client) = (TempDir::server("white-list=true"), TempDir::new());
    let mut server = dir.start();
    let c = dial(&client.pins(), &address(&server), "Alice");
    let failure = failed(finish(&mut server, c).1);
    assert_eq!(failure.reason, Component::translatable("multiplayer.disconnect.not_whitelisted"));
    assert_eq!(failure.title, "connect.failed");
    assert_eq!(failure.changed_certificate, None);
    assert_eq!(online(&server), Vec::<String>::new());
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「服务器关闭」
#[test]
fn shutdown_shows_the_reason() {
    let (dir, client) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut session = join(&mut server, &client.pins(), "Alice");
    server.halt();

    let mut reasons = Vec::new();
    wait("断开", || {
        session.connection.tick(&mut ());
        session.connection.process(&mut (), |_, e| {
            if let ClientEvent::Disconnected { reason, .. } = e {
                reasons.push(reason);
            }
        });
        !reasons.is_empty()
    });
    let shutdown = Component::translatable("multiplayer.disconnect.server_shutdown");
    assert_eq!(reasons, std::slice::from_ref(&shutdown));
    let failure = Failure::lost(reasons.remove(0));
    assert_eq!((failure.title, failure.reason), ("disconnect.lost", shutdown));
    assert_eq!(failure.changed_certificate, None);
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「证书变了」
#[test]
fn changed_certificate_is_refused_until_forgotten() {
    let (old_dir, client) = (TempDir::server(""), TempDir::new());
    let mut old = old_dir.start();
    let port = old.quic_addr().unwrap().port();
    let host = address(&old);
    let pins = client.pins();
    let session = join(&mut old, &pins, "Alice");
    let old_print = old.fingerprint();
    assert_eq!(pins.get(&host).expect("第一次连上要记下指纹").to_string(), old_print);
    drop(session);
    drop(old);

    // 同一个端口上换一个服务器；端口放出来要一小会儿
    let new_dir = TempDir::server(&format!("server-port={port}"));
    let mut started = None;
    wait("新的服务器在原来的端口上起来", || {
        started = new_dir.try_start().ok();
        started.is_some()
    });
    let mut new = started.unwrap();
    let new_print = new.fingerprint();
    assert_ne!(old_print, new_print, "前提：换了证书");

    let c = dial(&pins, &host, "Alice");
    let failure = failed(finish(&mut new, c).1);
    let reason = failure.reason.to_string();
    assert!(reason.contains(&old_print) && reason.contains(&new_print), "要写出新旧两个指纹：{reason}");
    assert_eq!(failure.changed_certificate.as_deref(), Some(host.as_str()));
    assert_eq!(online(&new), Vec::<String>::new(), "不该连上");
    assert_eq!(pins.get(&host).unwrap().to_string(), old_print, "不能自动换成新的");

    // 按「忘掉旧指纹」
    pins.forget(&failure.changed_certificate.unwrap()).unwrap();
    let _session = join(&mut new, &pins, "Alice");
    // 重开游戏也认得新的
    assert_eq!(client.pins().get(&host).expect("要存进文件").to_string(), new_print);
}

// ---------------------------------------------------------------- 照服务器说的换过去

/// 推进服务器和 `m`，直到这一次连接有结果。
#[track_caller]
fn outcome(m: &mut Multiplayer, servers: &mut [&mut DedicatedServer]) -> Result<Box<RemoteSession>, Failure> {
    let mut result = None;
    wait("连接有结果", || {
        servers.iter_mut().for_each(|s| s.tick());
        m.poll();
        if let Some(session) = m.take_ready() {
            result = Some(Ok(session));
        } else if let Link::Failed(f) = &m.link {
            result = Some(Err(f.clone()));
        }
        result.is_some()
    });
    result.unwrap()
}

/// Alice 进了服务器 `one` 的世界，`one` 执行 `transfer 127.0.0.1 <port> Alice`，她收到以后照 `App::check_lost`
/// 离开、开始连那边（`App` 要窗口，测不了）。返回的是她在 `one` 的那一头，留着，免得是丢掉它才断开的。
#[track_caller]
fn sent_away(one: &mut DedicatedServer, m: &mut Multiplayer, port: u16) -> Controller {
    m.join(&address(one), ClientOptions::new("Alice"));
    let session = joined(outcome(m, &mut [&mut *one]));
    let mut c = Controller::new(glam::DVec3::new(0.5, 64.0, 0.5), sim::player::GameMode::Survival);
    c.join(session.connection, session.replica);
    wait_online(one, "Alice");
    assert_eq!(c.replica.transfer, None, "前提：还没叫她走");

    let out = one.execute_console(&format!("transfer 127.0.0.1 {port} Alice"));
    wait(&format!("收到 transfer：{out:?}"), || {
        one.tick();
        crate::replica::deliver(&mut c.local.connection, &mut c.replica);
        assert_eq!(c.replica.lost, None, "断开了");
        c.replica.transfer.is_some()
    });
    let (host, to) = c.replica.transfer.take().unwrap();
    assert_eq!((host.as_str(), to), ("127.0.0.1", port), "包里的主机和端口");
    c.leave_server();
    m.transfer(&host, to, ClientOptions::new("Alice"));
    assert!(matches!(m.link, Link::Connecting(..)), "马上开始连");
    c
}

#[track_caller]
fn wait_gone(server: &mut DedicatedServer) {
    wait("服务器一里没有人了", || {
        server.tick();
        online(server).is_empty()
    });
}

/// 能力 server-transfer / 需求「照服务器说的换过去」 / 场景「换到另一个服务器」
#[test]
fn transfer_moves_the_player_to_the_other_server() {
    let (one_dir, two_dir, home) = (TempDir::server(""), TempDir::server("accepts-transfers=true"), TempDir::new());
    let (mut one, mut two) = (one_dir.start(), two_dir.start());
    let mut m = Multiplayer::new(home.0.clone());
    let port = two.quic_addr().unwrap().port();
    let _old = sent_away(&mut one, &mut m, port);
    let _session = joined(outcome(&mut m, &mut [&mut one, &mut two]));
    wait_online(&mut two, "Alice");
    wait_gone(&mut one);
    let me: Vec<_> = two.online().into_iter().map(|p| (p.name, p.id)).collect();
    assert_eq!(me, [("Alice".to_owned(), protocol::Uuid::offline_player("Alice"))], "还是同一个人");
    assert!(m.list.servers().is_empty() && m.list.hidden().is_empty(), "叫换过去的不进服务器列表");
}

/// 能力 server-transfer / 需求「照服务器说的换过去」 / 场景「刚进去就被转走」
///
/// 世界还没开起来（一直没有 `take_ready`），`transfer` 和断开都到了才看，次序照 `App::dress`。
#[test]
fn transfer_right_after_login_survives_the_disconnect() {
    let (one_dir, two_dir, home) = (TempDir::server(""), TempDir::server("accepts-transfers=true"), TempDir::new());
    let (mut one, mut two) = (one_dir.start(), two_dir.start());
    let mut m = Multiplayer::new(home.0.clone());
    let port = two.quic_addr().unwrap().port();
    m.join(&address(&one), ClientOptions::new("Alice"));
    wait("登录完，世界还没开", || {
        one.tick();
        m.poll();
        assert!(!matches!(m.link, Link::Failed(_)), "没进得了服务器一");
        matches!(m.link, Link::Joined(_)) && online(&one) == ["Alice"]
    });
    assert_eq!(m.take_transfer(), None, "前提：还没叫她走");

    let sent = one.execute_console(&format!("transfer 127.0.0.1 {port} Alice"));
    let kicked = one.execute_console("kick Alice");
    wait(&format!("服务器一的断开到了：{sent:?} {kicked:?}"), || {
        one.tick();
        m.poll();
        match &m.link {
            Link::Joined(s) => s.replica.lost.is_some(),
            Link::Failed(f) => panic!("叫她换过去的，不该停在断开页：{f:?}"),
            Link::None | Link::Connecting(..) => panic!("前提：连接一直是 Joined"),
        }
    });

    let (host, to) = m.take_transfer().expect("断开了，叫换过去的也还在");
    assert_eq!((host.as_str(), to), ("127.0.0.1", port), "包里的主机和端口");
    m.transfer(&host, to, ClientOptions::new("Alice"));
    let _session = joined(outcome(&mut m, &mut [&mut one, &mut two]));
    wait_online(&mut two, "Alice");
    wait_gone(&mut one);
}

/// 能力 server-transfer / 需求「照服务器说的换过去」 / 场景「那边连不上」
///
/// 要几秒：先等 QUIC 的时限，再试 WebSocket。
#[test]
fn transfer_to_a_dead_port_fails_with_a_reason() {
    let (one_dir, home) = (TempDir::server(""), TempDir::new());
    let mut one = one_dir.start();
    let mut m = Multiplayer::new(home.0.clone());
    let (socket, _) = dead_address();
    let _old = sent_away(&mut one, &mut m, socket.local_addr().unwrap().port());
    let failure = failed(outcome(&mut m, &mut [&mut one]));
    assert_eq!(failure.title, "connect.failed.transfer");
    assert!(!failure.reason.to_string().trim().is_empty(), "要有原因");
    assert_eq!(failure.changed_certificate, None);
    wait_gone(&mut one);
}

/// 能力 server-transfer / 需求「收不收转来的人」 / 场景「不收」：从客户端走一遍，握手里要说明是转来的
///
/// 传输层那一头在 `crates/server/tests/scenario/server_transfer.rs`。
#[test]
fn transfer_is_refused_by_a_server_that_does_not_accept_it() {
    let (one_dir, two_dir, home) = (TempDir::server(""), TempDir::server(""), TempDir::new());
    let (mut one, mut two) = (one_dir.start(), two_dir.start());
    let mut m = Multiplayer::new(home.0.clone());
    let port = two.quic_addr().unwrap().port();
    let _old = sent_away(&mut one, &mut m, port);
    let failure = failed(outcome(&mut m, &mut [&mut one, &mut two]));
    assert_eq!(failure.reason, Component::translatable("multiplayer.disconnect.transfers_disabled"));
    assert_eq!(failure.title, "connect.failed.transfer");
    assert_eq!(online(&two), Vec::<String>::new());
    wait_gone(&mut one);

    // 自己直接连服务器二进得去：上一次是转来的，不影响这一次
    m.join(&address(&two), ClientOptions::new("Alice"));
    let _session = joined(outcome(&mut m, &mut [&mut two]));
    wait_online(&mut two, "Alice");
}

/// 能力 server-transfer / 需求「照服务器说的换过去」：包里的主机是 IPv6 地址，和端口拼起来也认得
#[test]
fn transfer_to_an_ipv6_host_starts_connecting() {
    let home = TempDir::new();
    let mut m = Multiplayer::new(home.0.clone());
    let (socket, _) = dead_address();
    for host in ["::1", "[::1]"] {
        m.transfer(host, socket.local_addr().unwrap().port(), ClientOptions::new("Alice"));
        assert!(matches!(m.link, Link::Connecting(..)), "{host} 应当开始连");
        m.leave();
    }
}
