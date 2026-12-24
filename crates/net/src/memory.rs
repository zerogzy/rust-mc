//! 内存通道：两组队列对接，消息原样递过去，不编码、不经过后台线程。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::config::Limits;
use crate::conn::{CloseReason, ConnInfo, Connection, SendError, Stats};
use crate::link::{Slot, check_size, push};
use crate::message::{Channel, Message};
use crate::queue::Queues;

struct MemoryConnection {
    info: ConnInfo,
    tx: Arc<Queues>,
    rx: Arc<Queues>,
    max_send: usize,
    sent: AtomicU64,
    /// 两头共用，谁先关谁还。
    slot: Arc<Mutex<Option<Slot>>>,
}

/// 一对连好的连接。`a_info` 是 a 看到的对端。
pub(crate) fn pair(
    a: (ConnInfo, &Limits),
    b: (ConnInfo, &Limits),
    slot: Slot,
) -> (Box<dyn Connection>, Box<dyn Connection>) {
    let slot = Arc::new(Mutex::new(Some(slot)));
    let max_send = a.1.max_message.min(b.1.max_message);
    let (to_a, to_b) = (Arc::new(Queues::incoming(a.1)), Arc::new(Queues::incoming(b.1)));
    let make = |info, tx: &Arc<Queues>, rx: &Arc<Queues>| {
        Box::new(MemoryConnection {
            info,
            tx: tx.clone(),
            rx: rx.clone(),
            max_send,
            sent: AtomicU64::new(0),
            slot: slot.clone(),
        })
    };
    (make(a.0, &to_b, &to_a), make(b.0, &to_a, &to_b))
}

impl Connection for MemoryConnection {
    fn try_send(&self, channel: Channel, message: Message) -> Result<(), SendError> {
        let i = check_size(channel, &message, self.max_send)?;
        push(&self.tx, i, message)?;
        self.sent.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn try_recv(&self) -> Result<Option<(Channel, Message)>, CloseReason> {
        self.rx.take_any()
    }

    fn try_recv_on(&self, channel: Channel) -> Result<Option<Message>, CloseReason> {
        channel.index().map_or(Ok(None), |i| self.rx.take(i))
    }

    fn recv_timeout(&self, timeout: Duration) -> Result<Option<(Channel, Message)>, CloseReason> {
        self.rx.take_any_timeout(timeout)
    }

    fn stats(&self) -> Stats {
        Stats {
            messages_sent: self.sent.load(Ordering::Relaxed),
            messages_received: self.rx.pushed(),
            queued_bytes: self.tx.bytes(),
            unreliable_dropped: self.tx.dropped(),
            ..Stats::default()
        }
    }

    fn info(&self) -> &ConnInfo {
        &self.info
    }

    fn close(&self, reason: &str) {
        self.tx.close(CloseReason::Remote(reason.to_owned()));
        self.rx.close(CloseReason::Local(reason.to_owned()));
        self.slot.lock().unwrap().take();
    }

    fn closed(&self) -> Option<CloseReason> {
        self.rx.closed()
    }
}

impl Drop for MemoryConnection {
    fn drop(&mut self) {
        self.close("");
        self.rx.discard();
    }
}
