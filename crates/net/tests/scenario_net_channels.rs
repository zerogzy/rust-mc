//! net-transport 的场景测试：通道收发、背压、统计、关闭、压缩。
//!
//! 单独成一个程序：断言时限（一次收发 50 毫秒内、往返时间、多久发现对端没了），和别的能力的测试同时跑会抢 CPU 而超时。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::*;
use net::netsim::{Conditions, TcpRelay, UdpRelay};
use net::{Bytes, Channel, ClientConfig, CloseReason, Connection, Limits, MAX_UNRELIABLE, Message, Packet, Scheme};
use net::{SendError, ServerConfig};

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

enum Relay {
    Udp(UdpRelay),
    Tcp(TcpRelay),
}

impl Relay {
    fn blackhole(&self) {
        match self {
            Relay::Udp(r) => r.set_blackhole(true),
            Relay::Tcp(r) => r.set_blackhole(true),
        }
    }
}

/// 客户端经过坏网络中继连到服务端。
fn relay_pair(kind: Kind, conditions: Conditions, s: ServerConfig, c: ClientConfig) -> (Pair, Relay) {
    let listener = listen(s);
    let (relay, to) = match kind {
        Kind::Quic => {
            let r = UdpRelay::start(listener.quic_addr().unwrap(), conditions).unwrap();
            let to = target(Scheme::Quic, r.addr().port());
            (Relay::Udp(r), to)
        }
        Kind::Ws => {
            let r = TcpRelay::start(listener.ws_addr().unwrap(), conditions).unwrap();
            let to = target(Scheme::Ws, r.addr().port());
            (Relay::Tcp(r), to)
        }
        Kind::Memory => panic!("内存通道不过中继"),
    };
    let client = connect_to(vec![to], c).unwrap_or_else(|e| panic!("{kind:?} 经中继连不上：{e}"));
    let server = listener.accept_timeout(LONG).expect("服务端没有接到连接");
    (Pair { client, server, listener }, relay)
}

/// 一直发到连续 `QUIET` 都是 `Full`，返回排进去的条数和最后还回来的那条。总字节数到 `cap` 还没停就失败。
fn fill(c: &dyn Connection, ch: Channel, cap: usize, make: impl Fn(usize) -> Bytes) -> (usize, Message) {
    const QUIET: Duration = Duration::from_millis(500);
    let (mut count, mut bytes) = (0, 0);
    let mut msg = Message::from(make(0));
    let mut full_since: Option<Instant> = None;
    loop {
        match c.try_send(ch, msg) {
            Ok(()) => {
                bytes += make(count).len();
                assert!(bytes < cap, "对端不读，发了 {bytes} 字节还没有停下");
                count += 1;
                msg = make(count).into();
                full_since = None;
            }
            Err(SendError::Full(back)) => {
                if full_since.get_or_insert_with(Instant::now).elapsed() >= QUIET {
                    return (count, back);
                }
                msg = back;
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) => panic!("发不出去：{e}"),
        }
    }
}

/// 等某一条通道的下一条。
fn recv_on(c: &dyn Connection, ch: Channel, end: Instant) -> Bytes {
    loop {
        match c.try_recv_on(ch) {
            Ok(Some(m)) => return m.into_bytes(),
            Ok(None) => std::thread::sleep(Duration::from_millis(1)),
            Err(e) => panic!("连接关了：{e}"),
        }
        assert!(Instant::now() < end, "{ch:?} 到时限还没有收到");
    }
}

// ---- 按通道收发消息 ----

const ORDERED: usize = 1000;

/// 第 `i` 条的内容。长度 0 到 40000，多数较短；一半压得动、一半压不动。第 `ORDERED` 条是结束标记，
/// 正好在那个位置收到它就说明前面不多不少。
fn ordered_message(side: u8, ch: u8, i: usize) -> Vec<u8> {
    let len = match i {
        ORDERED => return b"end".to_vec(),
        0 => 0,
        1 => 40000,
        _ if i % 10 == 0 => i * 7919 % 40001,
        _ => i * 7919 % 2001,
    };
    let seed = (side as u64) << 40 | (ch as u64) << 32 | i as u64;
    if i % 2 == 1 {
        return random_bytes(seed + 1, len);
    }
    let mut v = seed.to_le_bytes().repeat(len / 8 + 1);
    v.truncate(len);
    v
}

