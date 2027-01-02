//! net-transport 的场景测试：「保护」「拥塞控制」「压测」三个需求，和「压缩」里已经压过的消息。
//!
//! 单独成一个程序：断言时限（丢包 5% 时 10 秒发完 10 MB），自己又占满网络线程，和别的能力的测试同时跑会互相抢 CPU 而超时。

mod common;

use std::io::{ErrorKind, Read};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use common::*;
use net::netsim::{Conditions, UdpRelay};
use net::{
    Channel, CloseReason, Congestion, ConnectError, Connection, Limits, Listener, Message, Net, NetConfig, Packet,
    RejectCode, Scheme, SendError, TRANSPORT_VERSION,
};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{EphemeralPrivateKey, UnparsedPublicKey, X25519, agree_ephemeral};
use ring::digest;
use ring::hkdf::{HKDF_SHA256, Salt};
use ring::rand::SystemRandom;
use tokio_tungstenite::tungstenite::{self, WebSocket};

// ---- 自己拼字节的 WebSocket 客户端（线路格式见 net-frame-slim 的 design.md，握手见 net-transport 的 D12） ----

const FRAME_HANDSHAKE: u8 = 0;
const UNRELIABLE: u8 = 28;
/// 可靠块的标志位：这条消息的最后一块、这条消息压缩过。
const LAST: u8 = 1 << 5;
const COMPRESSED: u8 = 1 << 6;
/// 可靠块的内容最多这么长。
const CHUNK: usize = 16 * 1024;

fn is_timeout(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

/// 读一次，最多等 50 毫秒，返回对端是不是已经断开了。
fn tcp_closed(s: &mut TcpStream) -> bool {
    s.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    match s.read(&mut [0; 256]) {
        Ok(n) => n == 0,
        Err(e) => !is_timeout(&e),
    }
}

fn wait_tcp_closed(s: &mut TcpStream, end: Instant, what: &str) {
    while !tcp_closed(s) {
        assert!(Instant::now() < end, "{what}：一直没有被断开");
    }
}

/// 第二项是发送方向的密钥和计数，握手完才有。
struct Raw(WebSocket<TcpStream>, Option<(LessSafeKey, u64)>);

impl Raw {
    /// 只做到 WebSocket 升级完成，不发握手数据。
    fn upgrade(port: u16) -> Raw {
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(LONG)).unwrap();
        stream.set_write_timeout(Some(LONG)).unwrap();
        let (ws, _) = tungstenite::client(format!("ws://127.0.0.1:{port}/"), stream)
            .unwrap_or_else(|e| panic!("WebSocket 升级失败：{e}"));
        Raw(ws, None)
    }

    /// 升级并完成握手。
    fn connect(port: u16) -> Raw {
        let mut raw = Raw::upgrade(port);
        let mut hello = vec![FRAME_HANDSHAKE];
        hello.extend_from_slice(b"RMCN");
        hello.extend_from_slice(&TRANSPORT_VERSION.to_le_bytes());
        hello.push(0); // Hello
        hello.extend_from_slice(&(8u32 << 20).to_le_bytes());
        let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).unwrap();
        hello.extend_from_slice(private.compute_public_key().unwrap().as_ref());
        hello.extend_from_slice(&(VERSION.len() as u16).to_le_bytes());
        hello.extend_from_slice(VERSION.as_bytes());
        hello.extend_from_slice(&0u32.to_le_bytes());
        raw.send(hello.clone());
        let reply = raw.0.read().expect("没有收到握手的回答").into_data();
        assert_eq!(&reply[..5], b"\0RMCN", "回答不是握手数据");
        assert_eq!(reply[7], 1, "回答不是 Welcome");
        raw.1 = Some((client_key(private, &hello[1..], &reply[1..]), 0));
        raw
    }

    /// 握手完以后加密了再发，所以坏的是帧的内容，不是校验。
    fn send(&mut self, frame: Vec<u8>) {
        self.try_send(frame).expect("发不出去");
    }

    fn try_send(&mut self, mut frame: Vec<u8>) -> tungstenite::Result<()> {
        if let Some((key, count)) = &mut self.1 {
            let mut nonce = [0; 12];
            nonce[..8].copy_from_slice(&count.to_le_bytes());
            *count += 1;
            key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut frame).unwrap();
        }
        self.0.send(tungstenite::Message::Binary(frame.into()))
    }

    /// 读到连接断开为止，中间收到的帧（ping、bye）不管。
    fn wait_disconnected(&mut self, end: Instant, what: &str) {
        self.0.get_ref().set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        loop {
            match self.0.read() {
                Ok(tungstenite::Message::Close(_)) => return,
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if is_timeout(&e) => {}
                Err(_) => return,
            }
            assert!(Instant::now() < end, "{what}：一直没有被断开");
        }
    }
}

