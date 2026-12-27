//! 能力 server-transfer 的场景测试（openspec 变更 server-transfer）：专用服务器收不收别的服务器转来的客户端。
//! 在临时目录起真的服务器，用真的客户端连。只用回环地址，端口由系统分配。
//!
//! `transfer` 命令把地址送到客户端在 `commands_admin.rs`；客户端收到以后换过去在
//! `crates/client/src/scenario_multiplayer.rs`。

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use net::{Address, Bytes, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::{ClientConnection, ClientEvent, ClientOptions, Component, HANDSHAKE_VERSION, Protocols, TRANSFER_INTENT};
use server::{DedicatedServer, Tuning, WorldSetup};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
pub(super) const LONG: Duration = Duration::from_secs(20);

/// 客户端用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

// ---------------------------------------------------------------- 准备

/// 服务器的启动目录，丢掉时删掉。要比服务器先建，这样服务器先丢。
pub(super) struct TempDir(PathBuf);

impl TempDir {
    /// 写好 `server.properties`：只听回环、端口由系统分配、关着白名单、离线模式、超平坦（没有官方 jar 只开得了它）；
    /// `extra` 是另外要写的几行。
    pub(super) fn with(extra: &str) -> TempDir {
        const BASE: &str = "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=0\nonline-mode=false\nwhite-list=false\nlevel-type=minecraft:flat\nview-distance=2\n";
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-transfer-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let dir = TempDir(path);
        std::fs::write(dir.0.join("server.properties"), format!("{BASE}{extra}\n")).unwrap();
        dir
    }

    pub(super) fn start(&self) -> DedicatedServer {
        DedicatedServer::start(&self.0, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain())
            .unwrap_or_else(|e| panic!("服务器起不来：{e}"))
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

pub(super) struct Client {
    inner: ClientConnection,
    /// 到了游戏阶段。
    playing: bool,
    /// 断开的原因。
    reason: Option<Component>,
}

impl Client {
    /// `payload` 是握手自带的数据：平常是空的，转来的写 [`TRANSFER_INTENT`]。
    pub(super) fn connect(scheme: Scheme, addr: SocketAddr, name: &str, payload: &'static [u8]) -> Client {
        let path = if scheme == Scheme::Quic { "" } else { "/" };
        let address = Address { scheme, host: addr.ip().to_string(), port: addr.port(), path: path.into() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        (config.quic_timeout, config.ws_timeout) = (LONG, LONG);
        config.payload = Bytes::from_static(payload);
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        // 比客户端自己的时限多留一点，让它先报出原因
        let result = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果");
        let connection = result.unwrap_or_else(|e| panic!("{name} 连不上：{e}"));
        let mut options = ClientOptions::new(name);
        // 客户端自己的读超时放长，免得和服务端给的原因分不清
        options.timeouts.read = Duration::from_secs(600);
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), options);
        Client { inner, playing: false, reason: None }
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let Client { inner, playing, reason } = self;
        inner.process(&mut (), |_, e| match e {
            ClientEvent::Joined { .. } => *playing = true,
            ClientEvent::Disconnected { reason: r, .. } => *reason = Some(r),
            _ => {}
        });
    }
}

pub(super) fn online(server: &DedicatedServer) -> Vec<String> {
    server.online().into_iter().map(|p| p.name).collect()
}

/// 推进服务器和这个客户端，直到条件成立。
#[track_caller]
fn wait(server: &mut DedicatedServer, client: &mut Client, what: &str, mut done: impl FnMut(&DedicatedServer, &Client) -> bool) {
    let end = Instant::now() + LONG;
    loop {
        server.tick();
        client.step();
        if done(server, client) {
            return;
        }
        assert!(Instant::now() < end, "等不到：{what}（断开原因：{:?}）\n服务器日志：{:#?}", client.reason, server.log_lines());
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 应当进得去：客户端到了游戏阶段，服务器的在线名单里也有他。
#[track_caller]
pub(super) fn admitted(server: &mut DedicatedServer, mut client: Client, name: &str) -> Client {
    wait(server, &mut client, &format!("{name} 进游戏"), |s, c| {
        assert_eq!(c.reason, None, "{name} 应当进得去");
        c.playing && online(s).iter().any(|n| n == name)
    });
    client
}

/// 应当进不去，返回原因的语言键。
#[track_caller]
pub(super) fn refused(server: &mut DedicatedServer, mut client: Client, name: &str) -> String {
    wait(server, &mut client, &format!("{name} 被拒绝"), |_, c| {
        assert!(!c.playing, "{name} 不该进得去");
        c.reason.is_some()
    });
    assert!(!online(server).iter().any(|n| n == name), "{name} 被拒绝了还算在线");
    let reason = client.reason.unwrap();
    reason.key().unwrap_or_else(|| panic!("断开原因没有语言键：{reason}")).to_owned()
}

/// 服务器的两种线路。
fn lines(server: &DedicatedServer) -> [(Scheme, SocketAddr); 2] {
    [(Scheme::Quic, server.quic_addr().expect("没有听 QUIC")), (Scheme::Ws, server.ws_addr().expect("没有听 WebSocket"))]
}

// ---------------------------------------------------------------- 收不收转来的人

/// 能力 server-transfer / 需求「收不收转来的人」 / 场景「不收」
///
/// 没写 `accepts-transfers`（默认不收）和写明 `false` 各一次。
#[test]
fn transfers_are_refused_by_default() {
    for extra in ["", "accepts-transfers=false"] {
        let dir = TempDir::with(extra);
        let mut server = dir.start();
        for (scheme, addr) in lines(&server) {
            let alice = Client::connect(scheme, addr, "Alice", TRANSFER_INTENT);
            let why = refused(&mut server, alice, "Alice");
            assert_eq!(why, "multiplayer.disconnect.transfers_disabled", "「{extra}」{scheme:?}");
        }
        // 直接连来的不受影响；两个人不同名，免得后一个把前一个顶掉
        let _direct: Vec<Client> = lines(&server)
            .into_iter()
            .zip(["Bob", "Carol"])
            .map(|((scheme, addr), name)| {
                let client = Client::connect(scheme, addr, name, b"");
                admitted(&mut server, client, name)
            })
            .collect();
    }
}

/// 能力 server-transfer / 需求「收不收转来的人」：`accepts-transfers=true` 时转来的进得去，直接连来的照样进得去
#[test]
fn transfers_are_accepted_when_turned_on() {
    let dir = TempDir::with("accepts-transfers=true");
    let mut server = dir.start();
    let [quic, ws] = lines(&server);
    let mut here = Vec::new();
    for ((scheme, addr), name, transferred) in [(quic, "Alice", true), (ws, "Bob", true), (quic, "Carol", false)] {
        let payload = if transferred { TRANSFER_INTENT } else { &[] };
        let client = Client::connect(scheme, addr, name, payload);
        here.push(admitted(&mut server, client, name));
    }
}