fn reliable_ordered(kind: Kind) {
    let p = pair(kind);
    let send_all = |c: &dyn Connection, side: u8| {
        for i in 0..=ORDERED {
            for ch in 0..3 {
                send(c, Channel::Reliable(ch), ordered_message(side, ch, i));
            }
        }
    };
    let recv_all = |c: &dyn Connection, side: u8| {
        let mut next = [0usize; 3];
        for _ in 0..3 * (ORDERED + 1) {
            let (ch, got) = recv(c);
            let Channel::Reliable(ch @ 0..3) = ch else { panic!("{kind:?} 收到没发过的通道 {ch:?}") };
            let i = next[ch as usize];
            assert!(i <= ORDERED, "{kind:?} 通道 {ch} 多收了消息");
            assert!(got == ordered_message(side, ch, i), "{kind:?} 通道 {ch} 第 {i} 条不对（{} 字节）", got.len());
            next[ch as usize] += 1;
        }
    };
    std::thread::scope(|s| {
        s.spawn(|| send_all(&*p.client, 0));
        s.spawn(|| send_all(&*p.server, 1));
        s.spawn(|| recv_all(&*p.server, 0));
        s.spawn(|| recv_all(&*p.client, 1));
    });
}

// net-transport / 按通道收发消息 / 可靠通道有序不丢
#[test]
fn reliable_ordered_memory() {
    reliable_ordered(Kind::Memory);
}

// net-transport / 按通道收发消息 / 可靠通道有序不丢
#[test]
fn reliable_ordered_quic() {
    reliable_ordered(Kind::Quic);
}

// net-transport / 按通道收发消息 / 可靠通道有序不丢
#[test]
fn reliable_ordered_ws() {
    reliable_ordered(Kind::Ws);
}

// net-transport / 按通道收发消息 / 不可靠通道
#[test]
fn unreliable_size_limit() {
    assert_eq!(MAX_UNRELIABLE, 1024);
    for kind in ALL {
        let p = pair(kind);
        let data = random_bytes(7, 1024);
        p.client.try_send(Channel::Unreliable, data.clone().into()).unwrap();
        let big = p.client.try_send(Channel::Unreliable, vec![0; 1025].into());
        assert!(matches!(big, Err(SendError::TooLarge { max: 1024 })), "{kind:?} 1025 字节得到 {big:?}");
        let (ch, got) = recv(&*p.server);
        assert_eq!(ch, Channel::Unreliable, "{kind:?}");
        assert!(got == data, "{kind:?} 内容变了");
    }
}

// net-transport / 按通道收发消息 / 通道互不堵
#[test]
fn quic_channels_do_not_block_each_other() {
    let p = pair(Kind::Quic);
    let block = Bytes::from(random_bytes(1, 16 * KIB));
    fill(&*p.client, Channel::Reliable(1), 64 * MIB, |_| block.clone());

    let end = Instant::now() + Duration::from_secs(5);
    for i in 0..100u32 {
        send(&*p.client, Channel::Reliable(2), i.to_le_bytes().to_vec());
    }
    for i in 0..100u32 {
        let got = recv_on(&*p.server, Channel::Reliable(2), end);
        assert_eq!(got[..], i.to_le_bytes(), "通道 2 第 {i} 条不对");
    }
    assert!(Instant::now() < end, "通道 2 超过 5 秒才收完");
}

// net-transport / 按通道收发消息 / 大消息不堵小消息
#[test]
fn ws_large_message_does_not_block_small() {
    let slow = Conditions { bandwidth: Some(1_000_000), ..Default::default() };
    // 这里不测握手：时限放长
    let (mut s, mut c) = (server_config(), client_config());
    s.handshake_timeout = LONG;
    c.ws_timeout = LONG;
    let (p, _relay) = relay_pair(Kind::Ws, slow, s, c);
    let big = random_bytes(2, MIB);
    p.client.try_send(Channel::Reliable(1), big.clone().into()).unwrap();
    p.client.try_send(Channel::Reliable(2), b"0123456789".to_vec().into()).unwrap();

    let (ch, got) = recv(&*p.server);
    assert_eq!(ch, Channel::Reliable(2), "小消息被大消息堵住了");
    assert_eq!(got[..], b"0123456789"[..]);
    let (ch, got) = recv(&*p.server);
    assert_eq!(ch, Channel::Reliable(1));
    assert!(got == big, "大消息内容变了");
}

