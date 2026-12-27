//! net-transport 的场景测试：会话密钥、WebSocket 的端到端加密。

use crate::common;

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use common::*;
use net::{Bytes, Channel, CloseReason, Connection, Listener, Scheme, WsBind};

// ---------- 能记录、能改一帧的 TCP 中继 ----------

/// 方向，也是下标。
const TO_SERVER: usize = 0;
const TO_CLIENT: usize = 1;

#[derive(Clone, Copy, Debug)]
enum Place {
    First,
    Middle,
    Last,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    /// 改掉帧内容的一个字节。
    Flip(Place),
    /// 原样发两遍。
    Twice,
}

/// 对 `way` 方向上握手之后、内容比 `longer_than` 长的第一个二进制帧动手，只动一次。
/// 帧是加密的，认不出里面是什么；测试里只有要动的那条消息这么长，ping 之类都很短，所以按长度认。
#[derive(Clone, Copy)]
struct Rule {
    way: usize,
    longer_than: usize,
    action: Action,
}

#[derive(Default)]
struct Log {
    /// 两个方向线上的原样字节，含 HTTP 升级。
    raw: [Vec<u8>; 2],
    /// 两个方向每一帧的内容，去掉了掩码。
    payloads: [Vec<Vec<u8>>; 2],
    /// 动过几帧。
    tampered: usize,
}

/// 只接一条连接。一个线程管两个方向，丢掉时线程收掉。
struct Relay {
    port: u16,
    log: Arc<Mutex<Log>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Relay {
    fn start(server_port: u16, rule: Option<Rule>) -> Relay {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Log::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log2, stop2) = (log.clone(), stop.clone());
        let thread = std::thread::spawn(move || relay(&listener, server_port, rule, &log2, &stop2));
        Relay { port, log, stop, thread: Some(thread) }
    }

    fn tampered(&self) -> usize {
        self.log.lock().unwrap().tampered
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let result = self.thread.take().unwrap().join();
        if !std::thread::panicking() {
            result.expect("中继线程崩了");
        }
    }
}

fn nap() {
    std::thread::sleep(Duration::from_millis(1));
}

fn relay(listener: &TcpListener, server_port: u16, rule: Option<Rule>, log: &Mutex<Log>, stop: &AtomicBool) {
    let client = loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == ErrorKind::WouldBlock => nap(),
            Err(e) => panic!("中继接不了连接：{e}"),
        }
    };
    let server = TcpStream::connect(("127.0.0.1", server_port)).unwrap();
    for s in [&client, &server] {
        s.set_nonblocking(true).unwrap();
        s.set_nodelay(true).unwrap();
    }
    let mut halves = [
        Half::new(TO_SERVER, client.try_clone().unwrap(), server.try_clone().unwrap()),
        Half::new(TO_CLIENT, server, client),
    ];
    while !stop.load(Ordering::Relaxed) && halves.iter().any(|h| !h.done) {
        let mut busy = false;
        for h in halves.iter_mut().filter(|h| !h.done) {
            busy |= h.step(rule, log, stop);
        }
        if !busy {
            nap();
        }
    }
}

/// 一个方向。
struct Half {
    way: usize,
    from: TcpStream,
    to: TcpStream,
    /// 读到了、还不够一帧的。
    buf: Vec<u8>,
    /// HTTP 升级的头已经过去了，后面都是帧。
    upgraded: bool,
    /// 握手那一帧（这个方向的第一个二进制帧）已经过去了。
    handshaken: bool,
    done: bool,
}

impl Half {
    fn new(way: usize, from: TcpStream, to: TcpStream) -> Half {
        Half { way, from, to, buf: Vec::new(), upgraded: false, handshaken: false, done: false }
    }