/// 照 account-login 的 design.md D1 算客户端发送用的密钥。`hello`、`welcome` 不含帧类型。
fn client_key(private: EphemeralPrivateKey, hello: &[u8], welcome: &[u8]) -> LessSafeKey {
    let mut transcript = Vec::new();
    for part in [hello, welcome, b""] {
        transcript.extend_from_slice(&(part.len() as u64).to_le_bytes());
        transcript.extend_from_slice(part);
    }
    let salt = Salt::new(HKDF_SHA256, digest::digest(&digest::SHA256, &transcript).as_ref());
    let server = UnparsedPublicKey::new(&X25519, &welcome[11..43]);
    let secret = agree_ephemeral(private, &server, |s| salt.extract(s)).unwrap();
    let mut key = [0; 32];
    secret.expand(&[b"rmc to server"], HKDF_SHA256).unwrap().fill(&mut key).unwrap();
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).unwrap())
}

fn reliable_frame(channel: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let mut f = vec![channel | flags];
    let mut n = body.len();
    while n >= 0x80 {
        f.push(n as u8 | 0x80);
        n >>= 7;
    }
    f.push(n as u8);
    f.extend_from_slice(body);
    f
}

/// 一条单块的压缩消息：声明的解压后长度，加压缩数据。
fn compressed_frame(declared: u32, data: &[u8]) -> Vec<u8> {
    let mut body = declared.to_le_bytes().to_vec();
    body.extend_from_slice(data);
    reliable_frame(0, LAST | COMPRESSED, &body)
}

/// 手拼的合法 LZ4 块，解压后是 `len` 个 `byte`：一个字面量，一段距离 1 的重复，最后 5 个字面量。
fn lz4_repeat(byte: u8, len: u32) -> Vec<u8> {
    let extra = len as usize - 1 - 19 - 5; // 重复的长度减去标记里能写下的 15 和最短的 4
    let mut v = vec![0x1F, byte, 1, 0];
    v.extend(std::iter::repeat_n(255, extra / 255));
    v.push((extra % 255) as u8);
    v.push(0x50);
    v.extend([byte; 5]);
    v
}

// ---- 两端都用正常接口时的小辅助 ----

fn ws_port(l: &Listener) -> u16 {
    l.ws_addr().unwrap().port()
}

fn accept(l: &Listener) -> Box<dyn Connection> {
    l.accept_timeout(LONG).expect("服务端没有接到连接")
}

/// 两个方向各发一条，确认连接是好的。
fn check_alive(a: &dyn Connection, b: &dyn Connection, what: &str) {
    for (from, to) in [(a, b), (b, a)] {
        send(from, Channel::Reliable(3), what.as_bytes().to_vec());
        let (ch, m) = recv(to);
        assert_eq!((ch, &m[..]), (Channel::Reliable(3), what.as_bytes()), "{what}：收到的不对");
    }
}

/// 新连一个正常的客户端，确认能用。
fn check_new_client(l: &Listener, kind: Kind, what: &str) {
    let c = connect(l, kind, client_config()).unwrap_or_else(|e| panic!("{what}：{kind:?} 新客户端连不上：{e}"));
    let s = accept(l);
    check_alive(&*c, &*s, what);
}

// ---- 保护 ----

/// net-transport / 没收完的消息占的内存有上限 / WebSocket 上几条通道都发一半就停
#[test]
fn half_messages_on_every_channel() {
    const MAX: usize = 256 * 1024;
    let mut c = server_config();
    c.limits.max_message = MAX;
    let other = pair_with(Kind::Ws, c, client_config());
    let mut raw = Raw::connect(ws_port(&other.listener));
    let server = accept(&other.listener);
    // 每条都没到单条上限，只是加起来太多
    let part = vec![7; CHUNK];
    let chunks = MAX / CHUNK - 1;
    assert!(chunks * CHUNK * net::RELIABLE_CHANNELS as usize > MAX + 64 * 1024 * net::RELIABLE_CHANNELS as usize, "前提：加起来超了");
    'all: for ch in 0..net::RELIABLE_CHANNELS {
        for _ in 0..chunks {
            if raw.try_send(reliable_frame(ch, 0, &part)).is_err() {
                break 'all; // 服务端已经断开了，原因在下面看
            }
        }
    }
    let reason = wait_closed(&*server);
    assert!(matches!(&reason, CloseReason::Protocol(why) if why.contains("加起来")), "原因不对：{reason:?}");
    check_alive(&*other.client, &*other.server, "别的连接");
}

/// net-transport / 没收完的消息占的内存有上限 / 正常的一方同时发大消息
#[test]
fn big_messages_on_every_channel_arrive() {
    const MAX: usize = 1 << 20;
    let limits = Limits { max_message: MAX, send_queue: 64 << 20, recv_queue: 64 << 20, ..Default::default() };
    for kind in NETWORK {
        let p = pair_limits(kind, limits.clone());
        let body = |ch: u8| random_bytes(ch as u64 + 1, MAX);
        for ch in 0..net::RELIABLE_CHANNELS {
            send(&*p.client, Channel::Reliable(ch), body(ch));
        }
        let mut got = std::collections::BTreeSet::new();
        for _ in 0..net::RELIABLE_CHANNELS {
            let (Channel::Reliable(ch), m) = recv(&*p.server) else { panic!("{kind:?} 收到了不可靠的") };
            assert!(m == body(ch), "{kind:?} 通道 {ch} 的内容变了");
            assert!(got.insert(ch), "{kind:?} 通道 {ch} 收到两次");
        }
        check_alive(&*p.client, &*p.server, "大消息以后");
    }
}

