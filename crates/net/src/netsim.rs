//! 坏网络模拟：回环上的中继，给测试和基准用（design.md D11）。
//!
//! 客户端连中继的地址，中继转给真正的服务端，两个方向各按 [`Conditions`] 处理。用自己的线程和高精度等待，
//! 不受 `tokio` 计时精度影响。丢掉中继时线程和套接字一起收掉。
//!
//! 回环上的 TCP 不会真的丢包，[`TcpRelay`] 把字节流切成段，按 `TcpModel` 算出丢包、重传以后每段什么时候到。
//! 参数取 Linux 的默认值；它是模型，不是真实的 TCP。

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// 一个方向上的网络状况。
#[derive(Clone, Copy, Debug)]
pub struct Conditions {
    /// 单程延迟。
    pub delay: Duration,
    /// 每个包另加 0 到这么多。
    pub jitter: Duration,
    /// 每个包丢掉的概率，0～1。
    pub loss: f64,
    /// 每个包额外晚到（被后面的超过）的概率，0～1。
    pub reorder: f64,
    /// 带宽，字节每秒。排队超过 200 毫秒的包丢掉。
    pub bandwidth: Option<u64>,
    /// 随机种子，同一个种子丢的是同样次序的包。
    pub seed: u64,
}

impl Default for Conditions {
    fn default() -> Self {
        Conditions {
            delay: Duration::ZERO,
            jitter: Duration::ZERO,
            loss: 0.0,
            reorder: 0.0,
            bandwidth: None,
            seed: 1,
        }
    }
}

const MAX_QUEUE: Duration = Duration::from_millis(200);
/// 线程多久看一次要不要停。
const POLL: Duration = Duration::from_millis(50);
const TICK: Duration = Duration::from_micros(500);

/// 一个方向的线路：决定每个包什么时候到、到不到。
struct Path {
    c: Conditions,
    rng: u64,
    /// 前面的包什么时候发完。
    free_at: Option<Instant>,
}

impl Path {
    fn new(c: Conditions, direction: u64) -> Path {
        Path { c, rng: c.seed.wrapping_mul(2).wrapping_add(direction), free_at: None }
    }

    /// SplitMix64，0～1。
    fn random(&mut self) -> f64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// 一个包现在发出，什么时候到；`None` 是丢了。每个包固定取三个随机数，次序不受参数影响。
    fn send(&mut self, now: Instant, bytes: usize) -> Option<Instant> {
        let (lost, late, jitter) = (self.random(), self.random(), self.random());
        let mut at = now;
        if let Some(rate) = self.c.bandwidth {
            let start = self.free_at.map_or(now, |f| f.max(now));
            if start - now > MAX_QUEUE {
                return None;
            }
            at = start + Duration::from_secs_f64(bytes as f64 / rate.max(1) as f64);
            self.free_at = Some(at);
        }
        if lost < self.c.loss {
            return None;
        }
        at += self.c.delay + self.c.jitter.mul_f64(jitter);
        if late < self.c.reorder {
            at += self.c.delay / 2 + Duration::from_millis(2);
        }
        Some(at)
    }
}

/// 停止标志和线程，两种中继共用。丢掉时等线程结束。
struct Workers {
    stop: Arc<AtomicBool>,
    blackhole: Arc<AtomicBool>,
    threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
    /// 有线程一直等着收的 UDP 套接字，停的时候往这些地址各发一个空包叫醒它们。
    waiting: Arc<Mutex<Vec<SocketAddr>>>,
}

impl Workers {
    fn new() -> Workers {
        Workers { stop: Arc::default(), blackhole: Arc::default(), threads: Arc::default(), waiting: Arc::default() }
    }

    fn spawn(threads: &Mutex<Vec<JoinHandle<()>>>, f: impl FnOnce() + Send + 'static) {
        let mut t = threads.lock().unwrap();
        t.retain(|h| !h.is_finished());
        t.push(std::thread::spawn(f));
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // 线程可能还在起新线程，取到空为止。
        loop {
            let all = std::mem::take(&mut *self.threads.lock().unwrap());
            if all.is_empty() {
                return;
            }
            let waiting = self.waiting.lock().unwrap().clone();
            if !waiting.is_empty() {
                let s = UdpSocket::bind("127.0.0.1:0").expect("回环上绑不了端口，叫不醒中继的线程");
                waiting.iter().for_each(|a| _ = s.send_to(&[], a));
            }
            for t in all {
                let _ = t.join();
            }
        }
    }
}

