//! WebSocket：所有通道合在一条 TCP 上，可靠消息切块、各通道轮流，不可靠的插在前面（design.md D5、D12）。

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bytes::{Buf, BufMut, Bytes, BytesMut};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpSocket, TcpStream};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderMap, StatusCode};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error, Message as Frame};
use tokio_tungstenite::{WebSocketStream, accept_hdr_async_with_config, client_async_with_config};

use crate::MAX_UNRELIABLE;
use crate::addr::{Address, Scheme};
use crate::cert::{Verifier, server_name};
use crate::config::{IpRange, WsBind};
use crate::conn::{CloseReason, ConnectError, TransportKind};
use crate::frame;
use crate::handshake::MAX_LEN;
use crate::limit::{charge, ready};
use crate::link::{CLOSE_TIMEOUT, Link, add};
use crate::message::Channel;
use crate::ping::{PING_EVERY, Rtt, Silence};
use crate::secure::{Key, Secrets, TAG};
use crate::wire::{BoxFuture, Peer, Wire};

const HANDSHAKE: u8 = 0;

// 握手以后一帧里是一条或几条记录：头 u8、变长的长度、内容（openspec 变更 net-frame-slim）。
// 头的低 5 位是种类：0～15 是可靠通道的一块，下面这些是别的，其余的不认。最高位必须是 0。
const UNRELIABLE: u8 = 28;
const PING: u8 = 29;
const PONG: u8 = 30;
const BYE: u8 = 31;
const KIND: u8 = 0x1F;
const _: () = assert!(Channel::UNRELIABLE_INDEX <= UNRELIABLE as usize);

/// 只有可靠通道的块能带：这条消息的最后一块、这条消息压缩过。
const LAST: u8 = 1 << 5;
const COMPRESSED: u8 = 1 << 6;

const CHUNK: usize = 16 * 1024;
/// 一帧攒到这么多就发。最后那条可能是一整块，所以一帧最多约 `FILL + CHUNK`。
const FILL: usize = CHUNK / 2;
const _: () = assert!(FILL + CHUNK < MAX_LEN);

/// 明文或 TLS 的 TCP。
trait Io: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Io for T {}
type Socket = WebSocketStream<Box<dyn Io>>;

fn config() -> WebSocketConfig {
    let max = MAX_LEN.max(CHUNK) + 16 + TAG;
    WebSocketConfig::default()
        .read_buffer_size(16 * 1024)
        .write_buffer_size(16 * 1024)
        .max_message_size(Some(max))
        .max_frame_size(Some(max))
}

fn describe(e: Error) -> String {
    match e {
        Error::Http(r) => format!("服务器回了 HTTP {}", r.status()),
        e => e.to_string(),
    }
}

pub(crate) async fn connect(
    addr: SocketAddr,
    address: &Address,
    verifier: &Arc<Verifier>,
    send_buffer: Option<u32>,
) -> Result<Box<dyn Wire>, String> {
    let s = if addr.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() }.map_err(|e| e.to_string())?;
    if let Some(n) = send_buffer {
        let _ = s.set_send_buffer_size(n);
    }
    let tcp = s.connect(addr).await.map_err(|e| e.to_string())?;
    let _ = tcp.set_nodelay(true);
    let io: Box<dyn Io> = if address.scheme == Scheme::Wss {
        let name = server_name(&address.host).map_err(|e| e.to_string())?;
        let tls = tokio_rustls::TlsConnector::from(Arc::new(verifier.tls(&[b"http/1.1"])));
        Box::new(tls.connect(name, tcp).await.map_err(|e| e.to_string())?)
    } else {
        Box::new(tcp)
    };
    let (socket, _) =
        client_async_with_config(address.to_string(), io, Some(config())).await.map_err(describe)?;
    let peer = Peer { kind: TransportKind::WebSocket, remote: addr, ip: addr.ip().to_canonical() };
    Ok(Box::new(WsWire { socket, peer, shared: Shared::new(), keys: None }))
}