/// net-transport / 保护 / 握手超时
#[test]
fn handshake_timeout() {
    let mut c = server_config();
    c.handshake_timeout = Duration::from_millis(500);
    let l = listen(c);
    let port = ws_port(&l);

    let tcp_start = Instant::now();
    let mut silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let ws_start = Instant::now();
    let mut upgraded = Raw::upgrade(port);

    for kind in NETWORK {
        check_new_client(&l, kind, "有人卡在握手时");
    }

    let limit = Duration::from_secs(3);
    wait_tcp_closed(&mut silent, tcp_start + limit, "只连 TCP 的");
    let took = tcp_start.elapsed();
    assert!(took < limit, "只连 TCP 的过了 {took:?} 才断开");
    assert!(took >= Duration::from_millis(450), "没到握手时限就断开了：{took:?}");

    upgraded.wait_disconnected(ws_start + limit, "升级后不发握手");
    assert!(ws_start.elapsed() < limit, "升级后不发握手的过了 {:?} 才断开", ws_start.elapsed());
    assert!(l.try_accept().is_none(), "没握手的不该出现在 try_accept 里");
}

/// net-transport / 保护 / 正在握手的太多
#[test]
fn too_many_handshakes() {
    let mut c = server_config();
    c.max_handshakes = 2;
    // 比整个测试都长：第 3 个断开只能是因为上限，前 2 个也不会自己超时腾出位置。
    c.handshake_timeout = Duration::from_secs(120);
    let l = listen(c);
    let port = ws_port(&l);
    let open = || TcpStream::connect(("127.0.0.1", port)).unwrap();

    let mut first = [open(), open()];
    let mut third = open();
    wait_tcp_closed(&mut third, Instant::now() + Duration::from_secs(1), "第 3 个");
    for (i, s) in first.iter_mut().enumerate() {
        assert!(!tcp_closed(s), "第 {} 个没超过上限，不该断开", i + 1);
    }

    drop(first);
    // 服务端要过一会儿才知道前 2 个断开了，外面看不到，只能连到连上为止；这期间只会是连不上，不会是别的错误。
    wait_until("前 2 个断开后正常的客户端能连上", LONG, || match connect(&l, Kind::Ws, client_config()) {
        Ok(c) => {
            check_alive(&*c, &*accept(&l), "前 2 个断开后");
            true
        }
        Err(ConnectError::AllFailed(_)) => false,
        Err(e) => panic!("不该是这个错误：{e}"),
    });
    for kind in NETWORK {
        check_new_client(&l, kind, "位置空出来以后");
    }
}

/// net-transport / 保护 / 连接数上限
#[test]
fn connection_limit() {
    for kind in ALL {
        let mut c = server_config();
        c.max_connections = 2;
        let l = listen(c);
        let open = || {
            let c = connect(&l, kind, client_config()).unwrap_or_else(|e| panic!("{kind:?} 连不上：{e}"));
            (c, accept(&l))
        };
        let check_full = || match connect(&l, kind, client_config()) {
            Err(ConnectError::Rejected { code, .. }) => assert_eq!(code, RejectCode::Full, "{kind:?}"),
            Err(e) => panic!("{kind:?} 应该得到 Full 拒绝，得到的是：{e}"),
            Ok(_) => panic!("{kind:?} 超过上限还连上了"),
        };

        let (c1, s1) = open();
        let (c2, s2) = open();
        check_full();
        assert!(l.try_accept().is_none(), "{kind:?} 被拒绝的不该出现在 try_accept 里");
        check_alive(&*c2, &*s2, "拒绝第三个以后");

        c1.close("走了");
        assert_eq!(wait_closed(&*s1), CloseReason::Remote("走了".into()), "{kind:?}");
        drop((c1, s1));
        wait_until("连接数减到 1", LONG, || l.connection_count() == 1);

        let (c3, s3) = open();
        check_alive(&*c3, &*s3, "空出位置后新连的");
        check_full();
    }
}

