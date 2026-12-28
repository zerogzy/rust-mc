//! QUIC：一条可靠通道一条单向流，不可靠通道用数据报（design.md D2、D12）。

use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use bytes::{Buf, Bytes, BytesMut};
use quinn::congestion::{BbrConfig, Controller, ControllerFactory, ControllerMetrics, CubicConfig};
use quinn_proto::{EndpointConfig, RandomConnectionIdGenerator, RttEstimator};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ConnectionError, Endpoint, RecvStream, SendDatagramError, SendStream, VarInt};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::MAX_UNRELIABLE;
use crate::cert::{Identity, Verifier};
use crate::config::{Congestion, Limits};
use crate::conn::{CloseReason, TransportKind};
use crate::frame;
use crate::handshake::MAX_LEN;
use crate::limit::{charge, ready};
use crate::link::{CLOSE_TIMEOUT, Link, add};
use crate::message::Channel;
use crate::ping::{Rtt, Silence};
use crate::secure::Secrets;
use crate::wire::{BoxFuture, Peer, Wire};

const ALPN: &[u8] = b"rust-mc";
/// 关闭代码：0 是上层要关，1 是对方的数据不对。
const CODE_NORMAL: VarInt = VarInt::from_u32(0);
const CODE_PROTOCOL: VarInt = VarInt::from_u32(1);
/// 客户端的连接号多长。服务器发来的每个包都带着它，默认是 8；编号快用完时 `quinn` 会拒绝新连接，
/// 2 字节够一个客户端端点同时开约 6000 条。
const CLIENT_CID: usize = 2;
/// 一次最多攒这么多字节再交给 QUIC。
const BATCH: usize = 64 * 1024;
/// 交给 QUIC 还没发的数据报最多这么多，其余留在自己的队列里，满了丢旧的。
const DATAGRAM_BUFFER: usize = 8 * 1024;
/// 套接字的内核缓冲。全部连接共用一个套接字，系统默认的 64 KiB 在人多时会溢出丢包。
const SOCKET_BUFFER: usize = 4 << 20;
/// 还没量到往返时间时当它是多少，握手的包丢了多久重发由它定：约 0.3、0.9、2.1 秒各发一次。默认的 333 毫秒是 1、3 秒，
/// 连丢两次就超过每个地址 3 秒的时限。
const INITIAL_RTT: Duration = Duration::from_millis(100);

fn transport(l: &Limits) -> Arc<quinn::TransportConfig> {
    let mut t = quinn::TransportConfig::default();
    let idle = l.idle_timeout.clamp(Duration::from_millis(100), Duration::from_secs(3600));
    t.max_idle_timeout(Some(idle.try_into().expect("一小时以内装得下")));
    t.keep_alive_interval(Some(idle / 3));
    t.initial_rtt(INITIAL_RTT);
    t.max_concurrent_uni_streams((Channel::UNRELIABLE_INDEX as u32).into());
    t.max_concurrent_bidi_streams(1u32.into());
    t.datagram_send_buffer_size(DATAGRAM_BUFFER);
    t.datagram_receive_buffer_size(Some(l.unreliable_queue.max(4096)));
    t.send_window(4 << 20);
    t.congestion_controller_factory(Arc::new(MeasuredConfig(l.congestion)));
    Arc::new(t)
}

/// 拥塞算法照原样转，只借它的 `on_ack` 量往返时间：`quinn` 自己给的是平滑过的，丢包时偏高很多。
struct Measured {
    inner: Box<dyn Controller>,
    rtt: Rtt,
}

struct MeasuredConfig(Congestion);

impl ControllerFactory for MeasuredConfig {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        let inner = match self.0 {
            Congestion::Cubic => Arc::new(CubicConfig::default()).build(now, mtu),
            Congestion::Bbr => Arc::new(BbrConfig::default()).build(now, mtu),
        };
        Box::new(Measured { inner, rtt: Rtt::default() })
    }
}

impl Controller for Measured {
    fn on_sent(&mut self, now: Instant, bytes: u64, last_packet_number: u64) {
        self.inner.on_sent(now, bytes, last_packet_number);
    }

    fn on_ack(&mut self, now: Instant, sent: Instant, bytes: u64, app_limited: bool, rtt: &RttEstimator) {
        self.rtt.sample(now, now.saturating_duration_since(sent));
        self.inner.on_ack(now, sent, bytes, app_limited, rtt);
    }

