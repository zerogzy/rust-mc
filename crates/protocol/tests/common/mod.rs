//! 场景测试共用的准备：起服务端、按四种方式各连一个客户端、轮流推进两端。只用回环地址，端口由系统分配。
#![allow(dead_code)]

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use net::{
    Address, ClientConfig, Identity, Limits, Listener, Net, NetConfig, QuicBind, Scheme, ServerAuth, ServerConfig,
    Target, WsBind,
};
use protocol::*;
use world::id::Identifier;

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
pub const LONG: Duration = Duration::from_secs(20);

pub static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());
pub static IDENTITY: LazyLock<Identity> = LazyLock::new(|| Identity::self_signed(&["localhost"]).unwrap());

/// 走哪种传输。`MemoryEncoded` 是打开强制编码的内存通道。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Memory,
    MemoryEncoded,
    Quic,
    Ws,
}

pub const ALL: [Kind; 4] = [Kind::Memory, Kind::MemoryEncoded, Kind::Quic, Kind::Ws];
pub const NETWORK: [Kind; 2] = [Kind::Quic, Kind::Ws];

pub fn id(s: &str) -> Identifier {
    Identifier::parse(s).unwrap()
}

/// 同时监听 QUIC 和 WebSocket 的传输层服务端，也能 `connect_local`。
pub fn listen_net(limits: Limits) -> Listener {
    let any = "127.0.0.1:0".parse().unwrap();
    let mut c = ServerConfig::new("test");
    c.limits = limits;
    c.quic = Some(QuicBind { addr: any, identity: IDENTITY.clone() });
    c.ws = Some(WsBind::new(any));
    NET.listen(c).unwrap()
}

/// 传输层的一条客户端连接。直接用它可以手写字节，模拟坏的客户端。
pub fn connect_net(l: &Listener, kind: Kind, limits: Limits) -> Box<dyn net::Connection> {
    let mut c = ClientConfig::new("test");
    c.limits = limits;
    c.quic_timeout = LONG;
    c.ws_timeout = LONG;
    let (scheme, port, path) = match kind {
        Kind::Memory | Kind::MemoryEncoded => return l.connect_local(c).unwrap(),
        Kind::Quic => (Scheme::Quic, l.quic_addr().unwrap().port(), ""),
        Kind::Ws => (Scheme::Ws, l.ws_addr().unwrap().port(), "/"),
    };
    let address = Address { scheme, host: "127.0.0.1".into(), port, path: path.into() };
    let target = Target { address, auth: ServerAuth::Insecure };
    let mut pending = NET.connect(vec![target], c);
    pending.wait_timeout(LONG).expect("连接一直没有结果").unwrap_or_else(|e| panic!("{kind:?} 连不上：{e}"))
}

/// 一对传输层连接（客户端、服务端），给直接测 [`Connection`] 的用。`Listener` 要留着。
pub fn net_pair(kind: Kind, limits: Limits) -> (Box<dyn net::Connection>, Box<dyn net::Connection>, Listener) {
    let l = listen_net(limits.clone());
    let client = connect_net(&l, kind, limits);
    let server = l.accept_timeout(LONG).expect("服务端没有接到连接");
    (client, server, l)
}

/// 默认的连接设置；`MemoryEncoded` 打开强制编码。
pub fn options(kind: Kind) -> ConnectionOptions {
    ConnectionOptions { force_encode: kind == Kind::MemoryEncoded, ..Default::default() }
}

