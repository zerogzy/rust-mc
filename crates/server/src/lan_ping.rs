//! 局域网广播：开放的世界每隔一会儿说一声自己在哪，列表页听着（openspec 变更 open-to-lan D4）。
//! 照 26.3 `LanServerPinger`、`LanServerDetection`；末尾多一段本项目的版本，只认带这一段的。

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel};
use std::time::Duration;

use socket2::{Domain, Protocol, Socket, Type};

pub const GROUP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(224, 0, 2, 60), 4445);
const PING_INTERVAL: Duration = Duration::from_millis(1500);
/// 说明最多几个字符。
const MAX_MOTD: usize = 256;
/// 发出去的说明最多几个字节：整个包要放进 1024 字节的缓冲区。
const MAX_MOTD_BYTES: usize = 700;
/// 收到了还没取走的最多留几个，再多的丢掉。
const MAX_WAITING: usize = 64;
/// 收包时隔多久看一次该不该停。
const POLL: Duration = Duration::from_millis(200);

const MARKS: [&str; 6] = ["[MOTD]", "[/MOTD]", "[AD]", "[/AD]", "[RMC]", "[/RMC]"];

/// 一次广播里说的。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ping {
    pub motd: String,
    pub port: u16,
    pub version: String,
}

impl Ping {
    pub fn encode(&self) -> String {
        let mut motd = clean(&self.motd);
        motd.truncate(motd.floor_char_boundary(MAX_MOTD_BYTES));
        // 混进标记，对面会认错端口
        if MARKS.iter().any(|m| motd.contains(m)) {
            motd = motd.replace('[', "(").replace(']', ")");
        }
        format!("[MOTD]{motd}[/MOTD][AD]{}[/AD][RMC]{}[/RMC]", self.port, self.version)
    }

    /// 前两段照 `LanServerPinger.parseMotd`、`parseAddress`。
    pub fn parse(s: &str) -> Option<Ping> {
        let (motd, rest) = s.split_once("[MOTD]")?.1.split_once("[/MOTD]")?;
        if rest.contains("[/MOTD]") {
            return None;
        }
        let between = |open: &str, close: &str| Some(rest.split_once(open)?.1.split_once(close)?.0);
        let port = between("[AD]", "[/AD]")?.parse().ok().filter(|p| *p != 0)?;
        Some(Ping { motd: clean(motd), port, version: clean(between("[RMC]", "[/RMC]")?) })
    }
}

/// 去掉控制字符，太长的截断。
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(MAX_MOTD).collect()
}

/// 每 1.5 秒广播一次，丢掉就停。
pub struct Announcer {
    _stop: Sender<()>,
}

impl Announcer {
    pub fn start(ping: &Ping, to: SocketAddr) -> std::io::Result<Announcer> {
        let text = ping.encode();
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        let (stop, stopped) = channel();
        std::thread::Builder::new().name("LanServerPinger".into()).spawn(move || {
            loop {
                // 原版发不出去就不再发了；这里接着试，网线可能一会儿就插上
                let _ = socket.send_to(text.as_bytes(), to);
                if stopped.recv_timeout(PING_INTERVAL) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        })?;
        Ok(Announcer { _stop: stop })
    }
}

/// 听广播，丢掉就停。
pub struct Detector {
    found: Receiver<(Ping, SocketAddr)>,
    stop: Arc<AtomicBool>,
    addr: SocketAddr,
}

impl Detector {
    /// 听真的组播地址。端口让几个客户端共用。
    pub fn multicast() -> std::io::Result<Detector> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        socket.set_reuse_address(true)?;
        socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, GROUP.port())).into())?;
        socket.join_multicast_v4(GROUP.ip(), &Ipv4Addr::UNSPECIFIED)?;
        Detector::listen(socket.into())
    }

    pub fn listen(socket: UdpSocket) -> std::io::Result<Detector> {
        socket.set_read_timeout(Some(POLL))?;
        let addr = socket.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, found) = sync_channel(MAX_WAITING);
        let stopped = stop.clone();
        std::thread::Builder::new().name("LanServerDetector".into()).spawn(move || {
            let mut buf = [0; 1500];
            while !stopped.load(Ordering::Relaxed) {
                match socket.recv_from(&mut buf) {
                    Ok((n, from)) => {
                        if let Some(p) = Ping::parse(&String::from_utf8_lossy(&buf[..n])) {
                            let _ = tx.try_send((p.clone(), SocketAddr::new(from.ip(), p.port)));
                        }
                    }
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    // 网卡没了之类的，别空转
                    Err(_) => std::thread::sleep(POLL),
                }
            }
        })?;
        Ok(Detector { found, stop, addr })
    }

    /// 取一个收到的：说了什么，照它连哪里。不等。
    pub fn poll(&self) -> Option<(Ping, SocketAddr)> {
        self.found.try_recv().ok()
    }

    /// 在哪听着。
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for Detector {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