    fn on_end_acks(&mut self, now: Instant, in_flight: u64, app_limited: bool, largest: Option<u64>) {
        self.inner.on_end_acks(now, in_flight, app_limited, largest);
    }

    fn on_congestion_event(&mut self, now: Instant, sent: Instant, persistent: bool, lost_bytes: u64) {
        self.inner.on_congestion_event(now, sent, persistent, lost_bytes);
    }

    fn on_mtu_update(&mut self, new_mtu: u16) {
        self.inner.on_mtu_update(new_mtu);
    }

    fn window(&self) -> u64 {
        self.inner.window()
    }

    fn metrics(&self) -> ControllerMetrics {
        self.inner.metrics()
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Measured { inner: self.inner.clone_box(), rtt: self.rtt.clone() })
    }

    fn initial_window(&self) -> u64 {
        self.inner.initial_window()
    }

    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any> {
        self
    }
}

fn socket(addr: SocketAddr) -> std::io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::for_address(addr), Type::DGRAM, Some(Protocol::UDP))?;
    if addr.is_ipv6() && addr.ip().is_unspecified() {
        s.set_only_v6(false)?;
    }
    s.bind(&addr.into())?;
    // 系统可能给不了这么多，给多少算多少。
    let _ = s.set_recv_buffer_size(SOCKET_BUFFER);
    let _ = s.set_send_buffer_size(SOCKET_BUFFER);
    s.set_nonblocking(true)?;
    Ok(s.into())
}

/// 要在 `tokio` 运行时里调。
pub(crate) fn listen(addr: SocketAddr, identity: &Identity, l: &Limits) -> std::io::Result<Endpoint> {
    let bad = |e: String| std::io::Error::new(std::io::ErrorKind::InvalidInput, e);
    let tls = identity.tls(&[ALPN]).map_err(|e| bad(e.to_string()))?;
    let tls = QuicServerConfig::try_from(tls).map_err(|e| bad(e.to_string()))?;
    let mut c = quinn::ServerConfig::with_crypto(Arc::new(tls));
    c.transport_config(transport(l));
    Endpoint::new(Default::default(), Some(c), socket(addr)?, Arc::new(quinn::TokioRuntime))
}

pub(crate) fn client_endpoint(v6: bool) -> std::io::Result<Endpoint> {
    let any = if v6 { "[::]:0" } else { "0.0.0.0:0" };
    let mut c = EndpointConfig::default();
    c.cid_generator(|| Box::new(RandomConnectionIdGenerator::new(CLIENT_CID)));
    Endpoint::new(c, None, socket(any.parse().expect("写死的地址"))?, Arc::new(quinn::TokioRuntime))
}

pub(crate) async fn connect(
    endpoint: &Endpoint,
    addr: SocketAddr,
    host: &str,
    verifier: &Arc<Verifier>,
    l: &Limits,
) -> Result<Box<dyn Wire>, String> {
    let tls = QuicClientConfig::try_from(verifier.tls(&[ALPN])).map_err(|e| e.to_string())?;
    let mut c = quinn::ClientConfig::new(Arc::new(tls));
    c.transport_config(transport(l));
    let conn = endpoint.connect_with(c, addr, host).map_err(|e| e.to_string())?;
    let conn = CloseOnDrop(conn.await.map_err(|e| e.to_string())?);
    let (send, recv) = conn.0.open_bi().await.map_err(|e| e.to_string())?;
    Ok(QuicWire::new(conn, send, recv))
}

pub(crate) async fn accept(incoming: quinn::Incoming) -> Result<Box<dyn Wire>, String> {
    let conn = CloseOnDrop(incoming.await.map_err(|e| e.to_string())?);
    let (send, recv) = conn.0.accept_bi().await.map_err(|e| e.to_string())?;
    Ok(QuicWire::new(conn, send, recv))
}

/// 别处还拿着 `Connection` 的克隆时，丢掉这个也会断开。已经关过的不受影响。
struct CloseOnDrop(quinn::Connection);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close(CODE_NORMAL, b"");
    }
}

struct QuicWire {
    conn: CloseOnDrop,
    send: SendStream,
    recv: RecvStream,
}

impl QuicWire {
    fn new(conn: CloseOnDrop, send: SendStream, recv: RecvStream) -> Box<dyn Wire> {
        Box::new(QuicWire { conn, send, recv })
    }

    /// 流上的错误只说"连接没了"，原因在连接上。
    fn why(&self, e: impl std::fmt::Display) -> String {
        self.conn.0.close_reason().map_or_else(|| e.to_string(), |r| r.to_string())
    }
}

