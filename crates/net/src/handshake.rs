//! 握手：传输版本、游戏版本、连接数、上层的检查（design.md D6、D12）。QUIC 和 WebSocket 共用，内存通道走同样的检查。

use bytes::Bytes;
use tokio::sync::watch;

use crate::config::{ClientConfig, HandshakeCheck, Limits, ServerConfig};
use crate::conn::{ConnInfo, ConnectError, Connection, RejectCode, TransportKind};
use crate::link::{Link, Slot, Taken, start};
use crate::secure::{Exchange, PUBLIC_KEY};
use crate::wire::Wire;
use crate::{MAX_HANDSHAKE_PAYLOAD, TRANSPORT_VERSION, memory};

const MAGIC: [u8; 4] = *b"RMCN";
const MAX_VERSION: usize = 256;
const MAX_REASON: usize = 4096;
/// 一条握手数据的上限。
pub(crate) const MAX_LEN: usize = MAX_HANDSHAKE_PAYLOAD + MAX_VERSION + PUBLIC_KEY + 32;

#[derive(Debug, PartialEq)]
pub(crate) enum Packet {
    Hello(Side),
    Welcome(Side),
    Reject(RejectCode, String),
}

/// 一端介绍自己。
#[derive(Debug, PartialEq)]
pub(crate) struct Side {
    pub max_message: u32,
    /// 这条连接临时的 X25519 公钥。
    pub key: [u8; PUBLIC_KEY],
    pub game_version: String,
    pub payload: Bytes,
}

impl Side {
    fn new(limits: &Limits, key: [u8; PUBLIC_KEY], game_version: &str, payload: Bytes) -> Side {
        let max_message = u32::try_from(limits.max_message).unwrap_or(u32::MAX);
        Side { max_message, key, game_version: game_version.into(), payload }
    }
}

fn cut(s: &str, max: usize) -> &str {
    let end = (0..=s.len().min(max)).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0);
    &s[..end]
}

impl Packet {
    pub fn encode(&self) -> Bytes {
        let mut v = MAGIC.to_vec();
        v.extend_from_slice(&TRANSPORT_VERSION.to_le_bytes());
        let text = |v: &mut Vec<u8>, s: &str| {
            v.extend_from_slice(&(s.len() as u16).to_le_bytes());
            v.extend_from_slice(s.as_bytes());
        };
        match self {
            Packet::Hello(s) | Packet::Welcome(s) => {
                v.push(matches!(self, Packet::Welcome(_)) as u8);
                v.extend_from_slice(&s.max_message.to_le_bytes());
                v.extend_from_slice(&s.key);
                text(&mut v, &s.game_version);
                v.extend_from_slice(&(s.payload.len() as u32).to_le_bytes());
                v.extend_from_slice(&s.payload);
            }
            Packet::Reject(code, reason) => {
                v.push(2);
                v.push(match code {
                    RejectCode::Protocol => 0,
                    RejectCode::GameVersion => 1,
                    RejectCode::Check => 2,
                    RejectCode::Full => 3,
                });
                text(&mut v, cut(reason, MAX_REASON));
            }
        }
        v.into()
    }

