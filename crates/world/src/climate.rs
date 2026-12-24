//! 一个地方的气温和会不会下雨（原版 Biome 的气候那几项）。下雨还是下雪、水结不结冰都看它。

pub use earth::KOPPEN;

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

    /// 柯本气候代号 → 气温。海拔按真实的 0.65 ℃ / 100 米算，scale = 一格多少米。
    pub fn koppen(code: &str, scale: f64) -> Self {
        let temp = match code {
            c if c.starts_with('A') => 0.95,
            "BWh" | "BSh" => 1.5,
            "BWk" | "BSk" => 0.6,
            "Csa" | "Cwa" | "Cfa" => 0.8,
            "Csb" | "Cwb" | "Cfb" => 0.6,
            "Csc" | "Cwc" | "Cfc" => 0.4,
            "ET" => 0.1,
            "EF" => -0.5,
            c if c.ends_with('a') || c.ends_with('b') => 0.35,
            c if c.starts_with('D') => 0.2,
            _ => 0.8,
        };
        // 0.65 个气温单位 ≈ 20 ℃
        Self { temp, rain: !code.starts_with("BW"), lapse: (0.0065 * 0.65 / 20.0 * scale) as f32, from: crate::terrain_gen::SURFACE + 17 }
    }

    pub fn at(&self, y: i32) -> f32 {
        self.temp - (y - self.from).max(0) as f32 * self.lapse
    }

    /// 这个高度冷到下雪、结冰。
    pub fn cold(&self, y: i32) -> bool {
        self.at(y) < SNOW_BELOW
    }
}

/// 柯本气候 → 原版草色图用的 (气温, 降水)。
pub fn vegetation(code: &str) -> (f32, f32) {
    match code {
        "" => (0.8, 0.4),
        "Af" | "Am" => (0.95, 0.9),
        "Aw" => (0.95, 0.55),
        "BWh" | "BWk" => (2.0, 0.0),
        "BSh" => (2.0, 0.1),
        "BSk" => (0.9, 0.15),
        "Csa" => (0.8, 0.25),
        "Csb" | "Csc" => (0.7, 0.35),
        "Cwa" => (0.85, 0.7),
        "Cwb" | "Cwc" => (0.65, 0.6),
        "Cfa" => (0.8, 0.7),
        "Cfb" => (0.7, 0.8),
        "Cfc" => (0.4, 0.7),
        "ET" => (0.2, 0.3),
        "EF" => (0.0, 0.5),
        c if c.starts_with("Ds") => (0.5, 0.3),
        c if c.ends_with('a') => (0.6, 0.6),
        c if c.ends_with('b') => (0.45, 0.7),
        c if c.ends_with('c') => (0.25, 0.8),
        _ => (0.1, 0.6),
    }
}

/// 内陆河湖的颜色（sRGB 0..255）；None = 平常的水色。
pub fn water(code: u8) -> Option<[f32; 3]> {
    let c = earth::KOPPEN.get(code as usize)?;
    match c.as_bytes().first()? {
        b'A' => Some([0x45, 0xad, 0xf2].map(|v: u8| v as f32)),
        b'E' => Some([0x39, 0x38, 0xc9].map(|v: u8| v as f32)),
        b'D' if c.ends_with(['c', 'd']) => Some([0x3d, 0x57, 0xd6].map(|v: u8| v as f32)),
        _ => None,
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
