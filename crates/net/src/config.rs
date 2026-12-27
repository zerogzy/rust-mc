use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;

use crate::cert::Identity;
use crate::conn::ConnInfo;

/// 后台线程的设置。
#[derive(Clone, Debug)]
pub struct NetConfig {
    /// 网络线程数，至少 1。
    pub threads: usize,
}

impl Default for NetConfig {
    fn default() -> Self {
        NetConfig { threads: 2 }
    }
}

impl NetConfig {
    /// 专用服务器用的：按这台机器的核数，2 到 4 个线程。
    ///
    /// 500 条 QUIC 连接时 2 个线程会忙满，收包的任务排不上，数据报在套接字的缓冲里溢出、延迟到半秒以上；
    /// 4 个线程时好得多，机器本身忙的话仍会丢一些（数字在引入它的提交里）。闲着的线程不占 CPU。
    pub fn server() -> Self {
        Self::for_cores(std::thread::available_parallelism().map_or(2, |n| n.get()))
    }

    fn for_cores(cores: usize) -> Self {
        NetConfig { threads: cores.clamp(2, 4) }
    }
}

/// QUIC 的拥塞控制。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Congestion {
    /// 每次丢包都当成拥塞，线路随机丢包时很慢。
    Cubic,
    /// 按量出来的带宽和往返时间发，随机丢包基本不影响（用户 2026-12-26 定为默认）。`quinn` 标成实验性的。
    #[default]
    Bbr,
}

/// 单个连接的上限。两端各设各的，不用一样。
#[derive(Clone, Debug)]
pub struct Limits {
    /// 能收的单条可靠消息（解压后），也是自己能发的上限。握手时告诉对端。
    pub max_message: usize,
    /// 每条可靠通道的发送队列（字节，每条消息另算 64）。空队列总能放一条。
    pub send_queue: usize,
    /// 每条可靠通道的接收队列。
    pub recv_queue: usize,
    /// 不可靠通道的收发队列，满了丢最旧的。
    pub unreliable_queue: usize,
    /// 超过这么多字节的可靠消息压缩；`None` 不压缩（收到压缩的照样能解）。
    pub compress_over: Option<usize>,
    /// 每秒最多发、收多少字节。
    pub send_rate: Option<u64>,
    pub recv_rate: Option<u64>,
    /// 这么久没收到任何东西就算断了。
    pub idle_timeout: Duration,
    pub congestion: Congestion,
    /// WebSocket 的内核发送缓冲（字节）。越小，丢包时不可靠消息越新，吞吐上限越低（约等于它除以往返时间）。
    /// `None` 用系统默认。
    pub ws_send_buffer: Option<u32>,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_message: 8 << 20,
            send_queue: 4 << 20,
            recv_queue: 4 << 20,
            unreliable_queue: 64 << 10,
            compress_over: Some(1024),
            send_rate: None,
            recv_rate: None,
            idle_timeout: Duration::from_secs(15),
            congestion: Congestion::default(),
            ws_send_buffer: Some(256 << 10),
        }
    }
}

/// 握手时上层的检查。看到对端的来历和数据，放行时返回要带给对端的数据（客户端的检查返回什么都不用），
/// 不放行时返回原因，原样显示给对方的玩家。在网络线程上跑，可以算一会儿，不能一直卡着。
pub type HandshakeCheck = Arc<dyn Fn(&ConnInfo) -> Result<Bytes, String> + Send + Sync>;

#[derive(Clone)]
pub struct ClientConfig {
    pub game_version: String,
    /// 带给服务端检查函数的数据，最多 `MAX_HANDSHAKE_PAYLOAD`。
    pub payload: Bytes,
    /// 看服务端回的数据，不接受就断开。
    pub check: Option<HandshakeCheck>,
    pub limits: Limits,
    /// 每个地址最多试多久。
    pub quic_timeout: Duration,
    pub ws_timeout: Duration,
}

impl ClientConfig {
    pub fn new(game_version: impl Into<String>) -> Self {
        ClientConfig {
            game_version: game_version.into(),
            payload: Bytes::new(),
            check: None,
            limits: Limits::default(),
            quic_timeout: Duration::from_secs(3),
            ws_timeout: Duration::from_secs(5),
        }
    }
}

#[derive(Clone)]
pub struct QuicBind {
    pub addr: SocketAddr,
    pub identity: Identity,
}