/// server-limits / 每个地址的连接数 / 第三条连接
#[test]
fn connection_limit_per_address() {
    for kind in NETWORK {
        let mut c = server_config();
        c.max_connections_per_ip = Some(2);
        let l = listen(c);
        let open = || {
            let c = connect(&l, kind, client_config()).unwrap_or_else(|e| panic!("{kind:?} 连不上：{e}"));
            (c, accept(&l))
        };
        let check_full = || match connect(&l, kind, client_config()) {
            Err(ConnectError::Rejected { code, .. }) => assert_eq!(code, RejectCode::Full, "{kind:?}"),
            Err(e) => panic!("{kind:?} 应该得到 Full 拒绝，得到的是：{e}"),
            Ok(_) => panic!("{kind:?} 超过上限还连上了"),
        };

        let (c1, s1) = open();
        let (c2, s2) = open();
        check_full();
        assert_eq!(l.connection_count(), 2, "{kind:?} 被拒绝的不占总数");
        check_alive(&*c2, &*s2, "拒绝第三个以后");
        // 内存通道没有地址，不算在里面
        let local = connect(&l, Kind::Memory, client_config()).unwrap_or_else(|e| panic!("内存通道连不上：{e}"));
        let served = accept(&l);
        check_alive(&*local, &*served, "内存通道");
        drop((local, served));

        c1.close("走了");
        wait_closed(&*s1);
        drop((c1, s1));
        wait_until("第一条的名额还回来", LONG, || l.connection_count() == 1);
        let (c3, s3) = open();
        check_alive(&*c3, &*s3, "空出位置后新连的");
        check_full();
    }
}

const SMALL_LIMIT: usize = 64 * 1024;

fn small_message_server() -> net::ServerConfig {
    let mut c = server_config();
    c.limits.max_message = SMALL_LIMIT;
    c
}

/// net-transport / 保护 / 消息太大（正常接口）
#[test]
fn too_large_by_api() {
    for kind in ALL {
        let p = pair_with(kind, small_message_server(), client_config());
        let ch = Channel::Reliable(0);
        match p.client.try_send(ch, random_bytes(1, SMALL_LIMIT + 1).into()) {
            Err(SendError::TooLarge { max }) => assert_eq!(max, SMALL_LIMIT, "{kind:?}"),
            other => panic!("{kind:?} 应该返回 TooLarge，得到的是 {other:?}"),
        }
        // 刚好到上限的发得出去，说明连接还在，被拒的那条也没有发出去。
        let max = random_bytes(2, SMALL_LIMIT);
        send(&*p.client, ch, max.clone());
        let (got_ch, got) = recv(&*p.server);
        assert_eq!(got_ch, ch, "{kind:?}");
        assert!(got == max, "{kind:?} 刚好 64 KiB 的消息内容变了");
        check_alive(&*p.client, &*p.server, "TooLarge 以后");
    }
}

/// net-transport / 保护 / 消息太大（改过的客户端）
#[test]
fn too_large_by_modified_client() {
    let other = pair_with(Kind::Ws, small_message_server(), client_config());
    let l = &other.listener;
    let over = SMALL_LIMIT as u32 + 1;
    let chunk = vec![7; CHUNK];
    // 块加起来的那种不发「最后一块」：服务端要边收边查，不能等收完。
    let mut chunks = vec![reliable_frame(0, 0, &chunk); SMALL_LIMIT / CHUNK];
    chunks.push(reliable_frame(0, 0, &[7]));
    let cases = [
        ("压缩消息声明的长度超限", vec![compressed_frame(over, &lz4_repeat(7, over))]),
        ("各块加起来超限", chunks),
    ];
    for (what, frames) in cases {
        let mut raw = Raw::connect(ws_port(l));
        let server = accept(l);
        // 先发刚好到上限的，确认拼的帧是对的，断开只因为超限。
        raw.send(compressed_frame(SMALL_LIMIT as u32, &lz4_repeat(7, SMALL_LIMIT as u32)));
        let (_, m) = recv(&*server);
        assert!(m == vec![7; SMALL_LIMIT], "{what}：刚好到上限的压缩消息内容不对");

        for f in frames {
            raw.send(f);
        }
        let reason = wait_closed(&*server);
        assert!(matches!(reason, CloseReason::Protocol(_)), "{what}：原因应该是 Protocol，得到 {reason:?}");
        raw.wait_disconnected(Instant::now() + LONG, what);
        check_alive(&*other.client, &*other.server, what);
    }
}

/// net-id-tables / 装着的东西的上限照原版 / 消息太大：默认的上限就是 8 MiB，多一个字节断开，那条消息不交给上面
#[test]
fn over_8_mib_by_modified_client() {
    const MAX: u32 = 8 << 20;
    let l = listen(server_config());
    let mut raw = Raw::connect(ws_port(&l));
    let server = accept(&l);
    raw.send(compressed_frame(MAX, &lz4_repeat(7, MAX)));
    let (_, m) = recv(&*server);
    assert!(m.len() == MAX as usize && m.iter().all(|b| *b == 7), "刚好 8 MiB 的收得到");
    raw.send(compressed_frame(MAX + 1, &lz4_repeat(7, MAX + 1)));
    let end = Instant::now() + LONG;
    let reason = loop {
        match server.recv_timeout(Duration::from_millis(200)) {
            Err(e) => break e,
            Ok(got) => assert!(got.is_none(), "超过 8 MiB 的不该交出来"),
        }
        assert!(Instant::now() < end, "一直没有断开");
    };
    assert!(matches!(reason, CloseReason::Protocol(_)), "原因应该是 Protocol，得到 {reason:?}");
    raw.wait_disconnected(Instant::now() + LONG, "超过 8 MiB");
}

