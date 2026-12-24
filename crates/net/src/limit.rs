//! 限速：令牌桶，允许欠账。先等到不欠，再放一条过去、记账。

use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) struct Bucket {
    rate: f64,
    burst: f64,
    state: Mutex<(f64, Instant)>,
}

impl Bucket {
    pub fn new(rate: Option<u64>) -> Option<Bucket> {
        let rate = rate?.max(1) as f64;
        let burst = (rate / 10.0).max(4096.0);
        Some(Bucket { rate, burst, state: Mutex::new((burst, Instant::now())) })
    }

    /// 还要等多久才不欠。
    fn debt(&self, now: Instant) -> Duration {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let dt = now.saturating_duration_since(s.1).as_secs_f64();
        *s = ((s.0 + dt * self.rate).min(self.burst), now);
        // 封顶：速率设得极小时别算出 Duration 装不下的数。
        Duration::from_secs_f64((-s.0 / self.rate).clamp(0.0, 3600.0))
    }

    pub fn charge(&self, bytes: usize) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).0 -= bytes as f64;
    }

    pub fn in_debt(&self) -> bool {
        !self.debt(Instant::now()).is_zero()
    }
}

/// 等到不欠为止；没设限速时马上返回。
pub(crate) async fn ready(b: &Option<Bucket>) {
    let Some(b) = b else { return };
    loop {
        let d = b.debt(Instant::now());
        if d.is_zero() {
            return;
        }
        tokio::time::sleep(d.max(Duration::from_millis(1))).await;
    }
}

pub(crate) fn charge(b: &Option<Bucket>, bytes: usize) {
    if let Some(b) = b {
        b.charge(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debt_grows_and_is_paid_off() {
        let b = Bucket::new(Some(100_000)).unwrap();
        let t = Instant::now();
        assert!(b.debt(t).is_zero());
        b.charge(110_000); // 突发 10000，欠 100000，要还 1 秒
        let d = b.debt(t).as_secs_f64();
        assert!((0.9..=1.01).contains(&d), "{d}");
        assert!(b.debt(t + Duration::from_millis(1100)).is_zero());
        b.charge(20_000); // 攒的不超过突发量
        assert!(!b.debt(t + Duration::from_millis(1100)).is_zero());
        assert!(Bucket::new(None).is_none());
    }
}