    /// 读一次、转发凑齐的，返回有没有读到东西。
    fn step(&mut self, rule: Option<Rule>, log: &Mutex<Log>, stop: &AtomicBool) -> bool {
        let mut chunk = [0; 16 * 1024];
        match self.from.read(&mut chunk) {
            Ok(n) if n > 0 => {
                self.buf.extend_from_slice(&chunk[..n]);
                let out = {
                    let mut log = log.lock().unwrap();
                    log.raw[self.way].extend_from_slice(&chunk[..n]);
                    self.take_ready(rule, &mut log)
                };
                if !write_all(&mut self.to, &out, stop) {
                    self.done = true;
                }
                true
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => false,
            // 这一头断了，告诉另一头。
            _ => {
                let _ = self.to.shutdown(Shutdown::Write);
                self.done = true;
                true
            }
        }
    }

    /// 从 `buf` 里取出凑齐的部分，该动手的动手，返回要发给另一头的字节。
    fn take_ready(&mut self, rule: Option<Rule>, log: &mut Log) -> Vec<u8> {
        let mut out = Vec::new();
        if !self.upgraded {
            let Some(end) = self.buf.windows(4).position(|w| w == b"\r\n\r\n") else { return out };
            out.extend(self.buf.drain(..end + 4));
            self.upgraded = true;
        }
        while let Some(head) = FrameHead::parse(&self.buf) {
            let total = head.start + head.len;
            if self.buf.len() < total {
                break;
            }
            let mut frame: Vec<u8> = self.buf.drain(..total).collect();
            let payload = frame[head.start..].iter().enumerate().map(|(i, b)| b ^ head.mask[i % 4]).collect();
            log.payloads[self.way].push(payload);

            let mut times = 1;
            // 第一字节：最后一片（0x80）加二进制（2）。
            if frame[0] == 0x82 {
                let after_handshake = std::mem::replace(&mut self.handshaken, true);
                if let Some(r) = rule
                    && after_handshake
                    && r.way == self.way
                    && head.len > r.longer_than
                    && log.tampered == 0
                {
                    log.tampered += 1;
                    match r.action {
                        // 掩码是异或，改线上的一位就是改内容的一位。
                        Action::Flip(Place::First) => frame[head.start] ^= 1,
                        Action::Flip(Place::Middle) => frame[head.start + head.len / 2] ^= 1,
                        Action::Flip(Place::Last) => frame[total - 1] ^= 1,
                        Action::Twice => times = 2,
                    }
                }
            }
            for _ in 0..times {
                out.extend_from_slice(&frame);
            }
        }
        out
    }
}

/// RFC 6455 5.2 的帧头。
struct FrameHead {
    /// 内容从第几个字节开始。
    start: usize,
    len: usize,
    /// 没有掩码时全 0。
    mask: [u8; 4],
}

impl FrameHead {
    /// 头还没到齐时返回 `None`。
    fn parse(b: &[u8]) -> Option<FrameHead> {
        let second = *b.get(1)?;
        let (len, mut start) = match second & 0x7F {
            126 => (u16::from_be_bytes(b.get(2..4)?.try_into().unwrap()) as usize, 4),
            127 => (u64::from_be_bytes(b.get(2..10)?.try_into().unwrap()) as usize, 10),
            n => (n as usize, 2),
        };
        let mut mask = [0; 4];
        if second & 0x80 != 0 {
            mask.copy_from_slice(b.get(start..start + 4)?);
            start += 4;
        }
        Some(FrameHead { start, len, mask })
    }
}

/// 套接字不阻塞，写不进去就等一下。写不动了返回 `false`。
fn write_all(s: &mut TcpStream, mut data: &[u8], stop: &AtomicBool) -> bool {
    while !data.is_empty() {
        match s.write(data) {
            Ok(n) if n > 0 => data = &data[n..],
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                if stop.load(Ordering::Relaxed) {
                    return false;
                }
                nap();
            }
            _ => return false,
        }
    }
    true
}

// ---------- 别的辅助 ----------

type Conn = Box<dyn Connection>;

fn port(l: &Listener, scheme: Scheme) -> u16 {
    let addr = if scheme == Scheme::Quic { l.quic_addr() } else { l.ws_addr() };
    addr.unwrap().port()
}

