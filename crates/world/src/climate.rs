//! 一个地方的气温和会不会下雨（原版 Biome 的气候那几项）。下雨还是下雪、水结不结冰都看它。

/// 低于这个就下雪、结冰（Biome.coldEnoughToSnow）。
const SNOW_BELOW: f32 = 0.15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climate {
    /// 原版的气温单位：0.15 = 0 ℃ 上下，平原 0.8。
    pub temp: f32,
    /// 会不会下雨下雪（沙漠不下）。
    pub rain: bool,
    /// 高过 `from` 以后每高一格冷多少。
    pub lapse: f32,
    pub from: i32,
}

impl Climate {
    /// 原版平原。
    pub const PLAINS: Climate = Climate { temp: 0.8, rain: true, lapse: 0.05 / 40.0, from: 80 };

    pub fn at(&self, y: i32) -> f32 {
        self.temp - (y - self.from).max(0) as f32 * self.lapse
    }

    /// 这个高度冷到下雪、结冰。
    pub fn cold(&self, y: i32) -> bool {
        self.at(y) < SNOW_BELOW
    }
}

/// 引擎拿来代替群系的五个气候带，和 `sim::mob::kind::locals` 的分法一样（design.md D11）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    /// 气温低于 0.15。
    Cold,
    /// 不下雨。
    Dry,
    /// 气温低于 0.45。
    Cool,
    /// 气温低于 0.9。
    Temperate,
    Hot,
}

impl Band {
    pub const ALL: [Band; 5] = [Band::Cold, Band::Dry, Band::Cool, Band::Temperate, Band::Hot];

    /// 这种气候在高度 `y` 属于哪个带。
    pub fn of(c: &Climate, y: i32) -> Band {
        let t = c.at(y);
        if t < 0.15 {
            Band::Cold
        } else if !c.rain {
            Band::Dry
        } else if t < 0.45 {
            Band::Cool
        } else if t < 0.9 {
            Band::Temperate
        } else {
            Band::Hot
        }
    }

    /// 这个带带的群系标签（规格 `entity-types`「自然生成的登记」）。
    pub fn tags(self) -> &'static [&'static str] {
        match self {
            Band::Cold => &["c:is_snowy", "c:is_cold", "c:is_overworld"],
            _ => &["c:is_overworld"],
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}