impl Wire for QuicWire {
    fn peer(&self) -> Peer {
        let remote = self.conn.0.remote_address();
        Peer { kind: TransportKind::Quic, remote, ip: remote.ip().to_canonical() }
    }

    fn send_handshake(&mut self, data: Bytes) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let mut bufs = [Bytes::copy_from_slice(&(data.len() as u32).to_le_bytes()), data];
            self.send.write_all_chunks(&mut bufs).await.map_err(|e| self.why(e))
        })
    }

    fn recv_handshake(&mut self) -> BoxFuture<'_, Result<Bytes, String>> {
        Box::pin(async move {
            let mut len = [0; 4];
            self.recv.read_exact(&mut len).await.map_err(|e| self.why(e))?;
            let len = u32::from_le_bytes(len) as usize;
            if len > MAX_LEN {
                return Err("握手数据太长".into());
            }
            let mut v = vec![0; len];
            self.recv.read_exact(&mut v).await.map_err(|e| self.why(e))?;
            Ok(v.into())
        })
    }

    /// TLS 的导出密钥（RFC 5705）：中间人要各建一条 TLS，两条导出的不同。
    fn exported(&self) -> Result<Vec<u8>, String> {
        let mut out = vec![0; 32];
        let r = self.conn.0.export_keying_material(&mut out, b"EXPORTER-rust-mc-session", b"");
        r.map(|()| out).map_err(|_| "取不到 TLS 的导出密钥".into())
    }

    fn secure(&mut self, _: Secrets) {}

    fn finish(mut self: Box<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let _ = self.send.finish();
            let _ = tokio::time::timeout(Duration::from_secs(1), self.send.stopped()).await;
        })
    }

    fn attach(&mut self, link: &Link) {
        let c = self.conn.0.clone();
        link.set_stats_source(move |s| {
            let st = c.stats();
            let measured = c.congestion_state().into_any().downcast::<Measured>().ok().and_then(|m| m.rtt.get());
            s.rtt = Some(measured.unwrap_or(st.path.rtt));
            s.loss = Some(st.path.lost_packets as f32 / st.path.sent_packets.max(1) as f32);
            s.bytes_sent = st.udp_tx.bytes;
            s.bytes_received = st.udp_rx.bytes;
            (s.datagrams_sent, s.datagrams_received) = (st.udp_tx.datagrams, st.udp_rx.datagrams);
        });
    }

    fn run(self: Box<Self>, link: Arc<Link>) -> BoxFuture<'static, CloseReason> {
        Box::pin(run(*self, link))
    }
}

async fn run(wire: QuicWire, link: Arc<Link>) -> CloseReason {
    let conn = &wire.conn.0;
    let protocol = |why: String| {
        conn.close(CODE_PROTOCOL, why.as_bytes());
        CloseReason::Protocol(why)
    };
    let mut closing = None;
    let deadline = tokio::time::sleep(Duration::MAX);
    tokio::pin!(deadline);
    let (read, write) = (read_all(conn, &link), write_all(conn, &link));
    let (dg_in, dg_out) = (datagrams_in(conn, &link), datagrams_out(conn, &link));
    tokio::pin!(read, write, dg_in, dg_out);
    let mut silence = Silence::new(link.limits.idle_timeout, Instant::now());
    let mut tick = silence.tick();
    let (mut write_done, mut in_done, mut out_done) = (false, false, false);
    loop {
        tokio::select! {
            // 读的那边结束就是连接没了，而且该收的都收了。
            r = &mut read => return match r {
                Err(why) => protocol(why),
                Ok(()) => {
                    if !in_done {
                        // 已经到了的数据报也交上去。
                        (&mut dg_in).await;
                    }
                    reason(conn.close_reason(), closing)
                }
            },
            r = &mut write, if !write_done => match r {
                Err(why) => return protocol(why),
                Ok(true) => {
                    // 写完可能比下面"要求关闭"那一支先轮到，所以原因在这里取，不看 `closing`。
                    let why = link.close_requested().await;
                    conn.close(CODE_NORMAL, why.as_bytes());
                    return CloseReason::Local(why);
                }
                // 发到一半连接断了，等读的那边收尾。
                Ok(false) => write_done = true,
            },
            () = &mut dg_in, if !in_done => in_done = true,
            () = &mut dg_out, if !out_done => out_done = true,
            _ = tick.tick() => if silence.is_dead(conn.stats().udp_rx.datagrams, Instant::now()) {
                return closing.map_or(CloseReason::TimedOut, CloseReason::Local);
            },
            why = link.close_requested(), if closing.is_none() => {
                closing = Some(why);
                deadline.as_mut().reset(tokio::time::Instant::now() + CLOSE_TIMEOUT);
            }
            () = &mut deadline, if closing.is_some() => {
                let why = closing.unwrap_or_default();
                conn.close(CODE_NORMAL, why.as_bytes());
                return CloseReason::Local(why);
            }
        }
    }
}