/// 发 600 KB 不可压缩数据，返回从开始发到收齐用的时间。
fn time_600_kb(kind: Kind, server: Limits, client: Limits) -> Duration {
    const PART: usize = 10_000;
    let mut s = server_config();
    s.limits = server;
    let mut c = client_config();
    c.limits = client;
    let p = pair_with(kind, s, c);
    let data = random_bytes(3, 600_000);
    let start = Instant::now();
    for part in data.chunks(PART) {
        send(&*p.client, Channel::Reliable(0), part.to_vec());
    }
    let mut got = Vec::with_capacity(data.len());
    while got.len() < data.len() {
        got.extend_from_slice(&recv(&*p.server).1);
    }
    let took = start.elapsed();
    assert!(got == data, "{kind:?} 限速时内容变了");
    took
}

fn check_rate(kind: Kind, server: Limits, client: Limits) {
    let took = time_600_kb(kind, server, client);
    assert!(
        took >= Duration::from_millis(1500) && took <= Duration::from_secs(10),
        "{kind:?} 限 200 KB/s 发 600 KB 用了 {took:?}，应该在 1.5 到 10 秒之间"
    );
}

fn send_limited() -> Limits {
    Limits { send_rate: Some(200_000), ..Limits::default() }
}

fn recv_limited() -> Limits {
    Limits { recv_rate: Some(200_000), ..Limits::default() }
}

/// net-transport / 保护 / 限速（发送方限，QUIC）。600 KB 按 200 KB/s 本来就要 3 秒左右，下面三个也是。
#[test]
fn send_rate_quic() {
    check_rate(Kind::Quic, Limits::default(), send_limited());
}

/// net-transport / 保护 / 限速（发送方限，WebSocket）
#[test]
fn send_rate_ws() {
    check_rate(Kind::Ws, Limits::default(), send_limited());
}

/// net-transport / 保护 / 限速（只在接收方限，QUIC）
#[test]
fn recv_rate_quic() {
    check_rate(Kind::Quic, recv_limited(), Limits::default());
}

/// net-transport / 保护 / 限速（只在接收方限，WebSocket）
#[test]
fn recv_rate_ws() {
    check_rate(Kind::Ws, recv_limited(), Limits::default());
}

/// net-transport / 小消息的帧头有上限 / 小消息多花的字节
#[test]
fn small_messages_have_small_heads() {
    const BIG: usize = 1 << 20;
    const COUNT: usize = 20_000;
    const SIZE: usize = 20;
    for kind in NETWORK {
        let p = pair_limits(kind, Limits { send_rate: Some(1_000_000), ..Limits::default() });
        let sent = || p.client.stats().bytes_sent;
        let start = sent();
        // 大的让限速欠下约 1 秒，这期间小的全都排好了，才一起发
        send(&*p.client, Channel::Reliable(1), random_bytes(1, BIG));
        for i in 0..COUNT {
            let mut m = [0; SIZE];
            m[..4].copy_from_slice(&(i as u32).to_le_bytes());
            send(&*p.client, Channel::Reliable(2), m.to_vec());
        }
        let (mut next, mut big) = (0u32, false);
        while !big || next < COUNT as u32 {
            match recv(&*p.server) {
                (Channel::Reliable(1), m) => {
                    assert!(!big && m == random_bytes(1, BIG), "{kind:?} 大的不对");
                    big = true;
                }
                (Channel::Reliable(2), m) => {
                    assert_eq!((m.len(), &m[..4]), (SIZE, &next.to_le_bytes()[..]), "{kind:?}");
                    next += 1;
                }
                (ch, _) => panic!("{kind:?} 没在 {ch:?} 上发过"),
            }
        }
        let extra = (sent() - start) as f64 - (BIG + COUNT * SIZE) as f64;
        // 大的那条自己的包头也算进来了：QUIC 约 900 个包，每包约 30 字节；从里面扣掉，免得盖住小消息的
        let big = if kind == Kind::Quic { (BIG / 1150 * 40) as f64 } else { (BIG / (16 * 1024) * 40) as f64 };
        let each = (extra - big) / COUNT as f64;
        println!("{kind:?}：平均每条小消息多花 {each:.2} 字节");
        assert!(extra > 0.0 && each < 3.0, "{kind:?}：平均每条小消息多花 {each:.2} 字节");
    }
}

/// net-transport / 小消息的帧头有上限 / 各种长度都对
#[test]
fn every_length_arrives() {
    let max = 1 << 20;
    let sizes = [0, 1, 63, 64, 127, 128, 8191, 8192, 16384, 65536, max];
    for kind in NETWORK {
        let p = pair_limits(kind, Limits { max_message: max, compress_over: None, ..Limits::default() });
        for (i, n) in sizes.into_iter().enumerate() {
            send(&*p.client, Channel::Reliable(5), random_bytes(i as u64 + 1, n));
        }
        for (i, n) in sizes.into_iter().enumerate() {
            let (ch, m) = recv(&*p.server);
            assert_eq!((ch, m.len()), (Channel::Reliable(5), n), "{kind:?}");
            assert!(m == random_bytes(i as u64 + 1, n), "{kind:?} 长度 {n} 的内容变了");
        }
        for n in [0, 1, 127, 128, net::MAX_UNRELIABLE] {
            send(&*p.client, Channel::Unreliable, random_bytes(9, n));
            let (ch, m) = recv(&*p.server);
            assert!(ch == Channel::Unreliable && m == random_bytes(9, n), "{kind:?} 不可靠的 {n} 字节不对");
        }
    }
}