pub(crate) async fn accept(
    tcp: TcpStream,
    remote: SocketAddr,
    tls: Option<tokio_rustls::TlsAcceptor>,
    bind: &WsBind,
) -> Result<Box<dyn Wire>, String> {
    let _ = tcp.set_nodelay(true);
    let io: Box<dyn Io> = match tls {
        Some(t) => Box::new(t.accept(tcp).await.map_err(|e| e.to_string())?),
        None => Box::new(tcp),
    };
    let mut ip = remote.ip().to_canonical();
    #[allow(clippy::result_large_err)] // 类型是库定的
    let check = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        if req.uri().path() != bind.path {
            let mut r = ErrorResponse::new(None);
            *r.status_mut() = StatusCode::NOT_FOUND;
            return Err(r);
        }
        ip = real_ip(ip, req.headers(), &bind.real_ip_header, &bind.trusted_proxies);
        Ok(resp)
    };
    let socket = accept_hdr_async_with_config(io, check, Some(config())).await.map_err(describe)?;
    Ok(Box::new(WsWire { socket, peer: Peer { kind: TransportKind::WebSocket, remote, ip }, shared: Shared::new(), keys: None }))
}

/// 从右往左跳过可信代理，取第一个不可信的。头是客户端能伪造的，右边的才是代理加的。
fn real_ip(direct: IpAddr, headers: &HeaderMap, name: &str, trusted: &[IpRange]) -> IpAddr {
    let is_trusted = |ip: IpAddr| trusted.iter().any(|r| r.contains(ip));
    if !is_trusted(direct) {
        return direct;
    }
    let mut found = direct;
    let all: Vec<&str> = headers.get_all(name).iter().map(|v| v.to_str().unwrap_or("?")).collect();
    for part in all.iter().rev().flat_map(|v| v.rsplit(',')) {
        // 看不懂的就停在它右边那个，不再往左信。
        let Ok(ip) = part.trim().parse::<IpAddr>() else { break };
        found = ip.to_canonical();
        if !is_trusted(found) {
            break;
        }
    }
    found
}

struct WsWire {
    socket: Socket,
    peer: Peer,
    shared: Arc<Shared>,
    /// 握手完才有：（发，收）。
    keys: Option<(Key, Key)>,
}

fn frame_of(kind: u8, body: &[u8]) -> BytesMut {
    let mut b = BytesMut::with_capacity(1 + body.len() + TAG);
    b.put_u8(kind);
    b.put_slice(body);
    b
}

/// 在一帧后面接一条记录。
fn put_record(frame: &mut BytesMut, head: u8, body: &[u8]) {
    frame.reserve(6 + body.len() + TAG);
    frame.put_u8(head);
    frame::put_varint(frame, body.len() as u64);
    frame.put_slice(body);
}

/// 从一帧里取下一条记录，返回（头，内容）。`whole` 是整帧多长。
fn take_record(rest: &mut Bytes, whole: usize) -> Result<(u8, Bytes), String> {
    let head = *rest.first().ok_or("空帧")?;
    let (len, skip) = frame::varint(&rest[1..])?.ok_or("一条记录没有写完长度")?;
    let left = rest.len() - 1 - skip;
    if len > left as u64 {
        return Err(format!("一条记录有 {len} 字节，这一帧只剩 {left}"));
    }
    rest.advance(1 + skip);
    let body = rest.split_to(len as usize);
    // 切片会让整帧的内存一直留着，上层迟迟不取的小消息就绕过了队列的上限，所以小的复制出来
    Ok((head, if body.len() * 2 < whole { Bytes::copy_from_slice(&body) } else { body }))
}

impl Wire for WsWire {
    fn peer(&self) -> Peer {
        self.peer
    }