fn reason(e: Option<ConnectionError>, closing: Option<String>) -> CloseReason {
    match e {
        Some(ConnectionError::ApplicationClosed(c)) => {
            let why = String::from_utf8_lossy(&c.reason).into_owned();
            if c.error_code == CODE_PROTOCOL { CloseReason::Protocol(format!("对方说：{why}")) } else { CloseReason::Remote(why) }
        }
        // 本来就在关：原因是自己给的那个。
        Some(ConnectionError::TimedOut) => closing.map_or(CloseReason::TimedOut, CloseReason::Local),
        Some(ConnectionError::LocallyClosed) => closing.map_or(CloseReason::Shutdown, CloseReason::Local),
        Some(e) => CloseReason::Lost(e.to_string()),
        None => CloseReason::Lost("连接没了".into()),
    }
}

/// 哪条通道有了第一条消息，就给它开一条流。`Ok(true)`：要关了，而且都送到了；`Ok(false)`：连接断了。
async fn write_all(conn: &quinn::Connection, link: &Arc<Link>) -> Result<bool, String> {
    let mut tasks = JoinSet::new();
    let mut opened = [false; Channel::UNRELIABLE_INDEX];
    loop {
        // 先看关没关，再看有没有消息：关了以后不会再有新的，这样不会漏。
        let closed = link.out.is_closed();
        for ch in 0..opened.len() {
            if !opened[ch] && link.out.has(ch) {
                opened[ch] = true;
                tasks.spawn(write_channel(conn.clone(), link.clone(), ch));
            }
        }
        if closed {
            break;
        }
        tokio::select! {
            () = link.out.any.notified() => {}
            Some(r) = tasks.join_next() => if !r.map_err(|e| e.to_string())?? { return Ok(false) },
        }
    }
    while let Some(r) = tasks.join_next().await {
        if !r.map_err(|e| e.to_string())?? {
            return Ok(false);
        }
    }
    Ok(true)
}

async fn write_channel(conn: quinn::Connection, link: Arc<Link>, ch: usize) -> Result<bool, String> {
    let Ok(mut stream) = conn.open_uni().await else { return Ok(false) };
    if stream.write_all(&[ch as u8]).await.is_err() {
        return Ok(false);
    }
    let mut batch = Vec::new();
    while let Some(first) = link.out.pop_wait(ch).await {
        let (mut next, mut size) = (Some(first), 0);
        while let Some(m) = next {
            let (compressed, data) = frame::encode(m, link.limits.compress_over, link.max_send)?;
            let mut head = BytesMut::new();
            frame::put_varint(&mut head, (data.len() as u64) << 1 | u64::from(compressed));
            size += head.len() + data.len();
            batch.push(head.freeze());
            if !data.is_empty() {
                batch.push(data);
            }
            add(&link.counters.messages_sent, 1);
            next = if size < BATCH { link.out.pop(ch) } else { None };
        }
        ready(&link.send_bucket).await;
        charge(&link.send_bucket, size);
        if stream.write_all_chunks(&mut batch).await.is_err() {
            return Ok(false);
        }
        batch.clear();
        // 压缩一批要几毫秒，一直有消息时上面不会停下来等，得主动让别的连接轮一轮。
        tokio::task::yield_now().await;
    }
    // 关闭前等对方确认全部收到。
    let _ = stream.finish();
    Ok(matches!(stream.stopped().await, Ok(None)))
}

/// 收全部可靠通道，直到连接没了而且收到的都进了队列。
async fn read_all(conn: &quinn::Connection, link: &Arc<Link>) -> Result<(), String> {
    let mut tasks = JoinSet::new();
    let seen = Arc::new(AtomicU32::new(0));
    // 没收完的大消息一共能占多少字节
    let room = Arc::new(Semaphore::new(link.limits.max_message.min(u32::MAX as usize)));
    loop {
        tokio::select! {
            s = conn.accept_uni() => match s {
                Ok(s) => { tasks.spawn(read_channel(s, link.clone(), seen.clone(), room.clone())); }
                Err(_) => break,
            },
            Some(r) = tasks.join_next() => r.map_err(|e| e.to_string())??,
        }
    }
    while let Some(r) = tasks.join_next().await {
        r.map_err(|e| e.to_string())??;
    }
    Ok(())
}