/// net-transport / 小消息的帧头有上限 / WebSocket 上的坏帧头
#[test]
fn bad_heads_ws() {
    let other = pair(Kind::Ws);
    let l = &other.listener;
    let head = LAST; // 通道 0
    let good = || reliable_frame(0, LAST, b"ok");
    let cases = [
        ("只有头没有长度", vec![head]),
        ("长度没有写完", vec![head, 0x80]),
        ("长度写了 6 个字节", vec![head, 0x80, 0x80, 0x80, 0x80, 0x80, 1, 0]),
        ("长度不是最短的写法", vec![head, 0x81, 0, 7]),
        ("长度比剩下的多", vec![head, 3, 1, 2]),
        ("长度大得离谱", vec![head, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F, 1]),
        ("第二条的头不对", [good(), vec![0x80 | head, 0]].concat()),
        ("第二条没有长度", [good(), vec![head]].concat()),
        ("不可靠消息带着标志", vec![UNRELIABLE | LAST, 1, 7]),
        ("没有这个种类", vec![27, 1, 7]),
    ];
    for (what, frame) in cases {
        let mut raw = Raw::connect(ws_port(l));
        let server = accept(l);
        // 一帧两条好的，确认断开只因为后面那一帧
        raw.send([good(), vec![UNRELIABLE, 1, 7], reliable_frame(1, LAST, b"two")].concat());
        let mut got: Vec<_> = (0..3).map(|_| recv(&*server).1.to_vec()).collect();
        got.sort();
        assert_eq!(got, [&[7][..], b"ok", b"two"], "{what}");
        raw.send(frame);
        let reason = wait_closed(&*server);
        assert!(matches!(reason, CloseReason::Protocol(_)), "{what}：原因应该是 Protocol，得到 {reason:?}");
        raw.wait_disconnected(Instant::now() + LONG, what);
        check_alive(&*other.client, &*other.server, what);
        check_new_client(l, Kind::Ws, what);
    }
}

/// net-transport / 保护 / 坏帧
#[test]
fn bad_frames() {
    let other = pair(Kind::Ws);
    let l = &other.listener;
    let good = lz4_repeat(9, 2000);
    let mut broken = good.clone();
    broken[0] ^= 0xFF;
    let max = Limits::default().max_message as u32;
    let cases = [
        ("空帧", vec![]),
        ("不认识的帧类型", vec![200, 1, 2, 3]),
        ("通道号刚好超出范围", reliable_frame(net::RELIABLE_CHANNELS, LAST, b"x")),
        ("通道号 255", reliable_frame(255, LAST, b"x")),
        ("压缩数据的开头不对", compressed_frame(2000, &broken)),
        ("压缩数据缺了结尾", compressed_frame(2000, &good[..good.len() - 1])),
        ("压缩消息连长度都不全", reliable_frame(0, LAST | COMPRESSED, &[1, 2])),
        ("声明的长度到上限，实际只有 2000", compressed_frame(max, &good)),
        ("声明的长度是 u32 最大值，实际只有 2000", compressed_frame(u32::MAX, &good)),
        ("声明 2000，实际解出 100000", compressed_frame(2000, &lz4_repeat(9, 100_000))),
    ];
    for (what, frame) in cases {
        let mut raw = Raw::connect(ws_port(l));
        let server = accept(l);
        // 先发好的，确认握手和帧格式没拼错，断开只因为后面那一帧。
        raw.send(reliable_frame(0, LAST, b"ok"));
        assert_eq!(&recv(&*server).1[..], b"ok", "{what}");
        raw.send(compressed_frame(2000, &good));
        assert!(recv(&*server).1 == vec![9; 2000], "{what}：好的压缩消息内容不对");

        raw.send(frame);
        let reason = wait_closed(&*server);
        assert!(matches!(reason, CloseReason::Protocol(_)), "{what}：原因应该是 Protocol，得到 {reason:?}");
        raw.wait_disconnected(Instant::now() + LONG, what);
        check_alive(&*other.client, &*other.server, what);
        check_new_client(l, Kind::Ws, what);
    }
}

// ---- 拥塞控制 ----

/// net-transport / 拥塞控制 / 默认值
#[test]
fn default_congestion() {
    assert_eq!(Limits::default().congestion, Congestion::Bbr);
    assert_eq!(client_config().limits.congestion, Congestion::Bbr, "客户端配置");
    assert_eq!(server_config().limits.congestion, Congestion::Bbr, "服务端配置");
}