    fn send_handshake(&mut self, data: Bytes) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move { self.socket.send(Frame::Binary(frame_of(HANDSHAKE, &data).freeze())).await.map_err(describe) })
    }

    fn recv_handshake(&mut self) -> BoxFuture<'_, Result<Bytes, String>> {
        Box::pin(async move {
            loop {
                match self.socket.next().await {
                    Some(Ok(Frame::Binary(mut b))) if b.first() == Some(&HANDSHAKE) => return Ok(b.split_off(1)),
                    Some(Ok(Frame::Ping(_) | Frame::Pong(_))) => {}
                    Some(Ok(_)) => return Err("握手数据不对".into()),
                    Some(Err(e)) => return Err(describe(e)),
                    None => return Err("对方断开了".into()),
                }
            }
        })
    }

    /// `ws://` 没有加密，`wss://` 可能只到 CDN 为止，都不能当两端的密钥。
    fn exported(&self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }

    fn secure(&mut self, s: Secrets) {
        self.keys = Some((s.send, s.recv));
    }

    fn finish(mut self: Box<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let _ = tokio::time::timeout(Duration::from_secs(1), async {
                let _ = self.socket.close(None).await;
                while let Some(Ok(_)) = self.socket.next().await {}
            })
            .await;
        })
    }

    fn attach(&mut self, link: &Link) {
        let s = self.shared.clone();
        link.set_stats_source(move |st| st.rtt = s.rtt.lock().unwrap().get());
    }

    fn run(self: Box<Self>, link: Arc<Link>) -> BoxFuture<'static, CloseReason> {
        let keys = self.keys.expect("握手完了才会跑");
        Box::pin(run(self.socket, self.shared, link, keys))
    }
}

/// 读和写两半共用的。
struct Shared {
    /// 收到过多少帧。
    heard: AtomicU64,
    /// 读的那半在等上层取消息或等限速，这时听不到对方不算超时。
    stalled: AtomicBool,
    /// 要回给对方的 ping；只留最新的，对方猛发也不会攒。
    pong: Mutex<Option<u64>>,
    /// ping 里的时间戳从这里起算（微秒），对方原样发回来。
    start: Instant,
    rtt: Mutex<Rtt>,
}

impl Shared {
    fn new() -> Arc<Shared> {
        Arc::new(Shared {
            heard: AtomicU64::new(0),
            stalled: AtomicBool::new(false),
            pong: Mutex::default(),
            start: Instant::now(),
            rtt: Mutex::default(),
        })
    }

    /// 时间戳是对方发回来的，可能是乱写的：比现在还晚的不算。
    fn pong(&self, stamp: u64) {
        let now = Instant::now();
        let sent = self.start.checked_add(Duration::from_micros(stamp));
        if let Some(rtt) = sent.and_then(|s| now.checked_duration_since(s)) {
            self.rtt.lock().unwrap().sample(now, rtt);
        }
    }

    fn hear(&self) {
        self.heard.fetch_add(1, Ordering::Relaxed);
    }
}

async fn run(socket: Socket, shared: Arc<Shared>, link: Arc<Link>, (send, recv): (Key, Key)) -> CloseReason {
    let (sink, stream) = socket.split();
    let idle = link.limits.idle_timeout.max(Duration::from_millis(100));
    let mut silence = Silence::new(idle, Instant::now());
    let mut tick = silence.tick();
    let mut closing = None;
    let deadline = tokio::time::sleep(Duration::MAX);
    tokio::pin!(deadline);
    let (read, write) = (read(stream, recv, &link, &shared), write(sink, send, &link, &shared, PING_EVERY.min(idle / 3)));
    tokio::pin!(read, write);
    let mut write_done = false;
    loop {
        tokio::select! {
            r = &mut read => return match closing {
                // 我们要关，对方也断了：正常收尾。
                Some(why) if write_done => CloseReason::Local(why),
                _ => r,
            },
            r = &mut write, if !write_done => match r {
                // 写不动了；对方可能刚说了再见，等读的那半给原因。
                Err(None) => write_done = true,
                Err(Some(why)) => return CloseReason::Protocol(why),
                Ok(()) => {
                    // 再见发完了，等对方断，免得 TCP 复位丢掉在途的数据。这一支可能比"要求关闭"先轮到。
                    write_done = true;
                    if closing.is_none() {
                        closing = Some(link.close_requested().await);
                        deadline.as_mut().reset(tokio::time::Instant::now() + CLOSE_TIMEOUT);
                    }
                }
            },
            _ = tick.tick() => {
                if shared.stalled.load(Ordering::Relaxed) {
                    shared.hear();
                }
                if silence.is_dead(shared.heard.load(Ordering::Relaxed), Instant::now()) {
                    return closing.map_or(CloseReason::TimedOut, CloseReason::Local);
                }
            }
            why = link.close_requested(), if closing.is_none() => {
                closing = Some(why);
                deadline.as_mut().reset(tokio::time::Instant::now() + CLOSE_TIMEOUT);
            }
            () = &mut deadline, if closing.is_some() => return CloseReason::Local(closing.unwrap_or_default()),
        }
    }
}