async fn read_channel(mut s: RecvStream, link: Arc<Link>, seen: Arc<AtomicU32>, room: Arc<Semaphore>) -> Result<(), String> {
    let mut id = [0];
    if s.read_exact(&mut id).await.is_err() {
        return Ok(()); // 连接断了，由外面报原因
    }
    let ch = id[0] as usize;
    if ch >= Channel::UNRELIABLE_INDEX {
        return Err(format!("没有通道 {ch}"));
    }
    if seen.fetch_or(1 << ch, Ordering::Relaxed) & 1 << ch != 0 {
        return Err(format!("通道 {ch} 开了两次"));
    }
    let max = link.limits.max_message;
    let mut buf = BytesMut::new();
    let mut taken = None;
    while let Ok(Some(chunk)) = s.read_chunk(BATCH, true).await {
        ready(&link.recv_bucket).await; // 不读，流控就会让对方停下
        charge(&link.recv_bucket, chunk.bytes.len());
        buf.extend_from_slice(&chunk.bytes);
        // 长度左移一位，最低位是"压缩过"
        while let Some((head, skip)) = frame::varint(&buf)? {
            let len = (head >> 1) as usize;
            if len > max {
                return Err(format!("一条消息有 {len} 字节，超过上限 {max}"));
            }
            if buf.len() < skip + len {
                // 一次占下整条，占到的总收得完，几条通道不会互相等死；没占到就不读，流控会让对方停下
                if len > frame::SMALL && taken.is_none() {
                    taken = Some(room.acquire_many(len as u32).await.map_err(|e| e.to_string())?);
                }
                break;
            }
            buf.advance(skip);
            let m = frame::decode(head & 1 != 0,buf.split_to(len).freeze(), max)?;
            // 先放掉再排队：上层可能一直不取
            taken = None;
            if !link.inn.push_wait(ch, m.into()).await {
                return Ok(());
            }
        }
    }
    Ok(())
}

async fn datagrams_out(conn: &quinn::Connection, link: &Link) {
    loop {
        ready(&link.send_bucket).await;
        let Some(m) = link.out.pop_wait(Channel::UNRELIABLE_INDEX).await else { return };
        let b = m.into_bytes();
        if b.len() > MAX_UNRELIABLE {
            add(&link.counters.oversize, 1);
            continue;
        }
        charge(&link.send_bucket, b.len());
        // 等 QUIC 的缓冲有地方再给：等的时候自己的队列会丢旧的。
        match conn.send_datagram_wait(b).await {
            Ok(()) => add(&link.counters.messages_sent, 1),
            Err(SendDatagramError::ConnectionLost(_)) => return,
            Err(_) => add(&link.counters.oversize, 1),
        }
    }
}