fn is_timeout(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
}

/// 等着送的 UDP 包，按到达时刻排。
#[derive(Default)]
struct Pending {
    heap: Mutex<BinaryHeap<Reverse<Packet>>>,
    arrived: Condvar,
}

struct Packet {
    at: Instant,
    order: u64,
    via: Arc<UdpSocket>,
    to: SocketAddr,
    data: Vec<u8>,
}

impl PartialEq for Packet {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o).is_eq()
    }
}
impl Eq for Packet {}
impl PartialOrd for Packet {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Packet {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        (self.at, self.order).cmp(&(o.at, o.order))
    }
}

/// UDP 中继，给 QUIC 用。一个客户端地址对应一个会话。
pub struct UdpRelay {
    addr: SocketAddr,
    workers: Workers,
}

impl UdpRelay {
    /// 监听回环上系统分配的端口，转给 `target`。
    pub fn start(target: SocketAddr, conditions: Conditions) -> io::Result<UdpRelay> {
        let front = Arc::new(local_udp()?);
        let addr = front.local_addr()?;
        let workers = Workers::new();
        let pending = Arc::new(Pending::default());

        let (p, stop) = (pending.clone(), workers.stop.clone());
        Workers::spawn(&workers.threads, move || deliver(&p, &stop));

        let (stop, hole) = (workers.stop.clone(), workers.blackhole.clone());
        let (threads, waiting) = (workers.threads.clone(), workers.waiting.clone());
        waiting.lock().unwrap().push(addr);
        Workers::spawn(&workers.threads, move || {
            let up = Mutex::new(Path::new(conditions, 0));
            let down = Arc::new(Mutex::new(Path::new(conditions, 1)));
            let mut sessions: HashMap<SocketAddr, Arc<UdpSocket>> = HashMap::new();
            receive(&front, &stop, |data, from| {
                if !sessions.contains_key(&from) {
                    // 不 `connect` 到服务端：那样叫醒它的空包会被系统挡掉。
                    let Ok((back, at)) = local_udp().and_then(|s| {
                        let at = s.local_addr()?;
                        Ok((Arc::new(s), at))
                    }) else { return };
                    sessions.insert(from, back.clone());
                    waiting.lock().unwrap().push(at);
                    let (front, down) = (front.clone(), down.clone());
                    let (pending, stop, hole) = (pending.clone(), stop.clone(), hole.clone());
                    Workers::spawn(&threads, move || {
                        receive(&back, &stop, |data, who| {
                            if who == target {
                                forward(&pending, &down, &hole, &front, from, data);
                            }
                        });
                    });
                }
                forward(&pending, &up, &hole, &sessions[&from], target, data);
            });
        });
        Ok(UdpRelay { addr, workers })
    }

    /// 客户端要连的地址。
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// `true` 以后两个方向的东西全部丢掉。
    pub fn set_blackhole(&self, on: bool) {
        self.workers.blackhole.store(on, Ordering::Relaxed);
    }
}

fn local_udp() -> io::Result<UdpSocket> {
    let s = UdpSocket::bind("127.0.0.1:0")?;
    let r = socket2::SockRef::from(&s);
    let _ = r.set_recv_buffer_size(1 << 20);
    let _ = r.set_send_buffer_size(1 << 20);
    Ok(s)
}

/// 一直等着收，不设接收超时：Windows 上包到的时候正好超时，会报超时，同时把这个包丢掉（机器忙时每十来次就有一次），
/// 而且不记在 [`Conditions::loss`] 里。停的时候由 [`Workers`] 发一个空包叫醒。
fn receive(s: &UdpSocket, stop: &AtomicBool, mut f: impl FnMut(&[u8], SocketAddr)) {
    let mut buf = vec![0; 65536];
    while !stop.load(Ordering::Relaxed) {
        // 出错多半是 Windows 上对面端口没开的回音，接着收。
        if let Ok((n, from)) = s.recv_from(&mut buf)
            && !stop.load(Ordering::Relaxed)
        {
            f(&buf[..n], from);
        }
    }
}

