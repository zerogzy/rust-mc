//! 网络连接的公共部分：两组队列、统计、关闭。QUIC 和 WebSocket 共用。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;

use crate::config::Limits;
use crate::conn::{CloseReason, ConnInfo, Connection, SendError, Stats};
use crate::limit::Bucket;
use crate::message::{Channel, Message};
use crate::queue::{PushError, Queues};
use crate::wire::Wire;
use crate::MAX_UNRELIABLE;

/// `close` 以后最多花多久送完剩下的。
pub(crate) const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_REASON: usize = 512;

/// 占着一个连接名额，丢掉时还回去。
pub(crate) struct Slot {
    count: Arc<AtomicUsize>,
    /// 同时占着这个地址的一个名额。
    ip: Option<(Arc<PerIp>, IpAddr)>,
}

/// 占着的连接名额：一共几个，每个地址几个。
#[derive(Default)]
pub(crate) struct Taken {
    pub all: Arc<AtomicUsize>,
    pub per_ip: Arc<PerIp>,
}

/// 每个地址占着几个名额，没有的不在里面。
#[derive(Default)]
pub(crate) struct PerIp(Mutex<HashMap<IpAddr, usize>>);

impl Slot {
    pub fn take(count: &Arc<AtomicUsize>, max: usize) -> Option<Slot> {
        count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < max).then_some(n + 1))
            .ok()
            .map(|_| Slot { count: count.clone(), ip: None })
    }

    /// 再占这个地址的一个名额，一个地址最多 `max` 个；满了返回 None，原来的也还回去。
    pub fn with_ip(mut self, per_ip: &Arc<PerIp>, ip: IpAddr, max: usize) -> Option<Slot> {
        // 双栈套接字上 IPv4 会写成 ::ffff:a.b.c.d
        let ip = ip.to_canonical();
        let mut of = per_ip.0.lock().unwrap();
        let n = of.entry(ip).or_default();
        if *n >= max {
            return None;
        }
        *n += 1;
        drop(of);
        self.ip = Some((per_ip.clone(), ip));
        Some(self)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.count.fetch_sub(1, Ordering::AcqRel);
        if let Some((per_ip, ip)) = self.ip.take() {
            let mut of = per_ip.0.lock().unwrap();
            if let Some(n) = of.get_mut(&ip) {
                *n -= 1;
                if *n == 0 {
                    of.remove(&ip);
                }
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Counters {
    pub bytes_sent: AtomicU64,
    pub bytes_received: AtomicU64,
    pub messages_sent: AtomicU64,
    /// 编码后才发现超过上限而丢掉的不可靠消息。
    pub oversize: AtomicU64,
}

pub(crate) fn add(c: &AtomicU64, n: usize) {
    c.fetch_add(n as u64, Ordering::Relaxed);
}

type StatsSource = Box<dyn Fn(&mut Stats) + Send + Sync>;

pub(crate) struct Link {
    pub info: ConnInfo,
    pub limits: Limits,
    /// 能发的单条上限：自己的和对端的取小。
    pub max_send: usize,
    pub out: Queues,
    pub inn: Queues,
    pub counters: Counters,
    pub send_bucket: Option<Bucket>,
    pub recv_bucket: Option<Bucket>,
    close: watch::Sender<Option<String>>,
    /// 协议自己填的统计；断开时取最后一次，然后放掉它（它拿着协议的句柄）。
    source: Mutex<(Option<StatsSource>, Stats)>,
    slot: Mutex<Option<Slot>>,
}

impl Link {
    pub fn new(info: ConnInfo, limits: Limits, peer_max: usize, slot: Option<Slot>) -> Arc<Link> {
        Arc::new(Link {
            info,
            max_send: limits.max_message.min(peer_max),
            out: Queues::outgoing(&limits),
            inn: Queues::incoming(&limits),
            counters: Counters::default(),
            send_bucket: Bucket::new(limits.send_rate),
            recv_bucket: Bucket::new(limits.recv_rate),
            close: watch::Sender::new(None),
            source: Mutex::new((None, Stats::default())),
            slot: Mutex::new(slot),
            limits,
        })
    }

    pub fn set_stats_source(&self, f: impl Fn(&mut Stats) + Send + Sync + 'static) {
        self.source.lock().unwrap().0 = Some(Box::new(f));
    }

    pub fn request_close(&self, reason: &str) {
        let end = (0..=reason.len().min(MAX_REASON)).rev().find(|i| reason.is_char_boundary(*i)).unwrap_or(0);
        self.close.send_if_modified(|r| {
            let first = r.is_none();
            r.get_or_insert_with(|| reason[..end].to_owned());
            first
        });
        self.out.close(CloseReason::Shutdown); // 原因不外露，只是不再收新消息
    }

    /// 等到这边要求关闭。
    pub async fn close_requested(&self) -> String {
        let mut rx = self.close.subscribe();
        // 发送端就在 self 里，等的时候不会没。
        rx.wait_for(Option::is_some).await.ok().and_then(|r| r.clone()).unwrap_or_default()
    }

    fn finish(&self, reason: CloseReason) {
        {
            let mut s = self.source.lock().unwrap();
            let (source, last) = &mut *s;
            if let Some(f) = source.take() {
                f(last);
            }
        }
        self.slot.lock().unwrap().take();
        self.out.close(CloseReason::Shutdown);
        self.out.discard();
        self.inn.close(reason);
    }

    fn stats(&self) -> Stats {
        let mut out = {
            let s = self.source.lock().unwrap();
            let mut st = s.1;
            if let Some(f) = &s.0 {
                f(&mut st);
            }
            st
        };
        let c = &self.counters;
        out.bytes_sent += c.bytes_sent.load(Ordering::Relaxed);
        out.bytes_received += c.bytes_received.load(Ordering::Relaxed);
        out.messages_sent = c.messages_sent.load(Ordering::Relaxed);
        out.messages_received = self.inn.pushed();
        out.queued_bytes = self.out.bytes();
        out.unreliable_dropped = self.out.dropped() + self.inn.dropped() + c.oversize.load(Ordering::Relaxed);
        out
    }
}

/// 不管 `run` 是正常结束、被取消还是 panic，都把连接标成关了。
struct FinishOnDrop(Arc<Link>);

impl Drop for FinishOnDrop {
    fn drop(&mut self) {
        self.0.finish(CloseReason::Shutdown); // 已经有原因的不会被盖掉
    }
}

/// 在后台跑起来，返回给上层用的连接。`shutdown` 变成 `true` 时断开。
pub(crate) fn start(mut wire: Box<dyn Wire>, link: Arc<Link>, mut shutdown: watch::Receiver<bool>) -> Box<dyn Connection> {
    let conn = Box::new(NetConnection(link.clone()));
    wire.attach(&link);
    tokio::spawn(async move {
        let guard = FinishOnDrop(link.clone());
        let reason = tokio::select! {
            r = wire.run(link) => r,
            _ = shutdown.wait_for(|s| *s) => CloseReason::Shutdown,
        };
        guard.0.finish(reason);
    });
    conn
}

struct NetConnection(Arc<Link>);

pub(crate) fn check_size(ch: Channel, m: &Message, max_send: usize) -> Result<usize, SendError> {
    let i = ch.index().ok_or(SendError::BadChannel)?;
    let max = if ch == Channel::Unreliable { MAX_UNRELIABLE } else { max_send };
    match m {
        Message::Bytes(b) if b.len() > max => Err(SendError::TooLarge { max }),
        _ => Ok(i),
    }
}

pub(crate) fn push(q: &Queues, i: usize, m: Message) -> Result<(), SendError> {
    q.push(i, m).map_err(|e| match e {
        PushError::Full(m) => SendError::Full(m),
        PushError::Closed => SendError::Closed,
    })
}

impl Connection for NetConnection {
    fn try_send(&self, channel: Channel, message: Message) -> Result<(), SendError> {
        let i = check_size(channel, &message, self.0.max_send)?;
        push(&self.0.out, i, message)
    }

    fn try_recv(&self) -> Result<Option<(Channel, Message)>, CloseReason> {
        self.0.inn.take_any()
    }

    fn try_recv_on(&self, channel: Channel) -> Result<Option<Message>, CloseReason> {
        channel.index().map_or(Ok(None), |i| self.0.inn.take(i))
    }

    fn recv_timeout(&self, timeout: Duration) -> Result<Option<(Channel, Message)>, CloseReason> {
        self.0.inn.take_any_timeout(timeout)
    }

    fn stats(&self) -> Stats {
        self.0.stats()
    }

    fn info(&self) -> &ConnInfo {
        &self.0.info
    }

    fn close(&self, reason: &str) {
        self.0.request_close(reason);
    }

    fn closed(&self) -> Option<CloseReason> {
        self.0.inn.closed()
    }
}

impl Drop for NetConnection {
    fn drop(&mut self) {
        self.0.request_close("");
        self.0.inn.discard();
    }
}