async fn datagrams_in(conn: &quinn::Connection, link: &Link) {
    while let Ok(b) = conn.read_datagram().await {
        // 超速或者太大的直接丢，本来就允许丢。
        if b.len() > MAX_UNRELIABLE || link.recv_bucket.as_ref().is_some_and(|b| b.in_debt()) {
            continue;
        }
        charge(&link.recv_bucket, b.len());
        let _ = link.inn.push(Channel::UNRELIABLE_INDEX, b.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一条没有握手的连接，自己拼字节用：发送的一端，和收的一端读到的东西、读的结果。
    async fn raw_pair(limits: &Limits) -> (quinn::Connection, Arc<Link>, tokio::task::JoinHandle<Result<(), String>>, Endpoint, Endpoint) {
        use crate::cert::ServerAuth;
        use crate::conn::ConnInfo;
        let any = "127.0.0.1:0".parse().unwrap();
        let server = listen(any, &Identity::self_signed(&["localhost"]).unwrap(), limits).unwrap();
        let client = client_endpoint(false).unwrap();
        let tls = Verifier::new(&ServerAuth::Insecure, "x".into()).unwrap().tls(&[ALPN]);
        let mut c = quinn::ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls).unwrap()));
        c.transport_config(transport(limits));
        let to = client.connect_with(c, server.local_addr().unwrap(), "localhost").unwrap();
        let (to, from) = tokio::join!(to, async { server.accept().await.unwrap().await });
        let (to, from) = (to.unwrap(), from.unwrap());
        let info = ConnInfo { transport: TransportKind::Quic, remote: None, ip: None, game_version: String::new(), payload: Bytes::new(), session: None };
        let link = Link::new(info, limits.clone(), limits.max_message, None);
        let reader = link.clone();
        let reading = tokio::spawn(async move { read_all(&from, &reader).await });
        // 端点丢掉连接就断，交给调用方拿着
        (to, link, reading, server, client)
    }

    /// net-transport / 小消息的帧头有上限 / QUIC 上的坏帧头
    #[test]
    fn bad_heads_are_errors() {
        const MAX: usize = 1000;
        let limits = Limits { max_message: MAX, ..Default::default() };
        let mut over = BytesMut::new();
        frame::put_varint(&mut over, (MAX as u64 + 1) << 1);
        let mut huge = BytesMut::new();
        frame::put_varint(&mut huge, (1 << 35) - 1);
        let cases = [
            ("超过上限 1 字节", over.to_vec(), "超过上限"),
            ("能写下的最大长度", huge.to_vec(), "超过上限"),
            ("写了 6 个字节", vec![0x80, 0x80, 0x80, 0x80, 0x80, 1], "字节太多"),
            ("不是最短的写法", vec![0x86, 0, 1, 2, 3], "最短"),
        ];
        let rt = tokio::runtime::Runtime::new().unwrap();
        for (what, head, why) in cases {
            let work = async {
                let (to, link, reading, _server, _client) = raw_pair(&limits).await;
                let mut s = to.open_uni().await.unwrap();
                // 通道 3；先发一条好的（3 字节），确认断开只因为后面的头。后面什么内容都不发
                s.write_all(&[3, 3 << 1, 1, 2, 3]).await.unwrap();
                s.write_all(&head).await.unwrap();
                let r = reading.await.unwrap();
                assert!(r.as_ref().is_err_and(|e| e.contains(why)), "{what}：{r:?}");
                assert_eq!(link.inn.pop(3).unwrap().into_bytes()[..], [1, 2, 3], "{what}");
                assert!(link.inn.pop(3).is_none(), "{what}");
            };
            rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), work).await }).expect(what);
        }
    }

    /// net-transport / 没收完的消息占的内存有上限 / QUIC 上几条通道都发一半就停
    #[test]
    fn big_messages_take_turns() {
        const BIG: usize = 4 << 20;
        const PART: usize = BIG / 4 * 3;
        const LONG: Duration = Duration::from_secs(20);
        let all = Channel::UNRELIABLE_INDEX;
        let limits = Limits { max_message: BIG, ..Default::default() };
        let work = async {
            let (to, link, _reading, _server, _client) = raw_pair(&limits).await;
            let parts = Arc::new(AtomicU32::new(0));
            let go = tokio::sync::watch::Sender::new(false);
            for ch in 0..all {
                let (to, parts, mut go) = (to.clone(), parts.clone(), go.subscribe());
                tokio::spawn(async move {
                    let mut s = to.open_uni().await.unwrap();
                    s.write_all(&[ch as u8]).await.unwrap();
                    let mut head = BytesMut::new();
                    frame::put_varint(&mut head, (BIG as u64) << 1);
                    s.write_all(&head).await.unwrap();
                    s.write_all(&vec![ch as u8; PART]).await.unwrap();
                    parts.fetch_add(1, Ordering::Relaxed);
                    go.wait_for(|g| *g).await.unwrap();
                    s.write_all(&vec![ch as u8; BIG - PART]).await.unwrap();
                    let _ = s.stopped().await;
                });
            }
            while parts.load(Ordering::Relaxed) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(parts.load(Ordering::Relaxed), 1, "只该收下一条的四分之三");
            go.send_replace(true);
            let mut got = vec![false; all];
            while got.contains(&false) {
                for (ch, got) in got.iter_mut().enumerate() {
                    if let Some(m) = link.inn.pop(ch) {
                        assert!(!*got && m.into_bytes() == vec![ch as u8; BIG], "通道 {ch} 的消息不对");
                        *got = true;
                    }
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async { tokio::time::timeout(LONG, work).await }).expect("一直没有收完");
    }

    /// `quinn` 的空闲时限和自己的 `Silence` 谁先到看机器，两条路给的原因要一样。
    #[test]
    fn timeout_while_closing_is_local() {
        assert_eq!(reason(Some(ConnectionError::TimedOut), None), CloseReason::TimedOut);
        assert_eq!(reason(Some(ConnectionError::TimedOut), Some("走了".into())), CloseReason::Local("走了".into()));
    }
}
