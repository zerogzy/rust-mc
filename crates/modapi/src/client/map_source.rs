//! 地图的数据来源（openspec 变更 earth-mod，design.md D5）：世界的边界、经纬度、底图、地名。
//!
//! 原版和 NeoForge 没有对应的东西，名字是自己起的。按生成器类型登记（[`super::ClientRegistrar::register_map_source`]）；
//! 没有登记的世界，地图没有边界，也不写经纬度和地名。

use serde_json::Value;
use std::sync::Arc;
use world::Identifier;

/// 用生成器的设置造一个数据来源。
pub type MapSourceFactory = fn(&Value) -> Arc<dyn MapSource>;

/// 一种生成器的地图数据。画图块时在后台线程里调。
pub trait MapSource: Send + Sync {
    /// 世界的四条边（西、北、东、南，方块坐标）。东西宽和南北长相等，底图正好铺满。
    fn edges(&self) -> [f64; 4];
    /// 高一格是多少米。
    fn meters(&self) -> f64;
    /// 在这个地方，水平一格是多少米（比例尺用）。
    fn ground_meters(&self, x: f64, z: f64) -> f64;
    /// 方块坐标 → (纬度, 经度)。
    fn lat_lon(&self, x: f64, z: f64) -> (f64, f64);
    /// (纬度, 经度) → 方块坐标 (x, z)。
    fn block_of(&self, lat: f64, lon: f64) -> (f64, f64);
    /// 底图有几级：第 z 级是 2^z × 2^z 块，铺满整个世界。0 = 没有底图。
    fn base_levels(&self) -> i32;
    /// 底图第 z 级、从西往东第 x 块、从北往南第 y 块：256×256，RGBA8，行优先。
    fn base_tile(&self, z: i32, x: i32, y: i32) -> Option<Vec<u8>>;
    /// 地名，先出现的（`rank` 小的）在前。
    fn places(&self) -> &[Place];
    /// 数据出处，写在地图设置的底下，一项一行。
    fn credits(&self) -> &[&str];
    /// 运行一次画图：里面要的数据排到后面下，不和玩家身边的地形抢。
    fn low_priority(&self, draw: &mut dyn FnMut()) {
        draw();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlaceKind {
    Metropolis,
    City,
    Ocean,
    /// 海湾、海峡。
    Bay,
    /// 山脉。
    Range,
    /// 沙漠、平原。
    Plain,
    Island,
    Continent,
    Peak,
}

/// 一个地名。
#[derive(Clone, Debug)]
pub struct Place {
    pub kind: PlaceKind,
    pub lat: f64,
    pub lon: f64,
    /// 网络地图放到第几级才出现。
    pub rank: f32,
    pub name: String,
    pub english: String,
    low: String,
}

impl Place {
    pub fn new(kind: PlaceKind, lat: f64, lon: f64, rank: f32, name: &str, english: &str) -> Self {
        Self { kind, lat, lon, rank, name: name.into(), english: english.into(), low: english.to_lowercase() }
    }

    /// 小写的英文名（搜索用）。
    pub fn lower(&self) -> &str {
        &self.low
    }
}

/// 登记的来源。同一个生成器登记两次，后一个顶掉前一个（和 [`super::preset_editor::PresetEditors`] 一样）。
#[derive(Default)]
pub struct MapSources(Vec<(Identifier, MapSourceFactory)>);

impl MapSources {
    pub fn register(&mut self, generator: Identifier, f: MapSourceFactory) {
        self.0.retain(|e| e.0 != generator);
        self.0.push((generator, f));
    }

    /// 给这个世界造一个；它的生成器没有登记就是 None。
    pub fn create(&self, generator: Identifier, settings: &Value) -> Option<Arc<dyn MapSource>> {
        self.0.iter().find(|e| e.0 == generator).map(|e| e.1(settings))
    }
}