/// 正在切块发的一条可靠消息。
struct Partial {
    data: Bytes,
    compressed: bool,
    /// 发过一块了没有。
    started: bool,
    big: bool,
}

/// `Ok`：要关了，剩下的和再见都写完了；`Err(None)`：写不动了；`Err(Some)`：要发的消息不对。
async fn write(
    mut sink: SplitSink<Socket, Frame>,
    mut key: Key,
    link: &Link,
    shared: &Shared,
    ping_every: Duration,
) -> Result<(), Option<String>> {
    let mut partial: [Option<Partial>; Channel::UNRELIABLE_INDEX] = std::array::from_fn(|_| None);
    let mut turn = 0;
    let mut ping_at = Instant::now();
    loop {
        // 限速等在取消息之前：等的时候不可靠队列会丢旧的，取到的是新的。
        ready(&link.send_bucket).await;
        let closed = link.out.is_closed();
        // 已经排着的攒进一帧，合用一次加密；没有了就发，不等还没来的。
        let mut frame = BytesMut::new();
        while frame.len() < FILL {
            let pong = shared.pong.lock().unwrap().take();
            if let Some(n) = pong {
                put_record(&mut frame, PONG, &n.to_le_bytes());
            } else if Instant::now() >= ping_at {
                ping_at = Instant::now() + ping_every;
                put_record(&mut frame, PING, &(shared.start.elapsed().as_micros() as u64).to_le_bytes());
            } else if let Some(m) = link.out.pop(Channel::UNRELIABLE_INDEX) {
                let b = m.into_bytes();
                if b.len() > MAX_UNRELIABLE {
                    add(&link.counters.oversize, 1);
                    continue;
                }
                add(&link.counters.messages_sent, 1);
                put_record(&mut frame, UNRELIABLE, &b);
            } else if !next_chunk(link, &mut partial, &mut turn, &mut frame)? {
                break;
            }
        }
        if frame.is_empty() {
            sink.flush().await.map_err(|_| None)?;
            if closed {
                break;
            }
            tokio::select! {
                () = link.out.any.notified() => {}
                () = tokio::time::sleep_until(ping_at.into()) => {}
            }
            continue;
        }
        key.seal(&mut frame);
        add(&link.counters.bytes_sent, frame.len());
        charge(&link.send_bucket, frame.len());
        sink.feed(Frame::Binary(frame.freeze())).await.map_err(|_| None)?;
    }
    let why = link.close_requested().await;
    let mut bye = BytesMut::new();
    put_record(&mut bye, BYE, why.as_bytes());
    key.seal(&mut bye);
    sink.feed(Frame::Binary(bye.freeze())).await.map_err(|_| None)?;
    sink.close().await.map_err(|_| None)
}

/// 往 `frame` 后面接下一块，没有要发的返回 `false`。各通道轮流，每次一块。
/// 大的一次只切一条，别的大的等着：对方攒着的半条消息就不会多（[`frame::SMALL`]）。
fn next_chunk(
    link: &Link,
    partial: &mut [Option<Partial>; Channel::UNRELIABLE_INDEX],
    turn: &mut usize,
    frame: &mut BytesMut,
) -> Result<bool, String> {
    for i in 0..partial.len() {
        let ch = (*turn + i) % partial.len();
        if partial[ch].is_none()
            && let Some(m) = link.out.pop(ch)
        {
            let (compressed, data) = frame::encode(m, link.limits.compress_over, link.max_send)?;
            partial[ch] = Some(Partial { big: data.len() > frame::SMALL, data, compressed, started: false });
        }
        let busy = partial.iter().flatten().any(|p| p.big && p.started);
        let Some(p) = &mut partial[ch] else { continue };
        if p.big && !p.started && busy {
            continue;
        }
        p.started = true;
        let chunk = p.data.split_to(p.data.len().min(CHUNK));
        let last = p.data.is_empty();
        let flags = if last { LAST } else { 0 } | if p.compressed { COMPRESSED } else { 0 };
        put_record(frame, ch as u8 | flags, &chunk);
        if last {
            partial[ch] = None;
            add(&link.counters.messages_sent, 1);
        }
        *turn = (ch + 1) % partial.len();
        return Ok(true);
    }
    Ok(false)
}