/// 等一个条件成立，每次先做 `step`。
pub fn wait_until(what: &str, mut step: impl FnMut() -> bool) {
    let end = Instant::now() + LONG;
    while !step() {
        assert!(Instant::now() < end, "等不到：{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 没有登记模组消息、也没有另加游戏包的包表。
pub fn plain_protocols() -> Protocols {
    Protocols::new(Arc::default(), |b| b, |b| b).unwrap()
}

/// 测试用的服务端回调：给出 `data`，其余默认；`deny` 有值时拒绝登录，`spawn_ready` 为假时停在等出生点。
pub struct Hooks {
    pub data: Arc<ServerData>,
    pub deny: Option<Component>,
    pub spawn_ready: bool,
}

impl Default for Hooks {
    fn default() -> Self {
        Hooks { data: Arc::default(), deny: None, spawn_ready: true }
    }
}

impl ServerHooks for Hooks {
    fn server_data(&mut self, _: &GameProfile) -> Arc<ServerData> {
        self.data.clone()
    }

    fn can_player_login(&mut self, _: Option<std::net::IpAddr>, _: &GameProfile) -> Option<Component> {
        self.deny.clone()
    }

    fn prepare_spawn(&mut self, _: &ConnectionHandle) -> Result<bool, String> {
        Ok(self.spawn_ready)
    }
}

/// 一个服务端，和它按次序收到的事件。
pub struct Server {
    pub inner: ServerConnectionListener,
    pub hooks: Hooks,
    pub events: Vec<ServerEvent>,
}

impl Server {
    pub fn new(protocols: Protocols, options: ServerOptions, data: ServerData) -> Server {
        let listener = listen_net(Limits::default());
        Server {
            inner: ServerConnectionListener::new(listener, protocols, options),
            hooks: Hooks { data: Arc::new(data), ..Default::default() },
            events: Vec::new(),
        }
    }

    /// `tick` 一次再 `process` 一次，模组处理器拿到的对象是 `()`。
    pub fn step(&mut self) {
        self.inner.tick(&mut self.hooks);
        let events = &mut self.events;
        self.inner.process(&mut (), |_, e| events.push(e));
    }

    pub fn joined(&self) -> usize {
        self.events.iter().filter(|e| matches!(e, ServerEvent::PlayerJoined { .. })).count()
    }

    pub fn left(&self) -> Vec<LeaveReason> {
        let left = |e: &ServerEvent| match e {
            ServerEvent::PlayerLeft { reason, .. } => Some(reason.clone()),
            _ => None,
        };
        self.events.iter().filter_map(left).collect()
    }
}

/// 一个客户端，和它按次序收到的事件。
pub struct Client {
    pub inner: ClientConnection,
    pub events: Vec<ClientEvent>,
}

impl Client {
    /// `MemoryEncoded` 时客户端这边也打开强制编码；服务端那边要在 `ServerOptions` 里自己打开。
    pub fn connect(server: &Server, kind: Kind, protocols: Protocols, mut options: ClientOptions) -> Client {
        options.connection.force_encode = kind == Kind::MemoryEncoded;
        let connection = connect_net(server.inner.listener(), kind, Limits::default());
        Client { inner: ClientConnection::new(connection, protocols, options), events: Vec::new() }
    }

    pub fn step(&mut self) {
        self.step_with(&mut ());
    }

    pub fn step_with(&mut self, hooks: &mut dyn ClientHooks) {
        self.inner.tick(hooks);
        let events = &mut self.events;
        self.inner.process(&mut (), |_, e| events.push(e));
    }

    /// 最近一次进游戏时拿到的注册表。
    pub fn registries(&self) -> Option<&Arc<RegistryAccess>> {
        self.events.iter().rev().find_map(|e| match e {
            ClientEvent::Joined { registries, .. } => Some(registries),
            _ => None,
        })
    }

    pub fn joined(&self) -> bool {
        self.registries().is_some()
    }

    /// 断开的原因。
    pub fn disconnected(&self) -> Option<&Component> {
        self.events.iter().find_map(|e| match e {
            ClientEvent::Disconnected { reason, .. } => Some(reason),
            _ => None,
        })
    }
}

/// 轮流推进两端，直到客户端进了游戏、服务端也报告了。
pub fn join(server: &mut Server, client: &mut Client) {
    let before = server.joined();
    wait_until("进入游戏", || {
        server.step();
        client.step();
        if let Some(reason) = client.disconnected() {
            panic!("没进游戏就断开了：{reason}");
        }
        client.joined() && server.joined() > before
    });
}

/// 轮流推进两端，直到客户端断开，返回原因。
pub fn wait_disconnected(server: &mut Server, client: &mut Client) -> Component {
    wait_until("客户端断开", || {
        server.step();
        client.step();
        client.disconnected().is_some()
    });
    client.disconnected().unwrap().clone()
}