fn forward(
    pending: &Pending,
    path: &Mutex<Path>,
    hole: &AtomicBool,
    via: &Arc<UdpSocket>,
    to: SocketAddr,
    data: &[u8],
) {
    if hole.load(Ordering::Relaxed) {
        return;
    }
    let Some(at) = path.lock().unwrap().send(Instant::now(), data.len() + 28) else { return };
    let mut h = pending.heap.lock().unwrap();
    // 同一时刻到的按收到的先后。
    static ORDER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let order = ORDER.fetch_add(1, Ordering::Relaxed);
    h.push(Reverse(Packet { at, order, via: via.clone(), to, data: data.to_vec() }));
    drop(h);
    pending.arrived.notify_one();
}

fn deliver(p: &Pending, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let mut h = p.heap.lock().unwrap();
        if h.is_empty() {
            h = p.arrived.wait_timeout(h, POLL).unwrap().0;
        }
        let now = Instant::now();
        let mut due = Vec::new();
        while h.peek().is_some_and(|Reverse(x)| x.at <= now) {
            due.extend(h.pop());
        }
        let next = h.peek().map(|Reverse(x)| x.at);
        drop(h);
        let idle = due.is_empty();
        for Reverse(x) in due {
            let _ = x.via.send_to(&x.data, x.to);
        }
        if let (true, Some(at)) = (idle, next) {
            // 每次最多睡一小会儿：后来的包可能更早到期。
            std::thread::sleep(at.saturating_duration_since(now).min(TICK));
        }
    }
}

/// TCP 中继，给 WebSocket 用。丢包、乱序按 TCP 重传的模型变成延迟，不会真的丢字节。
pub struct TcpRelay {
    addr: SocketAddr,
    workers: Workers,
}

