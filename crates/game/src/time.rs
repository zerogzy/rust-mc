//! 世界时间：每刻推进一次，画面在两刻之间插值（openspec 变更 authority-split D3）。

/// 一天 24000 刻，20 分钟；0 = 日出 6:00。
#[derive(Clone)]
pub struct Time {
    now: f64,
    /// 上一刻的时刻（插值用）。
    old: f64,
    /// 倍速（1 = 原版速度）。
    pub speed: f64,
    pub paused: bool,
    /// 等地形加载、不跑刻的时候攒了多少秒。
    rest: f64,
}

impl Time {
    pub fn new(t: f64) -> Self {
        Self { now: t, old: t, speed: 1.0, paused: false, rest: 0.0 }
    }

    pub fn now(&self) -> f64 {
        self.now
    }

    /// 画面用的时刻。
    pub fn view(&self, pt: f32) -> f64 {
        self.old + (self.now - self.old) * pt as f64
    }

    /// 直接改到 `t`，画面不从原来的时刻扫过去。
    pub fn set(&mut self, t: f64) {
        (self.now, self.old) = (t, t);
    }

    /// 走一刻。`rate` = 这一刻走多少。`sleeping` = 睡了几刻：睡够 100 刻直接到早上（`ServerLevel.tick`）；
    /// `through` = 改成照 `rate` 走到早上就停（`TimeService::sleeps_through`），时间停着走不到，仍按 100 刻。
    /// 返回睡到早上了。
    pub fn step(&mut self, rate: f64, sleeping: Option<u32>, through: bool) -> bool {
        self.old = self.now;
        let dawn = ((self.now / 24000.0).floor() + 1.0) * 24000.0;
        if !self.paused {
            self.now += rate * self.speed;
        }
        let Some(n) = sleeping else { return false };
        if if through && !self.paused { self.now >= dawn } else { n >= 100 } {
            self.now = dawn;
            return true;
        }
        false
    }

    /// 这一刻时间不走：画面也停在现在的时刻。
    pub fn hold(&mut self) {
        self.old = self.now;
    }

    /// 不跑刻的时候过了 `dt` 秒：返回该走几刻。
    pub fn wait(&mut self, dt: f64, tick: f64) -> u32 {
        self.rest += dt;
        let n = (self.rest / tick).floor();
        self.rest -= n * tick;
        n as u32
    }
}

/// 0..1，0 = 日出。
pub fn day_fraction(t: f64) -> f32 {
    (t / 24000.0).rem_euclid(1.0) as f32
}

/// 原版 DimensionType.timeOfDay：天体角（0 = 正午）。
pub fn celestial_angle(t: f64) -> f64 {
    let d = (t / 24000.0 - 0.25).rem_euclid(1.0);
    let e = 0.5 - (d * std::f64::consts::PI).cos() / 2.0;
    (d * 2.0 + e) / 3.0
}

/// 太阳方向：正午在头顶，日出在东（+X），绕 X=0 平面转（原版没有倾角）。
pub fn sun_dir(t: f64) -> [f32; 3] {
    let a = celestial_angle(t) * std::f64::consts::TAU;
    [(-a.sin()) as f32, a.cos() as f32, 0.0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_and_view() {
        let mut t = Time::new(100.0);
        t.speed = 2.0;
        assert!(!t.step(0.5, None, false));
        assert_eq!((t.now(), t.view(0.0), t.view(0.5)), (101.0, 100.0, 100.5));
        t.paused = true;
        t.step(0.5, None, false);
        assert_eq!((t.now(), t.view(0.0)), (101.0, 101.0));
        t.set(9000.0);
        assert_eq!((t.now(), t.view(0.0), t.view(1.0)), (9000.0, 9000.0, 9000.0));
    }

    #[test]
    fn sleeping_stops_at_dawn() {
        // 照原版：时间照常走，睡够 100 刻直接到
        let mut t = Time::new(15000.0);
        assert!(!t.step(1.0, Some(99), false) && t.now() == 15001.0);
        assert!(t.step(1.0, Some(100), false) && t.now() == 24000.0);
        // 走到早上的：不冲过早上
        let mut t = Time::new(23950.0);
        assert!(t.step(110.0, Some(3), true));
        assert_eq!(t.now(), 24000.0);
        // 没睡就不停
        let mut t = Time::new(23950.0);
        assert!(!t.step(110.0, None, true) && t.now() == 24060.0);
        // 停着：两种都是睡够 100 刻才直接到
        for through in [false, true] {
            let mut t = Time::new(15000.0);
            t.paused = true;
            assert!(!t.step(110.0, Some(99), through) && t.now() == 15000.0);
            assert!(t.step(110.0, Some(100), through) && t.now() == 24000.0);
        }
    }

    #[test]
    fn waiting_keeps_the_rest() {
        let mut t = Time::new(0.0);
        assert_eq!([0.03, 0.03, 0.03, 0.12].map(|dt| t.wait(dt, 0.05)), [0, 1, 0, 3]);
    }
}
