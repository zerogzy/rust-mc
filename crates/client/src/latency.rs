//! 量输入延迟和主线程每帧忙多久（render-thread design.md D9）。
//!
//! 延迟：一帧用上的最后一次鼠标事件，从到达到这一帧提交完。跑分没有真鼠标，`--test-mouse` 开一条线程
//! 每毫秒往事件循环里送一次来回的小位移，和真的鼠标事件走同一个队列。

use std::time::{Duration, Instant};
use winit::event_loop::EventLoopProxy;

/// 别的线程送进事件循环的事。
#[derive(Debug, Clone, Copy)]
pub enum Wake {
    /// 测试用的鼠标位移，和发出的时刻。
    Mouse(f64, Instant),
    /// 渲染线程取走了一包，或者停了。
    Drawn,
}

#[derive(Default)]
pub struct Meter {
    /// 还没有哪一帧用上的最后一次鼠标事件。
    last: Option<Instant>,
    /// 记过的最后一次：录制前补视角会先用上，逻辑随后才轮到，不重复记。
    counted: Option<Instant>,
    input_ms: Vec<f32>,
    busy_ms: Vec<f32>,
}

/// 写进跑分报告的。
#[derive(serde::Serialize, Clone, Copy, Debug, Default)]
pub struct Report {
    /// 鼠标事件到提交（毫秒）；没有鼠标事件时样本数是 0。
    pub input: profile::Dist,
    /// 主线程每帧忙多久（毫秒）。
    pub main_busy: profile::Dist,
}

impl Meter {
    /// 来了一次鼠标事件。
    pub fn input(&mut self, at: Instant) {
        self.last = Some(at);
    }

    /// 一帧开始：到现在为止的鼠标事件都算这一帧的，返回最后一次。
    pub fn begin(&mut self) -> Option<Instant> {
        self.last.take()
    }

    /// 一帧提交了，`used` 是它用上的最后一次鼠标事件。`record` = 正在跑分的测量阶段。
    pub fn submitted(&mut self, used: Option<Instant>, now: Instant, record: bool) {
        let Some(at) = used.filter(|at| self.counted.is_none_or(|c| *at > c)) else { return };
        self.counted = Some(at);
        if record {
            self.input_ms.push(now.saturating_duration_since(at).as_secs_f32() * 1000.0);
        }
    }

    pub fn busy(&mut self, t: Duration, record: bool) {
        if record {
            self.busy_ms.push(t.as_secs_f32() * 1000.0);
        }
    }

    pub fn report(&self) -> Report {
        Report { input: profile::Dist::of(&self.input_ms), main_busy: profile::Dist::of(&self.busy_ms) }
    }
}

/// `--test-mouse`：每毫秒一次，左右来回各一个单位，视角不会越转越偏。事件循环没了就停。
pub fn test_mouse(proxy: EventLoopProxy<Wake>) {
    std::thread::spawn(move || {
        let mut dx = 1.0;
        while proxy.send_event(Wake::Mouse(dx, Instant::now())).is_ok() {
            dx = -dx;
            std::thread::sleep(Duration::from_millis(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一帧用上的是它开始之前最后一次鼠标事件；开始以后到的算下一帧的。
    #[test]
    fn frame_uses_last_event_before_it_began() {
        let t = Instant::now();
        let ms = |n: u64| t + Duration::from_millis(n);
        let mut m = Meter::default();
        m.input(ms(1));
        m.input(ms(4));
        let used = m.begin();
        m.input(ms(6));
        m.submitted(used, ms(10), true);
        assert_eq!(m.input_ms, [6.0]);
        let used = m.begin();
        m.submitted(used, ms(20), true);
        assert_eq!(m.input_ms, [6.0, 14.0]);
    }

    /// 录制前补视角用上了比逻辑新的事件：按补的算，逻辑下一帧轮到同一次时不再记一遍。
    #[test]
    fn late_input_counts_once() {
        let t = Instant::now();
        let ms = |n: u64| t + Duration::from_millis(n);
        let mut m = Meter::default();
        m.input(ms(1));
        assert_eq!(m.begin(), Some(ms(1)));
        m.input(ms(5));
        m.submitted(Some(ms(5)), ms(7), true);
        let used = m.begin();
        m.submitted(used, ms(15), true);
        assert_eq!(m.input_ms, [2.0]);
    }

    /// 没有新鼠标事件的帧、不在测量阶段的帧不记。
    #[test]
    fn frames_without_input_are_skipped() {
        let t = Instant::now();
        let mut m = Meter::default();
        let used = m.begin();
        m.submitted(used, t, true);
        m.input(t);
        let used = m.begin();
        m.submitted(used, t, false);
        m.busy(Duration::from_millis(3), false);
        let used = m.begin();
        m.submitted(used, t, true);
        assert!(m.input_ms.is_empty() && m.busy_ms.is_empty());
        m.busy(Duration::from_millis(3), true);
        assert_eq!(m.report().main_busy.samples, 1);
    }
}
