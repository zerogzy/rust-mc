//! 柯本气候代号 → 气温、草木颜色、水色。

pub use earth::KOPPEN;
use modapi::generator::Climate;

/// 柯本气候代号 → 气温。海拔按真实的 0.65 ℃ / 100 米算，scale = 一格多少米。
pub fn climate(code: &str, scale: f64) -> Climate {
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
    Climate { temp, rain: !code.starts_with("BW"), lapse: (0.0065 * 0.65 / 20.0 * scale) as f32, from: Climate::PLAINS.from }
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
    let c = KOPPEN.get(code as usize)?;
    match c.as_bytes().first()? {
        b'A' => Some([0x45, 0xad, 0xf2].map(|v: u8| v as f32)),
        b'E' => Some([0x39, 0x38, 0xc9].map(|v: u8| v as f32)),
        b'D' if c.ends_with(['c', 'd']) => Some([0x3d, 0x57, 0xd6].map(|v: u8| v as f32)),
        _ => None,
    }
}