struct Probe {
    text: String,
    encoded: Arc<AtomicUsize>,
}

impl Packet for Probe {
    fn encode(&self, out: &mut Vec<u8>) {
        self.encoded.fetch_add(1, Ordering::SeqCst);
        out.extend_from_slice(b"probe:");
        out.extend_from_slice(self.text.as_bytes());
    }
}

// net-transport / 按通道收发消息 / 内存通道不序列化
#[test]
fn memory_passes_the_object_itself() {
    for kind in ALL {
        let p = pair(kind);
        let encoded = Arc::new(AtomicUsize::new(0));
        let probe = Box::new(Probe { text: "你好".into(), encoded: encoded.clone() });
        let sent_at = &raw const *probe as usize;
        p.client.try_send(Channel::Reliable(0), Message::Packet(probe)).unwrap();
        let (ch, got) = p.server.recv_timeout(LONG).unwrap().expect("没有收到");
        assert_eq!(ch, Channel::Reliable(0));
        if kind == Kind::Memory {
            let got = got.downcast::<Probe>().expect("内存通道收到的不是原来的类型");
            assert_eq!(&raw const *got as usize, sent_at, "不是同一个对象");
            assert_eq!(got.text, "你好");
            assert_eq!(encoded.load(Ordering::SeqCst), 0, "内存通道调了 encode");
        } else {
            let Message::Bytes(got) = got else { panic!("{kind:?} 收到的不是字节") };
            assert_eq!(got[..], *"probe:你好".as_bytes(), "{kind:?}");
            assert!(encoded.load(Ordering::SeqCst) > 0, "{kind:?} 没有调 encode");
        }
    }
}

// ---- 不阻塞和背压 ----

fn backpressure(kind: Kind) {
    let limits = Limits { send_queue: 256 * KIB, recv_queue: 256 * KIB, ..Default::default() };
    let p = pair_limits(kind, limits);
    let ch = Channel::Reliable(3);
    let make = |i: usize| Bytes::from(random_bytes(i as u64 + 1, 16 * KIB));

    let (count, back) = fill(&*p.client, ch, 64 * MIB, make);
    assert!(count > 0, "{kind:?} 一条都没发出去");
    assert!(p.client.stats().queued_bytes > 0, "{kind:?} 队列满了却说没有排队的");
    let back = back.into_bytes();
    assert!(back == make(count), "{kind:?} 还回来的消息变了");

    // 对端开始读以后，从还回来的那条接着发
    let total = count + 100;
    std::thread::scope(|s| {
        s.spawn(|| {
            send(&*p.client, ch, back);
            for i in count + 1..total {
                send(&*p.client, ch, make(i));
            }
        });
        for i in 0..total {
            let (got_ch, got) = recv(&*p.server);
            assert_eq!(got_ch, ch);
            assert!(got == make(i), "{kind:?} 第 {i} 条不对");
        }
    });
}

// net-transport / 不阻塞和背压 / 对端不读时发送方停下
#[test]
fn backpressure_memory() {
    backpressure(Kind::Memory);
}

// net-transport / 不阻塞和背压 / 对端不读时发送方停下
#[test]
fn backpressure_quic() {
    backpressure(Kind::Quic);
}

// net-transport / 不阻塞和背压 / 对端不读时发送方停下
#[test]
fn backpressure_ws() {
    backpressure(Kind::Ws);
}

// net-transport / 不阻塞和背压 / 不可靠消息只留新的
//
// 超过 2 秒：20 KB/s 下，已经进了各级缓冲的几十 KB 要几秒才走完。队列和内核缓冲调小就是为了少等。
#[test]
fn ws_unreliable_keeps_the_newest() {
    let slow = Conditions { bandwidth: Some(20_000), ..Default::default() };
    let (mut s, mut c) = (server_config(), client_config());
    // 这里不测握手：时限放长
    s.handshake_timeout = LONG;
    c.ws_timeout = LONG;
    c.limits.unreliable_queue = 16 * KIB;
    c.limits.ws_send_buffer = Some(16 << 10);
    let (p, _relay) = relay_pair(Kind::Ws, slow, s, c);
    for i in 0..2000u32 {
        let mut m = vec![0; 500];
        m[..4].copy_from_slice(&i.to_le_bytes());
        p.client.try_send(Channel::Unreliable, m.into()).unwrap();
    }

    let end = Instant::now() + Duration::from_secs(60);
    let mut got = Vec::new();
    while got.last() != Some(&1999) {
        assert!(Instant::now() < end, "最后一条没有收到，收到 {} 条，最后是 {:?}", got.len(), got.last());
        let (ch, m) = recv(&*p.server);
        assert_eq!(ch, Channel::Unreliable);
        assert_eq!(m.len(), 500);
        let i = u32::from_le_bytes(m[..4].try_into().unwrap());
        assert!(got.last().is_none_or(|last| *last < i), "序号没有递增：{:?} 之后是 {i}", got.last());
        got.push(i);
    }
    assert!(got.len() < 2000, "一条都没丢");
    assert!(p.client.stats().unreliable_dropped > 0, "丢了却没有计数");
}

