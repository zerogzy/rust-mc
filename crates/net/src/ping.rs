//! 往返时间（最近 10 秒里最小的样本）和空闲超时。QUIC 和 WebSocket 共用。
//!
//! 单次的样本里混着排队和等重传的时间，丢包时能差出几倍；最小的那个最接近线路本身（design.md D13）。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub(crate) const PING_EVERY: Duration = Duration::from_millis(500);
/// 和 BBR 估线路往返时间用的窗口一样长。
const WINDOW: Duration = Duration::from_secs(10);
/// 这么近的两个样本只留小的，免得样本多时队列很长。
const MERGE: Duration = Duration::from_millis(500);

/// 一段时间里的最小值。队列里时刻和大小都递增，最前面的就是最小的。
#[derive(Clone, Default)]
pub(crate) struct Rtt(VecDeque<(Instant, Duration)>);

impl Rtt {
    pub fn sample(&mut self, now: Instant, rtt: Duration) {
        while self.0.back().is_some_and(|(_, d)| *d >= rtt) {
            self.0.pop_back();
        }
        if self.0.back().is_none_or(|(t, _)| now.saturating_duration_since(*t) > MERGE) {
            self.0.push_back((now, rtt));
        }
        while self.0.len() > 1 && now.saturating_duration_since(self.0[0].0) > WINDOW {
            self.0.pop_front();
        }
    }

    pub fn get(&self) -> Option<Duration> {
        self.0.front().map(|(_, d)| *d)
    }
}

/// 多久没听到对方。两端都定时发保活，安静超过空闲时限就是断了。
///
/// QUIC 也用它：协议规定空闲时限不能短于 3 倍探测超时，往返时间估大时会拖很久才报。
pub(crate) struct Silence {
    limit: Duration,
    /// 收到的包数，变了就是听到了。
    heard: u64,
    since: Instant,
    checked: Instant,
}

impl Silence {
    pub fn new(idle_timeout: Duration, now: Instant) -> Silence {
        Silence { limit: idle_timeout.max(Duration::from_millis(100)), heard: 0, since: now, checked: now }
    }

    /// 隔多久查一次。
    pub fn tick(&self) -> tokio::time::Interval {
        let mut t = tokio::time::interval(self.limit / 8);
        t.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        t
    }

    pub fn is_dead(&mut self, heard: u64, now: Instant) -> bool {
        // 这次查得太晚，说明是自己这边停过（电脑睡眠、线程没轮上），到了的包可能还没处理，重新计时。
        let stalled = now.saturating_duration_since(self.checked) > self.limit / 2;
        self.checked = now;
        if heard != self.heard || stalled {
            (self.heard, self.since) = (heard, now);
        }
        now.saturating_duration_since(self.since) > self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn least_of_recent() {
        let ms = Duration::from_millis;
        let t = Instant::now();
        let mut r = Rtt::default();
        assert_eq!(r.get(), None);
        for (at, x) in [(0, 80), (100, 900), (700, 81), (1400, 5000)] {
            r.sample(t + ms(at), ms(x));
        }
        assert_eq!(r.get(), Some(ms(80)));
        r.sample(t + ms(10_050), ms(300));
        assert_eq!(r.get(), Some(ms(81)), "最小的过期了，轮到第二小的");
        r.sample(t + ms(60_000), ms(300));
        assert_eq!(r.get(), Some(ms(300)), "线路变慢了，旧的让位");
        r.sample(t + ms(60_001), ms(20));
        assert_eq!(r.get(), Some(ms(20)));
        for i in 0..100_000 {
            r.sample(t + ms(70_000 + i), ms(100 + i));
        }
        assert!(r.0.len() < 30, "样本再多，队列也不长：{}", r.0.len());
    }

    #[test]
    fn silence() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut s = Silence::new(Duration::from_secs(1), t);
        assert!((1..=10).all(|i| !s.is_dead(1, at(i * 100))));
        assert!(!s.is_dead(1, at(1100)));
        assert!(s.is_dead(1, at(1200)), "第 100 毫秒听到过，之后安静了 1 秒多");
        assert!(!s.is_dead(2, at(1300)), "又听到了");
        assert!(!s.is_dead(2, at(9000)), "自己停过，重新计时");
        assert!(!s.is_dead(2, at(9400)));
        assert!(!s.is_dead(2, at(9800)));
        assert!(s.is_dead(2, at(10100)));
    }
}
