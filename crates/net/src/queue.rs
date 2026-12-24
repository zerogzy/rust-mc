//! 游戏线程和网络线程之间的队列：每条通道一个，按字节限量。锁里只做进出队。

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::config::Limits;
use crate::conn::CloseReason;
use crate::message::{Channel, Message};

/// 每条消息另算这么多，免得大量空消息绕过上限。
const OVERHEAD: usize = 64;
const COUNT: usize = Channel::COUNT;
const UNRELIABLE: usize = Channel::UNRELIABLE_INDEX;

pub(crate) enum PushError {
    Full(Message),
    Closed,
}

#[derive(Default)]
struct Chan {
    items: VecDeque<(Message, usize)>,
    bytes: usize,
}

#[derive(Default)]
struct State {
    chans: [Chan; COUNT],
    /// 下一次 `pop_any` 从哪条通道看起。
    turn: usize,
    dropped: u64,
    pushed: u64,
    /// 不再收新消息；剩下的照样能取。
    closed: Option<CloseReason>,
    /// 没有人会来取了，放进来的直接扔。
    discard: bool,
}

pub(crate) struct Queues {
    state: Mutex<State>,
    readable: Condvar,
    /// 有新消息，或者关了。只许一个任务等。
    pub any: Notify,
    /// 同上，按通道分。每条通道只许一个任务等。
    items: [Notify; COUNT],
    space: [Notify; COUNT],
    reliable_cap: usize,
    unreliable_cap: usize,
}

impl Queues {
    pub fn new(reliable_cap: usize, unreliable_cap: usize) -> Queues {
        Queues {
            state: Mutex::default(),
            readable: Condvar::new(),
            any: Notify::new(),
            items: std::array::from_fn(|_| Notify::new()),
            space: std::array::from_fn(|_| Notify::new()),
            reliable_cap,
            unreliable_cap,
        }
    }

    pub fn incoming(l: &Limits) -> Queues {
        Queues::new(l.recv_queue, l.unreliable_queue)
    }

