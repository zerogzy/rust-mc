//! 设置，存在 `config/diorama.json`（以前在 `options.json` 的 `map` 里）。

use modapi::warn;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "diorama.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub minimap: bool,
    /// 边长（GUI 像素）。
    pub size: u32,
    /// 一格多少 GUI 像素 = 2^zoom。
    pub zoom: i32,
    /// 小地图下面写坐标。
    pub coords: bool,
    /// 0 没有 1 经典 2 像素。
    pub frame: u8,
    /// 世界里显示路标。
    pub pins: bool,
    /// 大地图上写地名。
    pub places: bool,
    /// 死亡时自动加路标。
    pub deaths: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { minimap: true, size: 100, zoom: 0, coords: true, frame: 1, pins: true, places: true, deaths: true }
    }
}

impl Config {
    pub const SIZES: [(u32, &'static str); 4] = [(70, "小"), (100, "中"), (130, "大"), (160, "特大")];
    pub const ZOOMS: std::ops::RangeInclusive<i32> = -6..=2;

    pub fn zoom_by(&mut self, d: i32) {
        self.zoom = (self.zoom + d).clamp(*Self::ZOOMS.start(), *Self::ZOOMS.end());
    }

    /// 没有文件是默认的；读不懂的改名留着，用默认的。
    pub fn load(dir: &Path) -> Self {
        let f = dir.join(FILE);
        let Ok(b) = std::fs::read(&f) else { return Self::default() };
        serde_json::from_slice(&b).unwrap_or_else(|e| {
            warn(format!("地图的设置 {FILE} 读不懂（{e}），用默认的，原文件改名为 {FILE}.damaged"));
            let _ = std::fs::rename(&f, f.with_extension("json.damaged"));
            Self::default()
        })
    }

    pub fn save(&self, dir: &Path) {
        let f = dir.join(FILE);
        let r = serde_json::to_vec_pretty(self).map_err(std::io::Error::other).and_then(|b| std::fs::create_dir_all(dir).and_then(|()| std::fs::write(f, b)));
        if let Err(e) = r {
            warn(format!("地图的设置没存上：{e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_damaged() {
        let dir = std::env::temp_dir().join(format!("rmc-test-{}-diorama", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Config::load(&dir), Config::default());
        let mut c = Config { size: 130, ..Default::default() };
        c.zoom_by(9);
        assert_eq!(c.zoom, 2);
        c.save(&dir);
        assert_eq!(Config::load(&dir), c);
        std::fs::write(dir.join(FILE), "{").unwrap();
        assert_eq!(Config::load(&dir), Config::default());
        assert!(dir.join("diorama.json.damaged").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