// net-transport / 不阻塞和背压 / 调用不等网络
#[test]
fn calls_do_not_wait_for_the_network() {
    for kind in NETWORK {
        let far = Conditions { delay: Duration::from_millis(100), ..Default::default() };
        // 这里不测握手：机器忙时经中继握手会超过默认时限，时限放长
        let (mut s, mut c) = (server_config(), client_config());
        s.handshake_timeout = LONG;
        (c.quic_timeout, c.ws_timeout) = (LONG, LONG);
        let (p, _relay) = relay_pair(kind, far, s, c);
        let (mut slowest, mut total) = (Duration::ZERO, Duration::ZERO);
        let mut record = |t: Duration| {
            slowest = slowest.max(t);
            total += t;
        };
        // 一共 10 MB，超过默认的 4 MiB 队列，后面的都落在队列满的情况
        let data = Bytes::from(random_bytes(3, 1000));
        let mut full = 0;
        for _ in 0..10000 {
            let m = Message::from(data.clone());
            let t = Instant::now();
            let r = p.client.try_send(Channel::Reliable(0), m);
            record(t.elapsed());
            match r {
                Ok(()) => {}
                Err(SendError::Full(_)) => full += 1,
                Err(e) => panic!("{kind:?} 发不出去：{e}"),
            }
        }
        for _ in 0..10000 {
            let t = Instant::now();
            let r = p.client.try_recv();
            record(t.elapsed());
            assert!(matches!(r, Ok(None)), "{kind:?} 收到了没发过的东西：{r:?}");
        }
        assert!(full > 0, "{kind:?} 队列没有满过，没测到背压时的情况");
        assert!(slowest < Duration::from_millis(50), "{kind:?} 最慢的一次用了 {slowest:?}");
        assert!(total < Duration::from_secs(1), "{kind:?} 总共用了 {total:?}");
    }
}

// ---- 统计 ----