async fn read(mut stream: SplitStream<Socket>, mut key: Key, link: &Link, shared: &Shared) -> CloseReason {
    let max = link.limits.max_message;
    let mut partial: [Vec<u8>; Channel::UNRELIABLE_INDEX] = std::array::from_fn(|_| Vec::new());
    loop {
        let b = match stream.next().await {
            Some(Ok(Frame::Binary(b))) => b,
            Some(Ok(Frame::Ping(_) | Frame::Pong(_))) => {
                shared.hear();
                continue;
            }
            Some(Ok(Frame::Close(_))) => return CloseReason::Lost("对方断开了".into()),
            Some(Ok(_)) => return CloseReason::Protocol("收到了文本帧".into()),
            Some(Err(e @ (Error::Capacity(_) | Error::Protocol(_)))) if !is_reset(&e) => {
                return CloseReason::Protocol(e.to_string());
            }
            Some(Err(e)) => return CloseReason::Lost(e.to_string()),
            None => return CloseReason::Lost("对方断开了".into()),
        };
        shared.hear();
        add(&link.counters.bytes_received, b.len());
        charge(&link.recv_bucket, b.len());
        let result = async {
            // 一般只有这一份引用，就地解；不是的话复制一份
            let mut b = b.try_into_mut().unwrap_or_else(|b| BytesMut::from(&b[..]));
            key.open(&mut b)?;
            let mut b = b.freeze();
            let size = b.len();
            let number = |b: &Bytes| b[..].try_into().map(u64::from_le_bytes).map_err(|_| "ping 的长度不对");
            // 至少一条：空帧也是坏的
            loop {
                let (head, body) = take_record(&mut b, size)?;
                match head {
                    UNRELIABLE if body.len() <= MAX_UNRELIABLE => {
                        let _ = link.inn.push(Channel::UNRELIABLE_INDEX, body.into());
                    }
                    UNRELIABLE => return Err("不可靠消息太长".to_owned()),
                    PING => {
                        *shared.pong.lock().unwrap() = Some(number(&body)?);
                        link.out.any.notify_one();
                    }
                    PONG => shared.pong(number(&body)?),
                    BYE => return Ok(Some(String::from_utf8_lossy(&body).into_owned())),
                    _ => {
                        let ch = (head & KIND) as usize;
                        if head & !(KIND | LAST | COMPRESSED) != 0 || ch >= partial.len() {
                            return Err(format!("不认识的记录 {head:#04x}"));
                        }
                        let held: usize = partial.iter().map(Vec::len).sum();
                        if held + body.len() > max + partial.len() * frame::SMALL {
                            return Err("没发完的消息加起来太多".into());
                        }
                        let p = &mut partial[ch];
                        if p.len() + body.len() > max {
                            return Err(format!("一条消息超过上限 {max} 字节"));
                        }
                        if head & LAST == 0 {
                            p.extend_from_slice(&body);
                        } else {
                            let whole = if p.is_empty() {
                                body
                            } else {
                                p.extend_from_slice(&body);
                                std::mem::take(p).into()
                            };
                            let m = frame::decode(head & COMPRESSED != 0, whole, max)?;
                            // 上层不取，这里就停着不读，TCP 会让对方也停下。
                            shared.stalled.store(true, Ordering::Relaxed);
                            link.inn.push_wait(ch, m.into()).await;
                        }
                    }
                }
                if b.is_empty() {
                    return Ok(None);
                }
            }
        }
        .await;
        match result {
            Err(why) => return CloseReason::Protocol(why),
            Ok(Some(why)) => return CloseReason::Remote(why),
            Ok(None) => {}
        }
        if link.recv_bucket.is_some() {
            shared.stalled.store(true, Ordering::Relaxed);
            ready(&link.recv_bucket).await;
        }
        if shared.stalled.swap(false, Ordering::Relaxed) {
            shared.hear();
        }
    }
}