impl TcpRelay {
    pub fn start(target: SocketAddr, conditions: Conditions) -> io::Result<TcpRelay> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let workers = Workers::new();
        let (stop, hole) = (workers.stop.clone(), workers.blackhole.clone());
        let threads = workers.threads.clone();
        Workers::spawn(&workers.threads, move || {
            let mut n = 0;
            while !stop.load(Ordering::Relaxed) {
                let Ok((client, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                };
                let Ok(server) = TcpStream::connect(target) else { continue };
                for s in [&client, &server] {
                    let _ = s.set_nodelay(true);
                    let _ = s.set_nonblocking(true);
                }
                let (Ok(c2), Ok(s2)) = (client.try_clone(), server.try_clone()) else { continue };
                for (from, to) in [(client, server), (s2, c2)] {
                    let path = Path::new(conditions, n);
                    n += 1;
                    let (stop, hole) = (stop.clone(), hole.clone());
                    Workers::spawn(&threads, move || pump(from, to, TcpModel::new(path), &stop, &hole));
                }
            }
        });
        Ok(TcpRelay { addr, workers })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// `true` 以后不再转发任何字节，连接不断开。
    pub fn set_blackhole(&self, on: bool) {
        self.workers.blackhole.store(on, Ordering::Relaxed);
    }
}

/// 一个方向：读进来，过模型，写出去。
fn pump(mut from: TcpStream, mut to: TcpStream, mut model: TcpModel, stop: &AtomicBool, hole: &AtomicBool) {
    let mut buf = vec![0; 64 * 1024];
    let mut out: VecDeque<u8> = VecDeque::new();
    let mut eof = false;
    while !stop.load(Ordering::Relaxed) {
        if hole.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        let mut busy = false;
        // 没发的攒到一个缓冲的量就不读了，让发送方感到背压。
        if !eof && model.backlog() < MSS * 8 {
            match from.read(&mut buf) {
                Ok(0) => eof = true,
                Ok(n) => {
                    busy = true;
                    buf[..n].chunks(MSS).for_each(|c| model.push(c.to_vec()));
                }
                Err(e) if is_timeout(&e) => {}
                Err(_) => break,
            }
        }
        // 对面不收，接收窗口就关上。
        for s in model.poll(Instant::now(), WINDOW.saturating_sub(out.len()) / MSS) {
            out.extend(s);
        }
        while !out.is_empty() {
            match to.write(out.as_slices().0) {
                Ok(n) => {
                    out.drain(..n);
                    busy = true;
                }
                Err(e) if is_timeout(&e) => break,
                Err(_) => return shutdown(&from, &to),
            }
        }
        if eof && out.is_empty() && model.is_idle() {
            let _ = to.shutdown(std::net::Shutdown::Write);
            return;
        }
        if !busy {
            std::thread::sleep(TICK);
        }
    }
    shutdown(&from, &to);
}

fn shutdown(a: &TcpStream, b: &TcpStream) {
    let _ = a.shutdown(std::net::Shutdown::Both);
    let _ = b.shutdown(std::net::Shutdown::Both);
}

const MSS: usize = 1448;
/// 接收窗口。
const WINDOW: usize = 4 << 20;
const RTO_MIN: Duration = Duration::from_millis(200);

/// 一个方向的 TCP 发送方加接收方。
///
/// 选择确认；后面有 3 次发送被确认就当丢了，马上重传；2 倍往返时间没有确认就重发最后一段（尾部探测），
/// 再不行等超时（往返时间加 200 毫秒，每次加倍）。拥塞窗口从 10 段起，每轮翻倍，丢包乘 0.7，之后每轮加一段，
/// 超时从 1 段重来。确认本身不丢：后面的确认会补上。
struct TcpModel {
    path: Path,
    /// 还没发过的。
    unsent: VecDeque<Vec<u8>>,
    /// 发了还没确认的，按段号。
    flying: BTreeMap<u64, Segment>,
    next_id: u64,
    /// 发送次序，重传也算一次。
    sends: u64,
    events: BinaryHeap<Reverse<(Instant, u64, Event)>>,
    event_order: u64,
    /// 接收方：缺了前面的，先存着。
    waiting: BTreeMap<u64, Vec<u8>>,
    expected: u64,
    cwnd: f64,
    slow_start: bool,
    /// 这个次序以前的发送丢了，不再减窗口（一轮只减一次）。
    recover: u64,
    acked_send: u64,
    srtt: Option<Duration>,
    /// 最后一次发送或确认。
    last: Option<Instant>,
    probed: bool,
    backoff: u32,
}

struct Segment {
    data: Vec<u8>,
    send: u64,
    at: Instant,
    lost: bool,
    retransmitted: bool,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    Arrive { id: u64, send: u64 },
    Ack { id: u64, send: u64 },
}

impl TcpModel {
    fn new(path: Path) -> TcpModel {
        TcpModel {
            path,
            unsent: VecDeque::new(),
            flying: BTreeMap::new(),
            next_id: 0,
            sends: 0,
            events: BinaryHeap::new(),
            event_order: 0,
            waiting: BTreeMap::new(),
            expected: 0,
            cwnd: 10.0,
            slow_start: true,
            recover: 0,
            acked_send: 0,
            srtt: None,
            last: None,
            probed: false,
            backoff: 0,
        }
    }

    fn push(&mut self, data: Vec<u8>) {
        self.unsent.push_back(data);
    }

    fn backlog(&self) -> usize {
        self.unsent.iter().map(Vec::len).sum()
    }

    fn is_idle(&self) -> bool {
        self.unsent.is_empty() && self.flying.is_empty() && self.events.is_empty()
    }

    fn event(&mut self, at: Instant, e: Event) {
        self.event_order += 1;
        self.events.push(Reverse((at, self.event_order, e)));
    }

    fn transmit(&mut self, id: u64, now: Instant) {
        self.sends += 1;
        let send = self.sends;
        let s = self.flying.get_mut(&id).expect("只发在途的");
        (s.send, s.at, s.lost) = (send, now, false);
        let bytes = s.data.len() + 40;
        if let Some(at) = self.path.send(now, bytes) {
            self.event(at, Event::Arrive { id, send });
        }
        self.last = Some(now);
    }

    fn shrink(&mut self, send: u64) {
        if send > self.recover {
            self.recover = self.sends;
            self.cwnd = (self.cwnd * 0.7).max(2.0);
            self.slow_start = false;
        }
    }