    pub fn outgoing(l: &Limits) -> Queues {
        Queues::new(l.send_queue, l.unreliable_queue)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn push(&self, ch: usize, message: Message) -> Result<(), PushError> {
        let cost = message.size() + OVERHEAD;
        let mut s = self.lock();
        if s.discard {
            return Ok(());
        }
        if s.closed.is_some() {
            return Err(PushError::Closed);
        }
        let mut dropped = 0;
        let c = &mut s.chans[ch];
        if ch == UNRELIABLE {
            while c.bytes + cost > self.unreliable_cap
                && let Some((_, n)) = c.items.pop_front()
            {
                c.bytes -= n;
                dropped += 1;
            }
        } else if !c.items.is_empty() && c.bytes + cost > self.reliable_cap {
            return Err(PushError::Full(message));
        }
        c.items.push_back((message, cost));
        c.bytes += cost;
        s.dropped += dropped;
        s.pushed += 1;
        drop(s);
        self.readable.notify_one();
        self.items[ch].notify_one();
        self.any.notify_one();
        Ok(())
    }

    /// 等到有地方再放。返回 `false` 表示队列关了。
    pub async fn push_wait(&self, ch: usize, mut message: Message) -> bool {
        loop {
            match self.push(ch, message) {
                Ok(()) => return true,
                Err(PushError::Closed) => return false,
                Err(PushError::Full(m)) => message = m,
            }
            self.space[ch].notified().await;
        }
    }

    fn pop_locked(&self, s: &mut State, ch: usize) -> Option<Message> {
        let c = &mut s.chans[ch];
        let (m, n) = c.items.pop_front()?;
        c.bytes -= n;
        self.space[ch].notify_one();
        Some(m)
    }

    pub fn pop(&self, ch: usize) -> Option<Message> {
        self.pop_locked(&mut self.lock(), ch)
    }

    fn pop_any_locked(&self, s: &mut State) -> Option<(usize, Message)> {
        for i in 0..COUNT {
            let ch = (s.turn + i) % COUNT;
            if let Some(m) = self.pop_locked(s, ch) {
                s.turn = (ch + 1) % COUNT;
                return Some((ch, m));
            }
        }
        None
    }

    /// 给上层用：取完了才报关闭。
    pub fn take(&self, ch: usize) -> Result<Option<Message>, CloseReason> {
        let mut s = self.lock();
        match self.pop_locked(&mut s, ch) {
            Some(m) => Ok(Some(m)),
            None => s.closed.clone().map_or(Ok(None), Err),
        }
    }

    pub fn take_any(&self) -> Result<Option<(Channel, Message)>, CloseReason> {
        let mut s = self.lock();
        match self.pop_any_locked(&mut s) {
            Some((ch, m)) => Ok(Some((Channel::from_index(ch), m))),
            None => s.closed.clone().map_or(Ok(None), Err),
        }
    }

    pub fn take_any_timeout(&self, timeout: Duration) -> Result<Option<(Channel, Message)>, CloseReason> {
        let end = Instant::now() + timeout;
        let mut s = self.lock();
        loop {
            if let Some((ch, m)) = self.pop_any_locked(&mut s) {
                return Ok(Some((Channel::from_index(ch), m)));
            }
            if let Some(r) = &s.closed {
                return Err(r.clone());
            }
            let now = Instant::now();
            if now >= end {
                return Ok(None);
            }
            s = self.readable.wait_timeout(s, end - now).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// 等下一条；关了而且取完了返回 `None`。
    pub async fn pop_wait(&self, ch: usize) -> Option<Message> {
        loop {
            {
                let mut s = self.lock();
                if let Some(m) = self.pop_locked(&mut s, ch) {
                    return Some(m);
                }
                if s.closed.is_some() {
                    return None;
                }
            }
            self.items[ch].notified().await;
        }
    }

    pub fn has(&self, ch: usize) -> bool {
        !self.lock().chans[ch].items.is_empty()
    }

    /// 不再收新消息。第一次给的原因算数。
    pub fn close(&self, reason: CloseReason) {
        self.lock().closed.get_or_insert(reason);
        self.wake_all();
    }

    /// 没有人来取了：清空，以后放进来的直接扔。
    pub fn discard(&self) {
        let old = {
            let mut s = self.lock();
            s.discard = true;
            std::mem::take(&mut s.chans)
        };
        drop(old); // 消息的析构不在锁里跑
        self.wake_all();
    }

    fn wake_all(&self) {
        self.readable.notify_all();
        self.any.notify_one();
        self.items.iter().chain(&self.space).for_each(Notify::notify_one);
    }

    pub fn closed(&self) -> Option<CloseReason> {
        self.lock().closed.clone()
    }

    pub fn is_closed(&self) -> bool {
        self.lock().closed.is_some()
    }

    pub fn bytes(&self) -> usize {
        self.lock().chans.iter().map(|c| c.bytes).sum()
    }

    pub fn dropped(&self) -> u64 {
        self.lock().dropped
    }

    pub fn pushed(&self) -> u64 {
        self.lock().pushed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(n: usize) -> Message {
        vec![0; n].into()
    }

    #[test]
    fn reliable_is_bounded_but_takes_one_oversized() {
        let q = Queues::new(1000, 1000);
        assert!(q.push(0, msg(5000)).is_ok(), "空队列总能放一条");
        assert!(matches!(q.push(0, msg(1)), Err(PushError::Full(m)) if m.size() == 1));
        assert!(q.push(1, msg(1)).is_ok(), "通道各算各的");
        q.pop(0).unwrap();
        assert!(q.push(0, msg(1)).is_ok());
    }

    #[test]
    fn empty_messages_count() {
        let q = Queues::new(1000, 1000);
        let n = (0..1000).take_while(|_| q.push(0, msg(0)).is_ok()).count();
        assert!(n <= 1000 / OVERHEAD + 1, "{n}");
    }

    #[test]
    fn unreliable_keeps_newest() {
        let q = Queues::new(1000, 3 * (4 + OVERHEAD));
        for i in 0..10u32 {
            assert!(q.push(UNRELIABLE, i.to_le_bytes().to_vec().into()).is_ok());
        }
        let got: Vec<u8> = std::iter::from_fn(|| q.pop(UNRELIABLE)).map(|m| m.into_bytes()[0]).collect();
        assert_eq!(got, [7, 8, 9]);
        assert_eq!(q.dropped(), 7);
        assert_eq!(q.bytes(), 0);
    }

    #[test]
    fn close_gives_the_rest_first() {
        let q = Queues::new(1000, 1000);
        q.push(3, msg(1)).ok().unwrap();
        q.close(CloseReason::TimedOut);
        q.close(CloseReason::Shutdown);
        assert!(matches!(q.push(3, msg(1)), Err(PushError::Closed)));
        assert!(matches!(q.take_any(), Ok(Some((Channel::Reliable(3), _)))));
        assert_eq!(q.take_any().unwrap_err(), CloseReason::TimedOut);
    }

    #[test]
    fn channels_take_turns() {
        let q = Queues::new(100_000, 1000);
        for _ in 0..3 {
            q.push(0, msg(1)).ok().unwrap();
            q.push(5, msg(1)).ok().unwrap();
        }
        let got: Vec<_> = (0..6).map(|_| q.take_any().unwrap().unwrap().0).collect();
        let (a, b) = (Channel::Reliable(0), Channel::Reliable(5));
        assert_eq!(got, [a, b, a, b, a, b]);
    }
}