/// 对方没打招呼就断了 TCP，`tungstenite` 也算成协议错误。
fn is_reset(e: &Error) -> bool {
    use tokio_tungstenite::tungstenite::error::ProtocolError;
    matches!(e, Error::Protocol(ProtocolError::ResetWithoutClosingHandshake))
}

/// 名字早点查，配置错了在连之前就报。
pub(crate) fn check_host(address: &Address) -> Result<(), ConnectError> {
    server_name(&address.host).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// net-transport / 小消息的帧头有上限 / 小消息不占着整帧的内存
    #[test]
    fn small_record_does_not_keep_the_frame() {
        let mut f = BytesMut::new();
        put_record(&mut f, 1 | LAST, &[7; CHUNK]);
        put_record(&mut f, 2 | LAST, b"x");
        assert_eq!(f.len(), 1 + 3 + CHUNK + 1 + 1 + 1, "前提：两条在同一帧");
        let (mut rest, whole) = (f.freeze(), CHUNK + 7);
        let (_, big) = take_record(&mut rest, whole).unwrap();
        let (head, small) = take_record(&mut rest, whole).unwrap();
        assert_eq!((head, &small[..]), (2 | LAST, &b"x"[..]));
        assert!(rest.is_empty());
        drop(rest);
        assert!(big.is_unique(), "小的还占着那一帧");
        assert!(big == vec![7; CHUNK]);
    }

    /// 已经排着的小消息装在一帧里，每条的头 2 字节；大的攒够就停。
    #[test]
    fn queued_messages_share_a_frame() {
        use crate::conn::ConnInfo;
        let info = ConnInfo { transport: TransportKind::WebSocket, remote: None, ip: None, game_version: String::new(), payload: Bytes::new(), session: None };
        let limits = crate::Limits::default();
        let link = Link::new(info, limits.clone(), limits.max_message, None);
        for i in 0..30u8 {
            assert!(link.out.push(i as usize % 3, vec![i; 20].into()).is_ok());
        }
        let mut partial = std::array::from_fn(|_| None);
        let (mut turn, mut f) = (0, BytesMut::new());
        while next_chunk(&link, &mut partial, &mut turn, &mut f).unwrap() {}
        assert_eq!(f.len(), 30 * 22);
        let (mut rest, whole) = (f.freeze(), 30 * 22);
        for i in 0..30u8 {
            let (head, body) = take_record(&mut rest, whole).unwrap();
            assert_eq!((head, &body[..]), (i % 3 | LAST, &[i; 20][..]));
        }
        assert!(take_record(&mut rest, whole).is_err(), "没有了");
    }

    #[test]
    fn real_ip_rules() {
        let proxies: Vec<IpRange> = ["10.0.0.0/8", "127.0.0.1"].iter().map(|s| s.parse().unwrap()).collect();
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let run = |direct: &str, values: &[&str]| {
            let mut h = HeaderMap::new();
            for v in values {
                h.append("x-forwarded-for", v.parse().unwrap());
            }
            real_ip(ip(direct), &h, "X-Forwarded-For", &proxies).to_string()
        };
        assert_eq!(run("8.8.8.8", &["1.1.1.1"]), "8.8.8.8", "不是可信代理，头不算数");
        assert_eq!(run("10.1.1.1", &[]), "10.1.1.1");
        assert_eq!(run("10.1.1.1", &["6.6.6.6, 1.1.1.1 , 10.2.2.2"]), "1.1.1.1");
        assert_eq!(run("10.1.1.1", &["6.6.6.6", "1.1.1.1"]), "1.1.1.1", "头写了两遍，后一个在右边");
        assert_eq!(run("10.1.1.1", &["10.3.3.3,10.2.2.2"]), "10.3.3.3", "全是可信的取最左边");
        assert_eq!(run("10.1.1.1", &["1.1.1.1, bad, 10.2.2.2"]), "10.2.2.2", "看不懂的左边不信");
        assert_eq!(run("127.0.0.1", &["::ffff:9.9.9.9"]), "9.9.9.9");
    }
}