/// net-transport / 拥塞控制 / 丢包时不掉速。规格给 10 秒，可能超过 2 秒。
#[test]
fn fast_despite_loss() {
    const PART: usize = 64_000;
    let l = listen(server_config());
    let relay = UdpRelay::start(
        l.quic_addr().unwrap(),
        Conditions { delay: Duration::from_millis(25), loss: 0.05, seed: 11, ..Conditions::default() },
    )
    .unwrap();
    let mut c = client_config();
    c.quic_timeout = LONG; // 握手的包也会丢
    let client = connect_to(vec![target(Scheme::Quic, relay.addr().port())], c).unwrap();
    let server = accept(&l);

    let data = random_bytes(4, 10_000_000);
    let mut got = Vec::with_capacity(data.len());
    let start = Instant::now();
    // 比收发队列加起来还多，要一边发一边收。
    std::thread::scope(|s| {
        s.spawn(|| {
            for part in data.chunks(PART) {
                send(&*client, Channel::Reliable(0), part.to_vec());
            }
        });
        while got.len() < data.len() {
            got.extend_from_slice(&recv(&*server).1);
        }
    });
    let took = start.elapsed();
    assert!(got == data, "内容变了");

    // 确认真的走了坏网络。
    let stats = client.stats();
    assert!(stats.rtt.is_some_and(|t| t >= Duration::from_millis(45)), "往返时间不对：{:?}", stats.rtt);
    assert!(stats.loss.is_some_and(|x| x > 0.03), "丢包太少：{:?}", stats.loss);
    assert!(took <= Duration::from_secs(10), "丢包 5% 时发 10 MB 用了 {took:?}");
}

// ---- 压缩 ----

/// 声明自己已经压过的消息。
struct Precompressed(Vec<u8>);

impl Packet for Precompressed {
    fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.0);
    }

    fn size_hint(&self) -> usize {
        self.0.len()
    }

    fn precompressed(&self) -> bool {
        true
    }
}

/// net-transport / 压缩 / 已经压过的不再压
#[test]
fn precompressed_is_sent_as_is() {
    const MIB: usize = 1 << 20;
    for kind in NETWORK {
        let p = pair_limits(kind, Limits { compress_over: Some(1024), ..Limits::default() });
        let sent = || p.client.stats().bytes_sent;
        let data = b"minecraft:stone;".repeat(MIB / 16);
        let start = sent();
        send(&*p.client, Channel::Reliable(0), Message::packet(Precompressed(data.clone())));
        assert!(recv(&*p.server).1 == data, "{kind:?} 内容变了");
        // 计数可能比消息到对端晚一点点
        wait_until(&format!("{kind:?} 的发送字节数到 1 MiB"), LONG, || sent() - start >= MIB as u64);
    }
}

// ---- 压测 ----

