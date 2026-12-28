//! 性能测量：Tracy 区段（`tracy` feature 打开时才生效）+ 帧时间统计与基准报告。

use serde::Serialize;

#[cfg(feature = "tracy")]
pub use tracy_client;

/// 启动 Tracy 客户端。没开 `tracy` feature 时什么都不做。
pub fn init() {
    #[cfg(feature = "tracy")]
    {
        tracy_client::Client::start();
    }
}

/// 标记一帧结束（Tracy 用它分帧）。
#[inline]
pub fn frame_mark() {
    #[cfg(feature = "tracy")]
    if let Some(c) = tracy_client::Client::running() {
        c.frame_mark();
    }
}

/// 给当前作用域计时：`profile::zone!("mesh");`
#[cfg(feature = "tracy")]
#[macro_export]
macro_rules! zone {
    ($name:literal) => {
        let _profile_zone = $crate::tracy_client::span!($name);
    };
}

#[cfg(not(feature = "tracy"))]
#[macro_export]
macro_rules! zone {
    ($name:literal) => {};
}

/// 一件事分成几段，各段花了多久，按做的先后。用 [`lap!`] 记。
#[derive(Default)]
pub struct Laps(Vec<(&'static str, u64)>);

impl Laps {
    /// 重新开始记，留着原来的内存。
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn push(&mut self, name: &'static str, spent: std::time::Duration) {
        self.0.push((name, spent.as_nanos() as u64));
    }

    /// 从 `since` 到现在算一段，`since` 挪到现在：一串事一件接一件地记。
    pub fn split(&mut self, name: &'static str, since: &mut std::time::Instant) {
        let now = std::time::Instant::now();
        self.push(name, now - *since);
        *since = now;
    }

    /// (哪一段, 多少纳秒)。
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, u64)> + '_ {
        self.0.iter().copied()
    }
}

/// 做一段并记进 [`Laps`]，同时是一个 Tracy 区段：`profile::lap!(laps, "random ticks", world.random_ticks())`。
#[macro_export]
macro_rules! lap {
    ($laps:expr, $name:literal, $work:expr) => {{
        $crate::zone!($name);
        let start = ::std::time::Instant::now();
        let out = $work;
        $laps.push($name, start.elapsed());
        out
    }};
}

/// 收集每帧耗时，最后算出分位数。
#[derive(Default)]
pub struct FrameStats {
    cpu_ms: Vec<f32>,
    gpu_ms: Vec<f32>,
}

impl FrameStats {
    pub fn with_capacity(n: usize) -> Self {
        Self { cpu_ms: Vec::with_capacity(n), gpu_ms: Vec::with_capacity(n) }
    }

    pub fn push_frame(&mut self, ms: f32) {
        self.cpu_ms.push(ms);
    }

    pub fn push_gpu(&mut self, ms: f32) {
        self.gpu_ms.push(ms);
    }

    pub fn frames(&self) -> usize {
        self.cpu_ms.len()
    }

    pub fn clear(&mut self) {
        self.cpu_ms.clear();
        self.gpu_ms.clear();
    }

    pub fn summary(&self) -> Summary {
        Summary { frame: Dist::of(&self.cpu_ms), gpu: Dist::of(&self.gpu_ms), fps: Fps::of(&self.cpu_ms) }
    }
}

#[derive(Serialize, Clone, Copy, Debug, Default)]
pub struct Dist {
    pub samples: usize,
    pub avg: f32,
    pub p50: f32,
    pub p99: f32,
    pub p999: f32,
    pub max: f32,
}

impl Dist {
    pub fn of(v: &[f32]) -> Self {
        if v.is_empty() {
            return Self::default();
        }
        let mut s = v.to_vec();
        s.sort_by(f32::total_cmp);
        let at = |q: f64| s[((s.len() - 1) as f64 * q).round() as usize];
        Self {
            samples: s.len(),
            avg: s.iter().sum::<f32>() / s.len() as f32,
            p50: at(0.5),
            p99: at(0.99),
            p999: at(0.999),
            max: *s.last().unwrap(),
        }
    }
}

#[derive(Serialize, Clone, Copy, Debug, Default)]
pub struct Fps {
    pub avg: f32,
    /// 最慢 1% 帧的平均帧时间换算出的帧率。
    pub low_1pct: f32,
    /// 最慢 0.1% 帧。
    pub low_01pct: f32,
    /// 超过中位数 2 倍的帧数（卡顿尖刺）。
    pub spikes: usize,
}

impl Fps {
    pub fn of(v: &[f32]) -> Self {
        if v.is_empty() {
            return Self::default();
        }
        let mut s = v.to_vec();
        s.sort_by(|a, b| b.total_cmp(a));
        let worst = |frac: f64| {
            let n = ((s.len() as f64 * frac).ceil() as usize).max(1);
            1000.0 / (s[..n].iter().sum::<f32>() / n as f32)
        };
        let median = s[s.len() / 2];
        Self {
            avg: 1000.0 / (s.iter().sum::<f32>() / s.len() as f32),
            low_1pct: worst(0.01),
            low_01pct: worst(0.001),
            spikes: s.iter().filter(|&&x| x > median * 2.0).count(),
        }
    }
}

#[derive(Serialize, Clone, Copy, Debug, Default)]
pub struct Summary {
    pub frame: Dist,
    pub gpu: Dist,
    pub fps: Fps,
}

impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "帧数 {}  平均 {:.0} fps  1%低 {:.0} fps  0.1%低 {:.0} fps  尖刺 {}",
            self.frame.samples, self.fps.avg, self.fps.low_1pct, self.fps.low_01pct, self.fps.spikes
        )?;
        writeln!(
            f,
            "CPU 帧时间 ms: 平均 {:.3}  p50 {:.3}  p99 {:.3}  p99.9 {:.3}  最大 {:.3}",
            self.frame.avg, self.frame.p50, self.frame.p99, self.frame.p999, self.frame.max
        )?;
        write!(
            f,
            "GPU 时间 ms:   平均 {:.3}  p50 {:.3}  p99 {:.3}  p99.9 {:.3}  最大 {:.3}",
            self.gpu.avg, self.gpu.p50, self.gpu.p99, self.gpu.p999, self.gpu.max
        )
    }
}

/// 把任意可序列化的报告写成 JSON 文件（目录不存在会自动创建）。
pub fn write_report<T: Serialize>(path: &std::path::Path, report: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(report).map_err(std::io::Error::other)?;
    std::fs::write(path, json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn 各段按先后记下来_返回那一段的结果() {
        let mut laps = Laps::default();
        let wait = Duration::from_millis(2);
        let n = lap!(laps, "slow", {
            std::thread::sleep(wait);
            7
        });
        lap!(laps, "nothing", ());
        assert_eq!(n, 7);
        let got: Vec<_> = laps.iter().collect();
        assert_eq!(got.iter().map(|x| x.0).collect::<Vec<_>>(), ["slow", "nothing"]);
        assert!(got[0].1 >= wait.as_nanos() as u64, "{got:?}");
        laps.clear();
        assert_eq!(laps.iter().count(), 0);
    }
}