#[derive(Clone)]
pub struct WsBind {
    pub addr: SocketAddr,
    /// 只在这个路径上接受升级，别的回 404。以 `/` 开头。
    pub path: String,
    /// 有证书就是 `wss://`，没有就是 `ws://`（放在反向代理后面）。
    pub identity: Option<Identity>,
    /// 直接连过来的地址在这里面时，才从 `real_ip_header` 取客户端的真实地址。
    pub trusted_proxies: Vec<IpRange>,
    /// 默认 `X-Forwarded-For`；Cloudflare 可以用 `CF-Connecting-IP`。
    pub real_ip_header: String,
}

impl WsBind {
    pub fn new(addr: SocketAddr) -> Self {
        WsBind {
            addr,
            path: "/".into(),
            identity: None,
            trusted_proxies: Vec::new(),
            real_ip_header: "X-Forwarded-For".into(),
        }
    }
}

#[derive(Clone)]
pub struct ServerConfig {
    pub game_version: String,
    /// `None` 时谁都放行，回空数据。
    pub check: Option<HandshakeCheck>,
    pub limits: Limits,
    pub quic: Option<QuicBind>,
    pub ws: Option<WsBind>,
    /// 连接数上限（含内存通道的）。超过的在握手时得到 `Full`。
    pub max_connections: usize,
    /// 一个地址（认过代理的）最多几条连接，超过的也得到 `Full`；None 不限。内存通道没有地址，不算。
    pub max_connections_per_ip: Option<usize>,
    /// 同时在握手的上限，超过的直接断开。
    pub max_handshakes: usize,
    pub handshake_timeout: Duration,
}

impl ServerConfig {
    pub fn new(game_version: impl Into<String>) -> Self {
        ServerConfig {
            game_version: game_version.into(),
            check: None,
            limits: Limits::default(),
            quic: None,
            ws: None,
            max_connections: 128,
            max_connections_per_ip: None,
            max_handshakes: 64,
            handshake_timeout: Duration::from_secs(5),
        }
    }
}

/// 一段 IP，写成 `10.0.0.0/8`、`::1/128`，或者单个 IP。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpRange {
    base: IpAddr,
    prefix: u8,
}

impl IpRange {
    pub fn contains(&self, ip: IpAddr) -> bool {
        // 双栈套接字上 IPv4 会写成 ::ffff:a.b.c.d。
        match (self.base, ip.to_canonical()) {
            (IpAddr::V4(a), IpAddr::V4(b)) => {
                let mask = u32::MAX.checked_shl(32 - self.prefix as u32).unwrap_or(0);
                a.to_bits() & mask == b.to_bits() & mask
            }
            (IpAddr::V6(a), IpAddr::V6(b)) => {
                let mask = u128::MAX.checked_shl(128 - self.prefix as u32).unwrap_or(0);
                a.to_bits() & mask == b.to_bits() & mask
            }
            _ => false,
        }
    }
}

impl FromStr for IpRange {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("不是 IP 段：{s}");
        let (ip, prefix) = match s.split_once('/') {
            Some((ip, p)) => (ip, Some(p.parse::<u8>().map_err(|_| bad())?)),
            None => (s, None),
        };
        let base: IpAddr = ip.parse().map_err(|_| bad())?;
        let max = if base.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.unwrap_or(max);
        if prefix > max { Err(bad()) } else { Ok(IpRange { base, prefix }) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ip_ranges() {
        let r: IpRange = "10.0.0.0/8".parse().unwrap();
        assert!(r.contains("10.200.0.1".parse().unwrap()));
        assert!(r.contains("::ffff:10.1.1.1".parse().unwrap()));
        assert!(!r.contains("11.0.0.1".parse().unwrap()));
        assert!(!r.contains("::1".parse().unwrap()));
        let all: IpRange = "0.0.0.0/0".parse().unwrap();
        assert!(all.contains("255.1.2.3".parse().unwrap()));
        let one: IpRange = "::1".parse().unwrap();
        assert!(one.contains("::1".parse().unwrap()));
        assert!(!one.contains("::2".parse().unwrap()));
        for bad in ["", "1.2.3.4/33", "::/129", "a/8", "1.2.3.4/x"] {
            assert!(bad.parse::<IpRange>().is_err(), "{bad}");
        }
    }

    #[test]
    fn server_threads_follow_the_cores() {
        for (cores, threads) in [(1, 2), (2, 2), (3, 3), (4, 4), (64, 4)] {
            assert_eq!(NetConfig::for_cores(cores).threads, threads, "{cores} 个核");
        }
        let here = std::thread::available_parallelism().unwrap().get();
        assert_eq!(NetConfig::server().threads, NetConfig::for_cores(here).threads);
    }

    /// 用户 2026-12-26 定的。
    #[test]
    fn default_congestion_is_bbr() {
        assert_eq!(Limits::default().congestion, Congestion::Bbr);
    }
}
