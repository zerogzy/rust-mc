//! 场景测试共用的准备：起服务端、按三种实现各连一条。只用回环地址，端口由系统分配。
#![allow(dead_code)]

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use net::{
    Address, Channel, ClientConfig, CloseReason, ConnectError, Connection, Identity, Limits, Listener, Message, Net,
    NetConfig, QuicBind, Scheme, ServerAuth, ServerConfig, Target, WsBind,
};

pub const VERSION: &str = "test";
/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
pub const LONG: Duration = Duration::from_secs(20);

/// 整个测试程序共用一个 `Net`。
pub static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());
/// 共用的自签名证书。
pub static IDENTITY: LazyLock<Identity> = LazyLock::new(|| Identity::self_signed(&["localhost"]).unwrap());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Memory,
    Quic,
    Ws,
}

pub const ALL: [Kind; 3] = [Kind::Memory, Kind::Quic, Kind::Ws];
pub const NETWORK: [Kind; 2] = [Kind::Quic, Kind::Ws];

pub fn client_config() -> ClientConfig {
    ClientConfig::new(VERSION)
}

pub fn server_config() -> ServerConfig {
    ServerConfig::new(VERSION)
}

/// 给配置加上回环监听：QUIC 用 `IDENTITY`，WebSocket 是不加密的 `ws://`、路径 `/`。
pub fn with_binds(mut c: ServerConfig) -> ServerConfig {
    let any = "127.0.0.1:0".parse().unwrap();
    c.quic.get_or_insert_with(|| QuicBind { addr: any, identity: IDENTITY.clone() });
    c.ws.get_or_insert_with(|| WsBind::new(any));
    c
}

/// 同时监听 QUIC 和 WebSocket 的服务端，也能 `connect_local`。
pub fn listen(c: ServerConfig) -> Listener {
    NET.listen(with_binds(c)).unwrap()
}

pub fn address(scheme: Scheme, port: u16) -> Address {
    let path = if scheme == Scheme::Quic { String::new() } else { "/".into() };
    Address { scheme, host: "127.0.0.1".into(), port, path }
}

/// 不验证证书的目标，只能是回环地址。
pub fn target(scheme: Scheme, port: u16) -> Target {
    Target { address: address(scheme, port), auth: ServerAuth::Insecure }
}

/// 等连接有结果。
pub fn connect_to(targets: Vec<Target>, c: ClientConfig) -> Result<Box<dyn Connection>, ConnectError> {
    NET.connect(targets, c).wait_timeout(LONG).expect("连接一直没有结果")
}

/// 用某一种实现连到 `listen` 开的服务端（只有客户端那一头，服务端那头自己 `accept_timeout`）。
pub fn connect(l: &Listener, kind: Kind, c: ClientConfig) -> Result<Box<dyn Connection>, ConnectError> {
    match kind {
        Kind::Memory => l.connect_local(c),
        Kind::Quic => connect_to(vec![target(Scheme::Quic, l.quic_addr().unwrap().port())], c),
        Kind::Ws => connect_to(vec![target(Scheme::Ws, l.ws_addr().unwrap().port())], c),
    }
}

/// 一对连好的连接。
pub struct Pair {
    pub client: Box<dyn Connection>,
    pub server: Box<dyn Connection>,
    pub listener: Listener,
}

pub fn pair_with(kind: Kind, s: ServerConfig, c: ClientConfig) -> Pair {
    let listener = listen(s);
    let client = connect(&listener, kind, c).unwrap_or_else(|e| panic!("{kind:?} 连不上：{e}"));
    let server = listener.accept_timeout(LONG).expect("服务端没有接到连接");
    Pair { client, server, listener }
}

pub fn pair(kind: Kind) -> Pair {
    pair_with(kind, server_config(), client_config())
}

/// 两端用同样的 `Limits`。
pub fn pair_limits(kind: Kind, limits: Limits) -> Pair {
    let mut s = server_config();
    s.limits = limits.clone();
    let mut c = client_config();
    c.limits = limits;
    pair_with(kind, s, c)
}

/// 排不进去就过一会儿再试，直到排进去。
pub fn send(c: &dyn Connection, ch: Channel, m: impl Into<Message>) {
    let mut m = m.into();
    let end = Instant::now() + LONG;
    loop {
        match c.try_send(ch, m) {
            Ok(()) => return,
            Err(net::SendError::Full(back)) => m = back,
            Err(e) => panic!("发不出去：{e}"),
        }
        assert!(Instant::now() < end, "发送队列一直是满的");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 等下一条消息。
pub fn recv(c: &dyn Connection) -> (Channel, net::Bytes) {
    match c.recv_timeout(LONG) {
        Ok(Some((ch, m))) => (ch, m.into_bytes()),
        Ok(None) => panic!("一直没有收到消息"),
        Err(e) => panic!("连接关了：{e}"),
    }
}

/// 读掉剩下的，直到连接关闭，返回原因。
pub fn wait_closed(c: &dyn Connection) -> CloseReason {
    let end = Instant::now() + LONG;
    while Instant::now() < end {
        if let Err(e) = c.recv_timeout(Duration::from_millis(200)) {
            return e;
        }
    }
    panic!("连接一直没有关");
}

/// 等一个条件成立。
pub fn wait_until(what: &str, limit: Duration, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + limit;
    while !f() {
        assert!(Instant::now() < end, "等不到：{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// 固定种子的随机字节，压不动。
pub fn random_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut v = Vec::with_capacity(len + 8);
    while v.len() < len {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        v.extend_from_slice(&s.to_le_bytes());
    }
    v.truncate(len);
    v
}