/// 连到 `port`，返回（客户端，`l` 接到的那一头）。
fn connect_pair(l: &Listener, scheme: Scheme, port: u16) -> (Conn, Conn) {
    let client = connect_to(vec![target(scheme, port)], client_config())
        .unwrap_or_else(|e| panic!("{scheme:?} 连不上：{e}"));
    let server = l.accept_timeout(LONG).expect("服务端没有接到连接");
    (client, server)
}

fn session(c: &dyn Connection, what: &str) -> [u8; 32] {
    c.info().session.unwrap_or_else(|| panic!("{what} 没有会话密钥"))
}

fn contains(all: &[u8], part: &[u8]) -> bool {
    all.windows(part.len()).any(|w| w == part)
}

/// 经中继连上，在 `way` 方向上发一条消息，中继对带它的那一帧做 `action`。
/// 返回发的消息、收的那一端在断开前交给上层的全部消息、断开的原因。
fn tamper(way: usize, ch: Channel, action: Action) -> (Vec<u8>, Vec<(Channel, Bytes)>, CloseReason) {
    let what = format!("方向 {way}，{ch:?}，{action:?}");
    // 压不动、不到压缩和不可靠消息的上限，一帧装得下。
    let message = random_bytes(1, 600);
    let l = listen(server_config());
    let relay = Relay::start(port(&l, Scheme::Ws), Some(Rule { way, longer_than: message.len(), action }));
    let (client, server) = connect_pair(&l, Scheme::Ws, relay.port);
    let (from, to) = if way == TO_SERVER { (&*client, &*server) } else { (&*server, &*client) };

    // 先发一条短的，确认经过中继是通的，断开只因为后面动的那一帧。
    send(from, ch, b"before".to_vec());
    let (got_ch, got) = recv(to);
    assert_eq!((got_ch, &got[..]), (ch, &b"before"[..]), "{what}");
    assert_eq!(relay.tampered(), 0, "{what}：还没发那条消息就动了别的帧");

    send(from, ch, message.clone());
    let mut delivered = Vec::new();
    let end = Instant::now() + LONG;
    let reason = loop {
        match to.recv_timeout(Duration::from_millis(200)) {
            Ok(Some((ch, m))) => delivered.push((ch, m.into_bytes())),
            Ok(None) => assert!(Instant::now() < end, "{what}：连接一直没有断"),
            Err(why) => break why,
        }
    };
    assert_eq!(relay.tampered(), 1, "{what}：中继没有动到那一帧，断开是因为别的：{reason:?}");
    (message, delivered, reason)
}

// ---------- 会话密钥 ----------

/// net-transport / 会话密钥 / 两端相同
#[test]
fn both_ends_have_the_same_session() {
    let plain = listen(server_config());
    let mut c = server_config();
    let mut ws = WsBind::new("127.0.0.1:0".parse().unwrap());
    ws.identity = Some(IDENTITY.clone());
    c.ws = Some(ws);
    let tls = listen(c);

    let mut seen: Vec<(String, [u8; 32])> = Vec::new();
    for (l, scheme) in [(&plain, Scheme::Quic), (&plain, Scheme::Ws), (&tls, Scheme::Wss)] {
        for round in 1..=2 {
            let what = format!("{scheme:?} 第 {round} 条");
            let (client, server) = connect_pair(l, scheme, port(l, scheme));
            let key = session(&*client, &what);
            assert_eq!(key, session(&*server, &what), "{what}：两端的会话密钥不同");
            for (other, k) in &seen {
                assert_ne!(*k, key, "{what} 和 {other} 的会话密钥相同");
            }
            seen.push((what, key));
        }
    }
    assert_eq!(seen.len(), 6);

    let p = pair(Kind::Memory);
    assert_eq!(p.client.info().session, None, "内存通道的客户端");
    assert_eq!(p.server.info().session, None, "内存通道的服务端");
}