// net-transport / 统计 / 往返时间和丢包
//
// 超过 2 秒：规格要求来回发 5 秒。
#[test]
fn quic_rtt_and_loss() {
    let bad = Conditions { delay: Duration::from_millis(40), loss: 0.10, ..Default::default() };
    // 这里不测握手：丢包时握手要重传，时限放长
    let (mut s, mut c) = (server_config(), client_config());
    s.handshake_timeout = LONG;
    c.quic_timeout = LONG;
    let (p, _relay) = relay_pair(Kind::Quic, bad, s, c);

    let end = Instant::now() + Duration::from_secs(5);
    let mut echoed = 0;
    while Instant::now() < end {
        match p.client.try_send(Channel::Reliable(0), vec![1; 200].into()) {
            Ok(()) | Err(SendError::Full(_)) => {}
            Err(e) => panic!("发不出去：{e}"),
        }
        while let Some((ch, m)) = p.server.try_recv().unwrap() {
            send(&*p.server, ch, m);
        }
        while p.client.try_recv().unwrap().is_some() {
            echoed += 1;
        }
        // 发送的节奏，不是在等什么
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(echoed > 0, "没有消息回来");
    for (who, conn) in [("客户端", &p.client), ("服务端", &p.server)] {
        let s = conn.stats();
        let rtt = s.rtt.expect("QUIC 要有往返时间");
        let loss = s.loss.expect("QUIC 要有丢包率");
        assert!((Duration::from_millis(80)..=Duration::from_millis(160)).contains(&rtt), "{who} 往返时间 {rtt:?}");
        assert!((0.03..=0.25).contains(&loss), "{who} 丢包率 {loss}");
    }
}

// net-transport / 统计 / 每种实现给什么
#[test]
fn stats_per_transport() {
    for kind in ALL {
        let p = pair(kind);
        for i in 0..100 {
            send(&*p.client, Channel::Reliable(0), random_bytes(i + 1, 1000));
        }
        for _ in 0..100 {
            recv(&*p.server);
        }
        // 计数可能比消息到对端晚一点点
        wait_until("发送方消息数到 100", LONG, || p.client.stats().messages_sent >= 100);
        let s = p.client.stats();
        assert_eq!(s.messages_sent, 100, "{kind:?}");
        assert_eq!(p.server.stats().messages_received, 100, "{kind:?}");
        match kind {
            Kind::Memory => {
                assert_eq!(s.rtt, None, "内存通道没有往返时间");
                assert_eq!(s.loss, None, "内存通道没有丢包率");
            }
            Kind::Quic => {
                assert!(s.bytes_sent > 0, "QUIC 发送字节数是 0");
                assert!(s.rtt.is_some(), "QUIC 要有往返时间");
                assert!(s.loss.is_some(), "QUIC 要有丢包率");
            }
            Kind::Ws => {
                assert!(s.bytes_sent > 0, "WebSocket 发送字节数是 0");
                assert_eq!(s.loss, None, "WebSocket 查不到丢包率");
                // 要等第一次 ping 回来
                wait_until("WebSocket 的往返时间", LONG, || p.client.stats().rtt.is_some());
                assert_eq!(p.client.stats().loss, None, "WebSocket 查不到丢包率");
            }
        }
    }
}

// ---- 关闭 ----

// net-transport / 关闭 / 关闭前的消息送得到
#[test]
fn close_delivers_queued_messages() {
    for kind in ALL {
        let p = pair(kind);
        for i in 0..200 {
            p.server.try_send(Channel::Reliable(0), random_bytes(i + 1, 10000).into()).unwrap();
        }
        p.server.close("服务器关闭");
        let late = p.server.try_send(Channel::Reliable(0), vec![1].into());
        assert!(matches!(late, Err(SendError::Closed)), "{kind:?} 关闭后还能发：{late:?}");

        for i in 0..200 {
            let (ch, got) = recv(&*p.client);
            assert_eq!(ch, Channel::Reliable(0));
            assert!(got == random_bytes(i + 1, 10000), "{kind:?} 第 {i} 条不对");
        }
        // 关闭的消息可能还在路上，等它到；到了以后 `try_recv` 一直给同样的原因
        let expected = CloseReason::Remote("服务器关闭".into());
        match p.client.recv_timeout(LONG) {
            Err(e) => assert_eq!(e, expected, "{kind:?}"),
            Ok(m) => panic!("{kind:?} 200 条以后应该是关闭，得到 {m:?}"),
        }
        assert_eq!(p.client.try_recv().unwrap_err(), expected, "{kind:?}");
    }
}

fn peer_vanishes(kind: Kind) {
    let limits = Limits { idle_timeout: Duration::from_secs(1), ..Default::default() };
    let (mut s, mut c) = (server_config(), client_config());
    s.limits = limits.clone();
    c.limits = limits;
    // 这里不测握手：时限放长
    s.handshake_timeout = LONG;
    (c.quic_timeout, c.ws_timeout) = (LONG, LONG);
    let (p, relay) = relay_pair(kind, Conditions::default(), s, c);
    send(&*p.client, Channel::Reliable(0), b"hi".to_vec());
    assert_eq!(recv(&*p.server).1[..], b"hi"[..], "断网以前应该是通的");

    relay.blackhole();
    wait_until("两端都报关闭", Duration::from_secs(5), || p.client.closed().is_some() && p.server.closed().is_some());
    for (who, conn) in [("客户端", &p.client), ("服务端", &p.server)] {
        let reason = wait_closed(&**conn);
        assert!(matches!(reason, CloseReason::TimedOut | CloseReason::Lost(_)), "{kind:?} {who} 的原因是 {reason:?}");
    }
}

// net-transport / 关闭 / 对端没了
#[test]
fn peer_vanishes_quic() {
    peer_vanishes(Kind::Quic);
}

// net-transport / 关闭 / 对端没了
#[test]
fn peer_vanishes_ws() {
    peer_vanishes(Kind::Ws);
}

// net-transport / 关闭 / 丢掉连接对象等于关闭
#[test]
fn dropping_a_connection_closes_it() {
    for kind in ALL {
        let Pair { client: client1, server: server1, listener } = pair(kind);
        let client2 = connect(&listener, kind, client_config()).unwrap();
        let server2 = listener.accept_timeout(LONG).expect("服务端没有接到第二条连接");
        assert_eq!(listener.connection_count(), 2, "{kind:?}");

        // 客户端丢掉。服务端那头的对象还拿着，连接数也要减
        drop(client1);
        assert_eq!(wait_closed(&*server1), CloseReason::Remote(String::new()), "{kind:?}");
        wait_until("连接数减到 1", LONG, || listener.connection_count() == 1);
        assert_eq!(server2.closed(), None, "{kind:?} 另一条连接受了影响");

        // 服务端丢掉
        drop(server2);
        assert_eq!(wait_closed(&*client2), CloseReason::Remote(String::new()), "{kind:?}");
        wait_until("连接数减到 0", LONG, || listener.connection_count() == 0);
    }
}

// net-transport / 关闭 / 空闲但网络正常
//
// 超过 2 秒：规格要求空闲 2 秒，两种协议并行。
#[test]
fn idle_connection_stays_open() {
    std::thread::scope(|s| {
        for kind in NETWORK {
            s.spawn(move || {
                let p = pair_limits(kind, Limits { idle_timeout: Duration::from_millis(500), ..Default::default() });
                let end = Instant::now() + Duration::from_secs(2);
                while Instant::now() < end {
                    assert_eq!(p.client.closed(), None, "{kind:?} 客户端空闲时断了");
                    assert_eq!(p.server.closed(), None, "{kind:?} 服务端空闲时断了");
                    std::thread::sleep(Duration::from_millis(10));
                }
                for (from, to) in [(&p.client, &p.server), (&p.server, &p.client)] {
                    send(&**from, Channel::Reliable(0), b"still here".to_vec());
                    let (ch, got) = recv(&**to);
                    assert_eq!(ch, Channel::Reliable(0), "{kind:?}");
                    assert_eq!(got[..], b"still here"[..], "{kind:?}");
                }
            });
        }
    });
}

// net-transport / 关闭 / 对端不读时也关得掉
//
// 超过 2 秒：关闭要先等剩下的消息最多 3 秒，三种实现并行。
#[test]
fn close_finishes_when_peer_does_not_read() {
    std::thread::scope(|s| {
        for kind in ALL {
            s.spawn(move || {
                let p = pair(kind);
                let block = Bytes::from(random_bytes(4, 16 * KIB));
                fill(&*p.client, Channel::Reliable(0), 64 * MIB, |_| block.clone());

                let expected = CloseReason::Local("不等了".into());
                let start = Instant::now();
                p.client.close("不等了");
                if kind == Kind::Memory {
                    assert_eq!(p.client.closed(), Some(expected.clone()), "内存通道应该立即关掉");
                }
                wait_until("对端不读时关掉", Duration::from_secs(5), || p.client.closed().is_some());
                assert!(start.elapsed() < Duration::from_secs(5), "{kind:?} 用了 {:?}", start.elapsed());
                assert_eq!(p.client.closed(), Some(expected.clone()), "{kind:?}");
                assert_eq!(p.client.try_recv().unwrap_err(), expected, "{kind:?}");
            });
        }
    });
}

// ---- 压缩 ----

// net-transport / 压缩 / 大消息压缩
#[test]
fn large_messages_are_compressed() {
    for kind in NETWORK {
        let p = pair_limits(kind, Limits { compress_over: Some(KIB), ..Default::default() });
        let sent = || p.client.stats().bytes_sent;
        let pass = |data: Vec<u8>| {
            send(&*p.client, Channel::Reliable(0), data.clone());
            assert!(recv(&*p.server).1 == data, "{kind:?} 内容变了");
        };

        let start = sent();
        pass(b"minecraft:stone;".repeat(MIB / 16));
        // 计数可能比消息到对端晚一点点
        wait_until("发送字节数变多", LONG, || sent() > start);
        let repeated = sent() - start;
        assert!(repeated < 200_000, "{kind:?} 重复数据发了 {repeated} 字节");

        let start = sent();
        pass(random_bytes(9, MIB));
        wait_until("随机数据的发送字节数到 1 MiB", LONG, || sent() - start >= MIB as u64);
        let random = sent() - start;
        assert!(random <= (MIB as u64) * 13 / 10, "{kind:?} 随机数据发了 {random} 字节");
    }
}