/// 一个线程轮询全部连接，收到什么就在同一条通道上发回去。丢掉时线程收掉。
struct EchoServer {
    stop: Arc<AtomicBool>,
    /// 服务端现在的连接数，线程每轮更新。
    count: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

impl EchoServer {
    fn start(listener: Listener) -> EchoServer {
        let stop = Arc::new(AtomicBool::new(false));
        let count = Arc::new(AtomicUsize::new(0));
        let (stop2, count2) = (stop.clone(), count.clone());
        let thread = std::thread::spawn(move || {
            // 每条连接带着一条还没发回去的消息（发送队列满的时候）。
            let mut conns: Vec<(Box<dyn Connection>, Option<(Channel, Message)>)> = Vec::new();
            while !stop2.load(Ordering::Relaxed) {
                while let Some(c) = listener.try_accept() {
                    conns.push((c, None));
                }
                conns.retain_mut(|(c, pending)| echo(&**c, pending));
                count2.store(listener.connection_count(), Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        EchoServer { stop, count, thread: Some(thread) }
    }

    fn count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }
}

impl Drop for EchoServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let result = self.thread.take().unwrap().join();
        if !std::thread::panicking() {
            result.expect("回显线程崩了");
        }
    }
}

/// 把现在能收到的都发回去；连接关了返回 `false`。
fn echo(c: &dyn Connection, pending: &mut Option<(Channel, Message)>) -> bool {
    loop {
        let (ch, m) = match pending.take() {
            Some(p) => p,
            None => match c.try_recv() {
                Ok(Some(p)) => p,
                Ok(None) => return true,
                Err(_) => return false,
            },
        };
        match c.try_send(ch, m) {
            Ok(()) => {}
            Err(SendError::Full(m)) => {
                *pending = Some((ch, m));
                return true;
            }
            Err(SendError::Closed) => return false,
            Err(e) => panic!("回显发不出去：{e}"),
        }
    }
}

const ROUNDS: usize = 50;

/// 第 `client` 个客户端的第 `i` 条消息，各条都不一样。
fn load_message(client: usize, i: usize, reliable: bool) -> Vec<u8> {
    let len = if reliable { i * 60 } else { i * 10 };
    let mut v = vec![client as u8, i as u8, reliable as u8];
    v.extend(random_bytes((client * ROUNDS + i) as u64, len));
    v
}

struct Bot {
    conn: Box<dyn Connection>,
    sent: usize,
    reliable: usize,
    unreliable: usize,
}

/// net-transport / 压测 / 一百个连接。规格给 30 秒；100 次握手加 10000 条消息，可能超过 2 秒。
#[test]
fn hundred_connections() {
    // 用自己的 `Net`：100 个握手会占满网络线程，共用 `NET` 会把 `handshake_timeout` 里限时 500 毫秒的握手挤超时。最先声明，最后丢掉。
    let net = Net::new(NetConfig::default()).unwrap();
    let mut c = server_config();
    // 100 个同时握手，默认上限 64 会把多出来的直接断开。
    c.max_handshakes = 128;
    let l = net.listen(with_binds(c)).unwrap();
    let quic = target(Scheme::Quic, l.quic_addr().unwrap().port());
    let ws = target(Scheme::Ws, ws_port(&l));
    let server = EchoServer::start(l);

    let start = Instant::now();
    let limit = Duration::from_secs(30);
    let mut pending: Vec<_> = (0..100)
        .map(|i| {
            let t = if i % 2 == 0 { &quic } else { &ws };
            let mut c = client_config();
            c.quic_timeout = limit;
            c.ws_timeout = limit;
            (i, net.connect(vec![t.clone()], c))
        })
        .collect();
    let mut bots: Vec<Option<Bot>> = (0..100).map(|_| None).collect();
    loop {
        pending.retain_mut(|(i, p)| match p.try_take() {
            None => true,
            Some(Ok(conn)) => {
                bots[*i] = Some(Bot { conn, sent: 0, reliable: 0, unreliable: 0 });
                false
            }
            Some(Err(e)) => panic!("第 {i} 个连不上：{e}"),
        });
        for (i, b) in bots.iter_mut().enumerate() {
            let Some(b) = b else { continue };
            if b.sent < ROUNDS {
                // 总共不到 80 KB，远小于队列上限，不会满。
                for (ch, reliable) in [(Channel::Reliable(1), true), (Channel::Unreliable, false)] {
                    b.conn
                        .try_send(ch, load_message(i, b.sent, reliable).into())
                        .unwrap_or_else(|e| panic!("第 {i} 个发不出去：{e}"));
                }
                b.sent += 1;
            }
            while let Some((ch, m)) = b.conn.try_recv().unwrap_or_else(|e| panic!("第 {i} 个断了：{e}")) {
                let m = m.into_bytes();
                if ch == Channel::Unreliable {
                    assert!(m[..] == load_message(i, m[1] as usize, false), "第 {i} 个的不可靠消息内容变了");
                    b.unreliable += 1;
                } else {
                    assert_eq!(ch, Channel::Reliable(1));
                    assert!(m[..] == load_message(i, b.reliable, true), "第 {i} 个的第 {} 条可靠消息不对", b.reliable);
                    b.reliable += 1;
                }
            }
        }
        let done =
            bots.iter().flatten().filter(|b| b.sent == ROUNDS && b.reliable == ROUNDS && b.unreliable > 0).count();
        if done == bots.len() {
            break;
        }
        assert!(start.elapsed() < limit, "30 秒内只有 {done} 个连接收齐，还有 {} 个没连上", pending.len());
        std::thread::sleep(Duration::from_millis(1));
    }

    wait_until("服务端数到 100 条连接", LONG, || server.count() == 100);
    for b in bots.iter().flatten() {
        b.conn.close("");
    }
    drop(bots);
    wait_until("服务端连接数回到 0", LONG, || server.count() == 0);
}

/// net-transport / 压测 / 坏网络上可靠通道照样对。丢包后要等重传、拥塞窗口变小，可能超过 2 秒。
#[test]
fn reliable_over_bad_network() {
    let l = listen(server_config());
    let relay = UdpRelay::start(
        l.quic_addr().unwrap(),
        Conditions {
            delay: Duration::from_millis(20),
            jitter: Duration::from_millis(10),
            loss: 0.05,
            reorder: 0.05,
            seed: 7,
            ..Conditions::default()
        },
    )
    .unwrap();
    let mut c = client_config();
    c.quic_timeout = LONG; // 握手的包也会丢
    let client = connect_to(vec![target(Scheme::Quic, relay.addr().port())], c).unwrap();
    let server = accept(&l);

    let message = |i: usize| {
        let mut v = (i as u32).to_le_bytes().to_vec();
        v.extend(random_bytes(i as u64, i * 37 % 2000));
        v
    };
    let ch = Channel::Reliable(5);
    for i in 0..500 {
        send(&*client, ch, message(i));
    }
    for i in 0..500 {
        let (got_ch, m) = recv(&*server);
        assert_eq!(got_ch, ch);
        assert!(m[..] == message(i), "第 {i} 条的次序或内容不对");
    }

    // 确认真的走了坏网络。
    let stats = client.stats();
    assert!(stats.rtt.is_some_and(|t| t >= Duration::from_millis(40)), "往返时间不对：{:?}", stats.rtt);
    assert!(stats.loss.is_some_and(|x| x > 0.0), "一个包也没有丢：{:?}", stats.loss);
}