/// net-transport / 会话密钥 / 中间人两边不同
#[test]
fn man_in_the_middle_changes_the_session() {
    let real = listen(server_config());
    let middle = listen(server_config());
    for scheme in [Scheme::Quic, Scheme::Ws] {
        let what = format!("{scheme:?}");
        let (client, near) = connect_pair(&middle, scheme, port(&middle, scheme));
        let (far, server) = connect_pair(&real, scheme, port(&real, scheme));

        // 中间人确实把两边接通了，两端看消息看不出区别。
        let paths: [([&dyn Connection; 4], &[u8]); 2] =
            [([&*client, &*near, &*far, &*server], b"up"), ([&*server, &*far, &*near, &*client], b"down")];
        for ([from, middle_in, middle_out, to], text) in paths {
            send(from, Channel::Reliable(0), text.to_vec());
            let (ch, m) = recv(middle_in);
            send(middle_out, ch, m.to_vec());
            let (ch, m) = recv(to);
            assert_eq!((ch, &m[..]), (Channel::Reliable(0), text), "{what}：转发的消息不对");
        }

        assert_ne!(session(&*client, &what), session(&*server, &what), "{what}：有中间人，两端的会话密钥却相同");
    }
}

// ---------- WebSocket 的端到端加密 ----------

/// net-transport / WebSocket 的端到端加密 / 线上看不到内容
#[test]
fn content_is_not_visible_on_the_wire() {
    const TEXT: &[u8] = b"rmc-test: this text must not be visible";
    let l = listen(server_config());
    let relay = Relay::start(port(&l, Scheme::Ws), None);
    let (client, server) = connect_pair(&l, Scheme::Ws, relay.port);

    // 都很短，不会压缩：看不到不能是因为压缩过。
    let reliable = [&b"reliable "[..], TEXT].concat();
    let unreliable = [&b"unreliable "[..], TEXT].concat();
    for (from, to) in [(&*client, &*server), (&*server, &*client)] {
        // 收到一条再发下一条：一起排着的会装进同一帧，下面要每条各有一帧。
        for (ch, want) in [(Channel::Reliable(0), &reliable), (Channel::Unreliable, &unreliable)] {
            send(from, ch, want.clone());
            let got = recv(to);
            assert!(got.0 == ch && got.1[..] == want[..], "{ch:?} 的消息没有原样收到：{got:?}");
        }
    }

    let log = relay.log.lock().unwrap();
    for way in [TO_SERVER, TO_CLIENT] {
        let (raw, payloads) = (&log.raw[way], &log.payloads[way]);
        // 先确认记录是全的、掩码去对了：升级的头和明文的握手都看得到，后面还有带那两条消息的帧。
        assert!(contains(raw, b"HTTP/1.1"), "方向 {way}：没有记下升级的头");
        assert!(payloads.first().is_some_and(|p| contains(p, b"RMCN")), "方向 {way}：第一帧不是握手，切帧或去掩码不对");
        let long = payloads.iter().skip(1).filter(|p| p.len() >= reliable.len()).count();
        assert!(long >= 2, "方向 {way}：没有记下带消息的帧");

        assert!(!contains(raw, TEXT), "方向 {way}：线上的字节里有原文");
        // 客户端发的帧有掩码，但掩码就写在帧头里，不算加密，要去掉再找。
        assert!(!payloads.iter().any(|p| contains(p, TEXT)), "方向 {way}：去掉掩码就看到了原文");
    }
}

