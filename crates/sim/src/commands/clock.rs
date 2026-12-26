//! 世界的钟（openspec 变更 commands-scoreboard design.md D7），照原版 26.3 `world/clock/ServerClockManager`。
//! 主世界的钟就是引擎的时刻，这里只记它停没停、走多快；末地的钟整个在这里。

use serde::{Deserialize, Serialize};

pub const OVERWORLD: &str = "minecraft:overworld";
pub const THE_END: &str = "minecraft:the_end";

/// 一个钟（`ServerClockInstance`）。主世界的 `ticks`、`partial` 不用。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clock {
    pub ticks: i64,
    pub partial: f32,
    pub rate: f32,
    pub paused: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Self { ticks: 0, partial: 0.0, rate: 1.0, paused: false }
    }
}

impl Clock {
    pub fn tick(&mut self) {
        if !self.paused {
            self.partial += self.rate;
            let full = self.partial.floor();
            self.partial -= full;
            self.ticks += full as i64;
        }
    }

    /// 一刻走多少（`ClockNetworkState.rate`）。
    pub fn speed(&self) -> f64 {
        if self.paused { 0.0 } else { self.rate as f64 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clocks {
    pub overworld: Clock,
    pub the_end: Clock,
}