    /// `Err((版本不同, 原因))`。`Reject` 在版本不同时也读。
    pub fn decode(data: &Bytes) -> Result<Packet, (bool, String)> {
        let mut r = Reader(data);
        let bad = || (false, "握手数据不对".to_owned());
        if r.take(4).ok_or_else(bad)? != MAGIC {
            return Err((false, "对方说的不是这个游戏的协议".into()));
        }
        let version = r.u16().ok_or_else(bad)?;
        let kind = r.take(1).map(|k| k[0]);
        // 版本不同时后面的内容可能完全变了，先报版本。
        if kind != Some(2) && version != TRANSPORT_VERSION {
            return Err((true, format!("联机协议的版本不同：服务器是 {TRANSPORT_VERSION}，客户端是 {version}")));
        }
        let mut parse = || -> Option<Packet> {
            let kind = kind?;
            if kind == 2 {
                let code = match r.take(1)?[0] {
                    0 => RejectCode::Protocol,
                    1 => RejectCode::GameVersion,
                    2 => RejectCode::Check,
                    3 => RejectCode::Full,
                    _ => return None,
                };
                return Some(Packet::Reject(code, r.text(MAX_REASON)?));
            }
            let max_message = r.u32()?;
            let key = r.take(PUBLIC_KEY)?.try_into().ok()?;
            let game_version = r.text(MAX_VERSION)?;
            let n = r.u32()? as usize;
            if n > MAX_HANDSHAKE_PAYLOAD || n != r.0.len() {
                return None;
            }
            let side = Side { max_message, key, game_version, payload: Bytes::copy_from_slice(r.0) };
            match kind {
                0 => Some(Packet::Hello(side)),
                1 => Some(Packet::Welcome(side)),
                _ => None,
            }
        };
        parse().ok_or_else(bad)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn text(&mut self, max: usize) -> Option<String> {
        let n = self.u16()? as usize;
        if n > max {
            return None;
        }
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
}

/// 握手失败：换下一个地址，还是就此打住。
pub(crate) enum Failure {
    Line(String),
    Fatal(ConnectError),
}

impl From<String> for Failure {
    fn from(s: String) -> Failure {
        Failure::Line(s)
    }
}

/// 配置里的字符串和数据太长时先报出来，不等对端拒绝。
pub(crate) fn check_config(game_version: &str, payload: &Bytes) -> Result<(), String> {
    if game_version.len() > MAX_VERSION {
        return Err(format!("游戏版本最多 {MAX_VERSION} 字节"));
    }
    if payload.len() > MAX_HANDSHAKE_PAYLOAD {
        return Err(format!("握手数据有 {} 字节，最多 {MAX_HANDSHAKE_PAYLOAD}", payload.len()));
    }
    Ok(())
}

/// 上层的检查可能要算一会儿，别卡住同一个线程上的别的连接。
fn run_check(check: &HandshakeCheck, info: &ConnInfo) -> Result<Bytes, String> {
    match tokio::runtime::Handle::try_current() {
        Ok(_) => tokio::task::block_in_place(|| check(info)),
        Err(_) => check(info),
    }
}

pub(crate) async fn client(
    mut wire: Box<dyn Wire>,
    c: &ClientConfig,
    shutdown: watch::Receiver<bool>,
) -> Result<Box<dyn Connection>, Failure> {
    let peer = wire.peer();
    let exchange = Exchange::new()?;
    let hello = Packet::Hello(Side::new(&c.limits, exchange.public, &c.game_version, c.payload.clone())).encode();
    wire.send_handshake(hello.clone()).await?;
    let answer = wire.recv_handshake().await?;
    let server = match Packet::decode(&answer) {
        Ok(Packet::Welcome(s)) => s,
        Ok(Packet::Reject(code, reason)) => return Err(Failure::Fatal(ConnectError::Rejected { code, reason })),
        Ok(Packet::Hello(_)) => return Err(Failure::Line("握手数据不对".into())),
        Err((_, why)) => return Err(Failure::Line(why)),
    };
    let secrets = exchange.finish(true, &server.key, &hello, &answer, &wire.exported()?)?;
    let info = ConnInfo {
        transport: peer.kind,
        remote: Some(peer.remote),
        ip: Some(peer.ip),
        game_version: server.game_version,
        payload: server.payload,
        session: Some(secrets.session),
    };
    wire.secure(secrets);
    let refused = c.check.as_ref().and_then(|f| run_check(f, &info).err());
    let conn = start(wire, Link::new(info, c.limits.clone(), server.max_message as usize, None), shutdown);
    if let Some(why) = refused {
        conn.close(&why); // 服务端已经放行了，告诉它为什么走
        return Err(Failure::Fatal(ConnectError::CheckFailed(why)));
    }
    Ok(conn)
}

/// 服务端这边定下来放不放行。通过时占一个名额。
fn admit(
    s: &ServerConfig,
    taken: &Taken,
    info: &ConnInfo,
) -> Result<(Bytes, Slot), (RejectCode, String)> {
    if info.game_version != s.game_version {
        let why = format!("游戏版本不同：服务器是 {}，客户端是 {}", s.game_version, info.game_version);
        return Err((RejectCode::GameVersion, why));
    }
    let full = |why: &str| (RejectCode::Full, why.to_owned());
    let mut slot = Slot::take(&taken.all, s.max_connections).ok_or_else(|| full("服务器满了"))?;
    if let (Some(ip), Some(max)) = (info.ip, s.max_connections_per_ip) {
        slot = slot.with_ip(&taken.per_ip, ip, max).ok_or_else(|| full("这个地址的连接太多了"))?;
    }
    let payload = match &s.check {
        Some(f) => run_check(f, info).map_err(|why| (RejectCode::Check, why))?,
        None => Bytes::new(),
    };
    if payload.len() > MAX_HANDSHAKE_PAYLOAD {
        return Err((RejectCode::Check, format!("服务器的握手数据超过 {MAX_HANDSHAKE_PAYLOAD} 字节")));
    }
    Ok((payload, slot))
}

/// 返回 `None` 表示没握成，已经告诉过对方。
pub(crate) async fn server(
    mut wire: Box<dyn Wire>,
    s: &ServerConfig,
    taken: &Taken,
    shutdown: watch::Receiver<bool>,
) -> Option<Box<dyn Connection>> {
    let peer = wire.peer();
    let data = wire.recv_handshake().await.ok()?;
    let result = match Packet::decode(&data) {
        Ok(Packet::Hello(c)) => {
            let info = ConnInfo {
                transport: peer.kind,
                remote: Some(peer.remote),
                ip: Some(peer.ip),
                game_version: c.game_version,
                payload: c.payload,
                session: None,
            };
            admit(s, taken, &info).map(|(payload, slot)| (info, c.max_message, c.key, payload, slot))
        }
        Ok(_) => Err((RejectCode::Protocol, "握手数据不对".into())),
        Err((_, why)) => Err((RejectCode::Protocol, why)),
    };
    match result {
        Ok((mut info, max, key, payload, slot)) => {
            let exchange = Exchange::new().ok()?;
            let welcome = Packet::Welcome(Side::new(&s.limits, exchange.public, &s.game_version, payload)).encode();
            let secrets = exchange.finish(false, &key, &data, &welcome, &wire.exported().ok()?).ok()?;
            wire.send_handshake(welcome).await.ok()?;
            info.session = Some(secrets.session);
            wire.secure(secrets);
            Some(start(wire, Link::new(info, s.limits.clone(), max as usize, Some(slot)), shutdown))
        }
        Err((code, why)) => {
            if wire.send_handshake(Packet::Reject(code, why).encode()).await.is_ok() {
                wire.finish().await;
            }
            None
        }
    }
}

/// 内存通道的握手：同样的检查，在调用的线程上当场做完。返回（客户端的，服务端的）。
pub(crate) fn local(
    c: &ClientConfig,
    s: &ServerConfig,
    taken: &Taken,
) -> Result<(Box<dyn Connection>, Box<dyn Connection>), ConnectError> {
    check_config(&c.game_version, &c.payload).map_err(ConnectError::Config)?;
    let info = |game_version: &str, payload: Bytes| ConnInfo {
        transport: TransportKind::Memory,
        remote: None,
        ip: None,
        game_version: game_version.into(),
        payload,
        session: None,
    };
    let client = info(&c.game_version, c.payload.clone());
    let (payload, slot) =
        admit(s, taken, &client).map_err(|(code, reason)| ConnectError::Rejected { code, reason })?;
    let server = info(&s.game_version, payload);
    if let Some(f) = &c.check {
        run_check(f, &server).map_err(ConnectError::CheckFailed)?;
    }
    Ok(memory::pair((server, &c.limits), (client, &s.limits), slot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side() -> Side {
        Side { max_message: 77, key: [5; PUBLIC_KEY], game_version: "26.3-测试".into(), payload: Bytes::from_static(b"mods") }
    }

    #[test]
    fn round_trip() {
        for p in [
            Packet::Hello(side()),
            Packet::Welcome(side()),
            Packet::Reject(RejectCode::Protocol, "a".into()),
            Packet::Reject(RejectCode::GameVersion, "版本".into()),
            Packet::Reject(RejectCode::Check, String::new()),
            Packet::Reject(RejectCode::Full, "满".into()),
        ] {
            assert_eq!(Packet::decode(&p.encode()).unwrap(), p);
        }
    }

    #[test]
    fn long_reason_is_cut_at_a_char() {
        let b = Packet::Reject(RejectCode::Check, "模".repeat(3000)).encode();
        let Ok(Packet::Reject(_, r)) = Packet::decode(&b) else { panic!() };
        assert!(r.len() <= MAX_REASON && r.len() > MAX_REASON - 3);
    }

    #[test]
    fn other_versions() {
        let change = |p: Packet| {
            let mut b = p.encode().to_vec();
            b[4..6].copy_from_slice(&999u16.to_le_bytes());
            Bytes::from(b)
        };
        assert!(matches!(Packet::decode(&change(Packet::Hello(side()))), Err((true, _))));
        // 以后的版本拒绝我们时，原因照样读得出来
        let r = Packet::Reject(RejectCode::Protocol, "旧了".into());
        assert!(matches!(Packet::decode(&change(r)), Ok(Packet::Reject(RejectCode::Protocol, _))));
    }

    #[test]
    fn garbage_is_an_error() {
        let good = Packet::Hello(side()).encode();
        for n in 0..good.len() {
            assert!(Packet::decode(&good.slice(..n)).is_err(), "截到 {n}");
        }
        let mut long = good.to_vec();
        long.push(0);
        assert!(Packet::decode(&long.into()).is_err());
        for i in 0..good.len() {
            for x in [1u8, 0x80, 0xff] {
                let mut b = good.to_vec();
                b[i] ^= x;
                let _ = Packet::decode(&b.into());
            }
        }
    }
}