    /// 走到 `now`，返回按次序能交给应用的数据。`window` 是接收方还能收几段。
    fn poll(&mut self, now: Instant, window: usize) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        while self.events.peek().is_some_and(|Reverse((at, ..))| *at <= now) {
            let Some(Reverse((at, _, e))) = self.events.pop() else { break };
            match e {
                Event::Arrive { id, send } => {
                    if id >= self.expected
                        && let Some(s) = self.flying.get(&id)
                    {
                        self.waiting.entry(id).or_insert_with(|| s.data.clone());
                    }
                    while let Some(d) = self.waiting.remove(&self.expected) {
                        out.push(d);
                        self.expected += 1;
                    }
                    self.event(at + self.path.c.delay, Event::Ack { id, send });
                }
                Event::Ack { id, send } => self.ack(id, send, at),
            }
        }
        self.timers(now);
        self.send_more(now, window);
        out
    }

    fn ack(&mut self, id: u64, send: u64, now: Instant) {
        if let Some(s) = self.flying.remove(&id) {
            if !s.retransmitted {
                let rtt = now - s.at;
                self.srtt = Some(self.srtt.map_or(rtt, |r| (r * 7 + rtt) / 8));
            }
            self.cwnd += if self.slow_start { 1.0 } else { 1.0 / self.cwnd };
        }
        self.acked_send = self.acked_send.max(send);
        (self.last, self.probed, self.backoff) = (Some(now), false, 0);
        let mut worst = 0;
        for s in self.flying.values_mut() {
            if !s.lost && s.send + 3 <= self.acked_send {
                s.lost = true;
                worst = worst.max(s.send);
            }
        }
        if worst > 0 {
            self.shrink(worst);
        }
    }

    fn timers(&mut self, now: Instant) {
        let (Some(last), false) = (self.last, self.flying.is_empty()) else { return };
        let srtt = self.srtt.unwrap_or(Duration::from_millis(100).max(self.path.c.delay * 2));
        let quiet = now.saturating_duration_since(last);
        if quiet >= (srtt + RTO_MIN) * (1 << self.backoff.min(6)) {
            self.flying.values_mut().for_each(|s| s.lost = true);
            (self.cwnd, self.slow_start) = (1.0, true);
            self.recover = self.sends;
            self.backoff += 1;
            self.last = Some(now);
        } else if !self.probed && self.backoff == 0 && quiet >= srtt * 2 {
            self.probed = true;
            let id = *self.flying.keys().next_back().expect("上面查过不空");
            self.flying.get_mut(&id).expect("刚取的").retransmitted = true;
            self.transmit(id, now);
        }
    }