/// net-transport / 小消息的帧头有上限 / 合在一帧里的也看不到内容
#[test]
fn packed_content_is_not_visible_on_the_wire() {
    const TEXT: &[u8] = b"rmc-test: this text must not be visible";
    let limits = net::Limits { send_rate: Some(20_000), ..Default::default() };
    let mut s = server_config();
    s.limits = limits.clone();
    let mut c = client_config();
    c.limits = limits;
    let l = listen(s);
    let relay = Relay::start(port(&l, Scheme::Ws), None);
    let client = connect_to(vec![target(Scheme::Ws, relay.port)], c).unwrap_or_else(|e| panic!("连不上：{e}"));
    let server = l.accept_timeout(LONG).expect("服务端没有接到连接");

    let reliable = [&b"reliable "[..], TEXT].concat();
    let unreliable = [&b"unreliable "[..], TEXT].concat();
    // 刚好一块，压不动：它装好一帧以后限速要欠约 0.6 秒，后面两条在这期间都排好了，装进同一帧。
    // 看发送的计数，不等它到对端：它的尾巴留在发送缓冲里，还清了才发完，那时后面两条就各发各的了。
    let first = random_bytes(3, 16 * 1024);
    for (from, to) in [(&*client, &*server), (&*server, &*client)] {
        let before = from.stats().messages_sent;
        send(from, Channel::Reliable(1), first.clone());
        wait_until("第一条装好一帧", LONG, || from.stats().messages_sent > before);
        send(from, Channel::Reliable(0), reliable.clone());
        send(from, Channel::Unreliable, unreliable.clone());
        let got = [recv(to), recv(to), recv(to)];
        for (ch, want) in [(Channel::Reliable(1), &first), (Channel::Reliable(0), &reliable), (Channel::Unreliable, &unreliable)] {
            assert!(got.iter().any(|(c, m)| *c == ch && m[..] == want[..]), "{ch:?} 的消息没有原样收到");
        }
    }

    let log = relay.log.lock().unwrap();
    // 两条的内容，各 2 字节的头，16 字节的校验；可能还带着一条 ping、一条 pong，各 10 字节。
    let packed = reliable.len() + unreliable.len() + 2 * 2 + 16;
    for way in [TO_SERVER, TO_CLIENT] {
        let (raw, payloads) = (&log.raw[way], &log.payloads[way]);
        assert!(payloads.first().is_some_and(|p| contains(p, b"RMCN")), "方向 {way}：第一帧不是握手，切帧或去掩码不对");
        let sizes: Vec<_> = payloads.iter().skip(1).map(Vec::len).collect();
        let count = sizes.iter().filter(|n| (packed..=packed + 20).contains(n)).count();
        assert_eq!(count, 1, "方向 {way}：前提是两条装在同一帧，各帧的长度是 {sizes:?}");

        assert!(!contains(raw, TEXT), "方向 {way}：线上的字节里有原文");
        assert!(!payloads.iter().any(|p| contains(p, TEXT)), "方向 {way}：去掉掩码就看到了原文");
    }
}

/// net-transport / WebSocket 的端到端加密 / 改一个字节
#[test]
fn changed_byte_closes_the_connection() {
    for way in [TO_SERVER, TO_CLIENT] {
        for ch in [Channel::Reliable(2), Channel::Unreliable] {
            for place in [Place::First, Place::Middle, Place::Last] {
                let what = format!("方向 {way}，{ch:?}，{place:?}");
                let (_, delivered, reason) = tamper(way, ch, Action::Flip(place));
                assert!(matches!(reason, CloseReason::Protocol(_)), "{what}：应该是协议错误，得到 {reason:?}");
                assert!(delivered.is_empty(), "{what}：改过的消息交给了上层：{delivered:?}");
            }
        }
    }
}

/// net-transport / WebSocket 的端到端加密 / 重放
#[test]
fn replayed_frame_closes_the_connection() {
    for way in [TO_SERVER, TO_CLIENT] {
        for ch in [Channel::Reliable(2), Channel::Unreliable] {
            let what = format!("方向 {way}，{ch:?}");
            let (message, delivered, reason) = tamper(way, ch, Action::Twice);
            assert!(matches!(reason, CloseReason::Protocol(_)), "{what}：应该是协议错误，得到 {reason:?}");
            assert!(delivered.len() <= 1, "{what}：重放的消息交给了上层 {} 次", delivered.len());
            for (got_ch, m) in &delivered {
                assert!(*got_ch == ch && m[..] == message[..], "{what}：收到的不是发的那条");
            }
        }
    }
}
