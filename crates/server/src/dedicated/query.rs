//! 查询协议（GS4）：给服务器列表网站问说明、人数、玩家名单。照 `server/rcon/thread/QueryThreadGs4`。
//!
//! 和原版不同：不另起线程，每刻答一次；令牌从对方的地址算出来，不用记着每个问过的人。

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

/// 令牌多久换一次；上一个还认。
const CHALLENGE_TIME: Duration = Duration::from_secs(30);
/// 一刻最多看几个包，免得有人猛发时拖住服务器。
const MAX_PER_TICK: usize = 256;

pub(super) struct Query {
    socket: UdpSocket,
    host_ip: String,
    secret: RandomState,
    start: Instant,
}

/// 回答里要的。
pub(super) struct Info {
    pub motd: String,
    pub world: String,
    pub players: Vec<String>,
    pub max_players: i32,
    pub port: u16,
}

impl Query {
    /// `server_ip` 是配置里写的，空的时候回答里写本机名字对应的地址。
    pub fn listen(addr: SocketAddr, server_ip: &str) -> std::io::Result<Query> {
        let socket = UdpSocket::bind(addr)?;
        socket.set_nonblocking(true)?;
        let host_ip = if server_ip.is_empty() { local_host() } else { server_ip.to_owned() };
        Ok(Query { socket, host_ip, secret: RandomState::new(), start: Instant::now() })
    }

    pub fn addr(&self) -> Option<SocketAddr> {
        self.socket.local_addr().ok()
    }

    pub fn poll(&self, info: impl Fn() -> Info) {
        let mut buf = [0; 1460];
        for _ in 0..MAX_PER_TICK {
            match self.socket.recv_from(&mut buf) {
                Ok((n, from)) => {
                    if let Some(answer) = self.answer(&buf[..n], from, &info) {
                        let _ = self.socket.send_to(&answer, from);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                // 包太长，或者上次回的那个人不在了：不影响下一个
                Err(_) => {}
            }
        }
    }

    fn challenge(&self, from: SocketAddr, age: u64) -> Option<i32> {
        let now = self.start.elapsed().as_secs() / CHALLENGE_TIME.as_secs();
        Some((self.secret.hash_one((from, now.checked_sub(age)?)) % (1 << 24)) as i32)
    }

    fn answer(&self, packet: &[u8], from: SocketAddr, info: &impl Fn() -> Info) -> Option<Vec<u8>> {
        let (head, rest) = packet.split_first_chunk::<3>()?;
        if head[..2] != [0xFE, 0xFD] {
            return None;
        }
        // 对方自己编的号，原样还回去
        let (ident, rest) = rest.split_first_chunk::<4>()?;
        let mut out = Answer(vec![head[2]]);
        out.0.extend_from_slice(ident);
        match head[2] {
            9 => out.text(&self.challenge(from, 0)?.to_string()),
            0 => {
                let token = i32::from_be_bytes(*rest.first_chunk()?);
                if ![0, 1].into_iter().any(|age| self.challenge(from, age) == Some(token)) {
                    return None;
                }
                let info = info();
                match packet.len() {
                    15 => self.full(&mut out, &info),
                    _ => self.basic(&mut out, &info),
                }
            }
            _ => return None,
        }
        Some(out.0)
    }

    fn basic(&self, out: &mut Answer, i: &Info) {
        for text in [&i.motd, "SMP", &i.world, &i.players.len().to_string(), &i.max_players.to_string()] {
            out.text(text);
        }
        out.0.extend_from_slice(&i.port.to_le_bytes());
        out.text(&self.host_ip);
    }

    fn full(&self, out: &mut Answer, i: &Info) {
        out.text("splitnum");
        out.0.extend_from_slice(&[128, 0]);
        for (key, value) in [
            ("hostname", i.motd.as_str()),
            ("gametype", "SMP"),
            ("game_id", "MINECRAFT"),
            ("version", protocol::GAME_VERSION),
            ("plugins", ""),
            ("map", &i.world),
            ("numplayers", &i.players.len().to_string()),
            ("maxplayers", &i.max_players.to_string()),
            ("hostport", &i.port.to_string()),
            ("hostip", &self.host_ip),
        ] {
            out.text(key);
            out.text(value);
        }
        out.0.extend_from_slice(&[0, 1]);
        out.text("player_");
        out.0.push(0);
        i.players.iter().for_each(|p| out.text(p));
        out.0.push(0);
    }
}

struct Answer(Vec<u8>);

impl Answer {
    fn text(&mut self, s: &str) {
        self.0.extend_from_slice(s.as_bytes());
        self.0.push(0);
    }
}

/// `InetAddress.getLocalHost`：本机的名字查出来的地址，查不到是 `0.0.0.0`。
fn local_host() -> String {
    let name = std::env::var("COMPUTERNAME").ok().or_else(|| std::fs::read_to_string("/etc/hostname").ok()).unwrap_or_default();
    let found = (name.trim(), 0).to_socket_addrs().ok().and_then(|mut all| all.find(SocketAddr::is_ipv4));
    found.map_or(IpAddr::from([0; 4]), |a| a.ip()).to_string()
}