    fn send_more(&mut self, now: Instant, window: usize) {
        let mut out = self.flying.values().filter(|s| !s.lost).count();
        let lost: Vec<u64> = self.flying.iter().filter(|(_, s)| s.lost).map(|(id, _)| *id).collect();
        for id in lost {
            if out as f64 >= self.cwnd {
                return;
            }
            self.flying.get_mut(&id).expect("刚取的").retransmitted = true;
            self.transmit(id, now);
            out += 1;
        }
        while (out as f64) < self.cwnd && self.flying.len() < window {
            let Some(data) = self.unsent.pop_front() else { return };
            let id = self.next_id;
            self.next_id += 1;
            self.flying.insert(id, Segment { data, send: 0, at: now, lost: false, retransmitted: false });
            self.transmit(id, now);
            out += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cond(delay: u64, loss: f64) -> Conditions {
        Conditions { delay: Duration::from_millis(delay), loss, ..Default::default() }
    }

    #[test]
    fn same_seed_same_losses() {
        let t = Instant::now();
        let run = |seed, direction| {
            let mut p = Path::new(Conditions { seed, ..cond(10, 0.1) }, direction);
            (0..5000).map(|_| p.send(t, 100).is_none()).collect::<Vec<_>>()
        };
        let a = run(3, 0);
        assert_eq!(a, run(3, 0));
        assert_ne!(a, run(4, 0));
        assert_ne!(a, run(3, 1));
        let lost = a.iter().filter(|l| **l).count();
        assert!((400..600).contains(&lost), "{lost}");
    }

    /// 不丢包的线路上隔一阵来一个包，一个都不能少。用接收超时收包时，这里会少几个。
    /// 一个发送方用一个中继：共用一个的话包来得密，中继不会等到超时，测不出来。
    #[test]
    fn sparse_packets_all_arrive() {
        const SENDERS: u8 = 24;
        const PACKETS: u8 = 40;
        // 确定的那一半：下面的收发靠碰巧才会少包。
        assert_eq!(local_udp().unwrap().read_timeout().unwrap(), None, "中继的套接字设了接收超时");
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let target = server.local_addr().unwrap();
        // 中继活到收完为止。发完再收：内核的缓冲装得下，收的这边不参与计时。
        let relays: Vec<_> = (0..SENDERS).map(|_| UdpRelay::start(target, Conditions::default()).unwrap()).collect();
        std::thread::scope(|s| {
            for (who, relay) in relays.iter().enumerate() {
                s.spawn(move || {
                    let c = UdpSocket::bind("127.0.0.1:0").unwrap();
                    for i in 0..PACKETS {
                        c.send_to(&[who as u8, i], relay.addr()).unwrap();
                        std::thread::sleep(Duration::from_millis(47 + (i as u64 * 7 + who as u64) % 10));
                    }
                });
            }
        });
        server.set_nonblocking(true).unwrap();
        let all = SENDERS as usize * PACKETS as usize;
        let mut got = std::collections::BTreeSet::new();
        let mut buf = [0; 16];
        let end = Instant::now() + Duration::from_secs(20);
        while got.len() < all && Instant::now() < end {
            match server.recv_from(&mut buf) {
                Ok((n, _)) => {
                    assert_eq!(n, 2);
                    got.insert((buf[0], buf[1]));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        assert_eq!(got.len(), all, "少了包");
    }

    #[test]
    fn delay_and_bandwidth() {
        let t = Instant::now();
        let mut p = Path::new(Conditions { bandwidth: Some(100_000), ..cond(10, 0.0) }, 0);
        assert_eq!(p.send(t, 1000).unwrap() - t, Duration::from_millis(20));
        assert_eq!(p.send(t, 1000).unwrap() - t, Duration::from_millis(30));
        let n = (0..100).filter(|_| p.send(t, 1000).is_some()).count();
        assert_eq!(n, 19, "排队超过 200 毫秒的丢掉");
    }

    /// 虚拟时间里跑模型：每 `every` 毫秒发一段，返回每段晚了多少毫秒。
    fn latencies(c: Conditions, n: u32, every: u32) -> Vec<u128> {
        let start = Instant::now();
        let mut m = TcpModel::new(Path::new(c, 0));
        let (mut sent, mut got) = (0u32, Vec::new());
        for ms in 0..n * every + 60_000 {
            let now = start + Duration::from_millis(ms as u64);
            if ms % every == 0 && sent < n {
                m.push(sent.to_le_bytes().to_vec());
                sent += 1;
            }
            for d in m.poll(now, 1000) {
                let i = u32::from_le_bytes(d.try_into().unwrap());
                assert_eq!(i as usize, got.len(), "次序");
                got.push((now - start).as_millis() - (i * every) as u128);
            }
        }
        assert_eq!(got.len(), n as usize, "全部送到");
        assert!(m.is_idle());
        got
    }

    #[test]
    fn tcp_without_loss_is_one_way_delay() {
        assert!(latencies(cond(25, 0.0), 200, 20).iter().all(|l| (25..=26).contains(l)));
    }

    /// 丢一段，后面的跟着等：快速重传要等后面 3 段的确认，再走一个单程。
    #[test]
    fn tcp_loss_blocks_what_follows() {
        let l = latencies(cond(25, 0.05), 3000, 20);
        let mut s = l.clone();
        s.sort();
        assert_eq!(s[s.len() / 2], 25);
        // 尾部探测（100 毫秒）或后 3 段的确认（60 + 50 毫秒）之后，再走一个单程 25 毫秒。
        let late = l.iter().filter(|x| **x > 26).count();
        assert!(late > 3000 * 5 / 100 * 2, "跟着等的比丢的多：{late}");
        assert!((100..=400).contains(&s[s.len() * 99 / 100]), "{}", s[s.len() * 99 / 100]);
    }

    #[test]
    fn tcp_survives_heavy_loss() {
        let c = Conditions { jitter: Duration::from_millis(10), reorder: 0.1, ..cond(10, 0.3) };
        latencies(c, 500, 5);
    }
}
