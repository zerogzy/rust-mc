//! 地图的数据来源：墨卡托投影的世界边界、打包好的底图、Natural Earth 的地名（公有领域）。

use earth::{Earth, Params};
use modapi::client::map_source::{MapSource, Place, PlaceKind};
use modapi::serde_json::Value;
use std::sync::{Arc, LazyLock};

/// 赤道一圈多少米。
const AROUND: f64 = 40_075_016.7;
/// 底图有几级（最后一级 64×64 块）。
const LEVELS: i32 = 7;

/// 打包的世界图（mods/real_earth/tools/打包.py）：先是各块的起点，再是每块一张 webp。
static PACK: &[u8] = include_bytes!("../data/map/world.bin");

static PLACES: LazyLock<Vec<Place>> = LazyLock::new(|| {
    let mut v: Vec<Place> = include_str!("../data/map/places.tsv").lines().filter_map(place).collect();
    v.sort_by(|a, b| a.rank.total_cmp(&b.rank));
    v
});

/// 一行：种类、纬度、经度、级别、中文名、英文名。
fn place(line: &str) -> Option<Place> {
    let f: Vec<&str> = line.split('\t').collect();
    let kind = match *f.first()?.as_bytes().first()? {
        b'A' => PlaceKind::Metropolis,
        b'C' => PlaceKind::City,
        b'O' => PlaceKind::Ocean,
        b'B' => PlaceKind::Bay,
        b'M' => PlaceKind::Range,
        b'D' => PlaceKind::Plain,
        b'I' => PlaceKind::Island,
        b'K' => PlaceKind::Continent,
        _ => PlaceKind::Peak,
    };
    Some(Place::new(kind, f.get(1)?.parse().ok()?, f.get(2)?.parse().ok()?, f.get(3)?.parse().ok()?, f.get(4)?, f.get(5)?))
}

/// 只用来换算坐标，不下载数据。
struct Mercator(Earth);

/// 用生成器的设置造。
pub fn create(settings: &Value) -> Arc<dyn MapSource> {
    let f = |k: &str, or: f64| settings[k].as_f64().unwrap_or(or);
    let (_, lat, lon) = earth::PLACES[0];
    Arc::new(Mercator(Earth::new(Params { lat: f("lat", lat), lon: f("lon", lon), scale: f("scale", crate::places::SCALE) })))
}

impl MapSource for Mercator {
    fn edges(&self) -> [f64; 4] {
        self.0.edges()
    }

    fn meters(&self) -> f64 {
        self.0.p.scale
    }

    fn ground_meters(&self, x: f64, z: f64) -> f64 {
        let e = self.edges();
        AROUND * self.lat_lon(x, z).0.to_radians().cos() / (e[2] - e[0])
    }

    fn lat_lon(&self, x: f64, z: f64) -> (f64, f64) {
        let (lon, lat) = self.0.lonlat(x, z);
        (lat, lon)
    }

    fn block_of(&self, lat: f64, lon: f64) -> (f64, f64) {
        self.0.block_of(lat, lon)
    }

    fn base_levels(&self) -> i32 {
        LEVELS
    }

    fn base_tile(&self, z: i32, x: i32, y: i32) -> Option<Vec<u8>> {
        let first = ((1i64 << (2 * z)) - 1) / 3;
        let i = (first + ((y as i64) << z) + x as i64) as usize * 4;
        let at = |i: usize| PACK.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
        let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(PACK.get(at(i)?..at(i + 4)?)?)).ok()?;
        let ch = if d.has_alpha() { 4 } else { 3 };
        let mut px = vec![0; d.output_buffer_size()?];
        d.read_image(&mut px).ok()?;
        Some(px.chunks_exact(ch).flat_map(|p| [p[0], p[1], p[2], 255]).collect())
    }

    fn places(&self) -> &[Place] {
        &PLACES
    }

    fn credits(&self) -> &[&str] {
        &["数据：Mapterhorn、ESA WorldCover", "AWS Terrain Tiles、Natural Earth"]
    }

    fn low_priority(&self, draw: &mut dyn FnMut()) {
        earth::net::later(draw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use modapi::serde_json::json;

    fn source() -> Arc<dyn MapSource> {
        create(&json!({ "lat": 31.04, "lon": 109.57, "scale": 5.0 }))
    }

    #[test]
    fn world_pack_is_whole() {
        let s = source();
        let last = (1 << (LEVELS - 1)) - 1;
        for (z, x, y) in [(0, 0, 0), (3, 5, 2), (LEVELS - 1, 0, 0), (LEVELS - 1, last, last)] {
            assert_eq!(s.base_tile(z, x, y).map(|p| p.len()), Some(256 * 256 * 4), "{z}/{x}/{y}");
        }
        assert!(s.base_tile(LEVELS, 0, 0).is_none());
    }

    /// 底图按墨卡托铺满四条边，和经纬度对得上。
    #[test]
    fn edges_match_the_projection() {
        let s = source();
        let e = s.edges();
        let size = e[2] - e[0];
        for (x, z) in [(0.0, 0.0), (12_345.0, -67_890.0), (-1_000_000.0, 500_000.0)] {
            let lon = (x - e[0]) / size * 360.0 - 180.0;
            let lat = (std::f64::consts::PI * (1.0 - 2.0 * (z - e[1]) / size)).sinh().atan().to_degrees();
            let got = s.lat_lon(x, z);
            assert!((got.0 - lat).abs() < 1e-6 && (got.1 - lon).abs() < 1e-6);
            let (bx, bz) = s.block_of(lat, lon);
            assert!((bx - x).abs() < 0.01 && (bz - z).abs() < 0.01);
        }
    }

    #[test]
    fn all_places_are_read() {
        assert!(source().places().len() > 9000);
    }
}
