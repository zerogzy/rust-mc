//! 场景测试：地图的数据来源（openspec 变更 earth-mod，specs/earth-mod/spec.md「地图的数据来源」）。
//!
//! 这里写了场景「找地名」「出处」；「经纬度」在 `mods/real_earth/tests/scenario/earth_map.rs`。
//!
//! 约定：
//! - 界面走真实的地图界面 [`Screen`]：在搜索框里打字、打开设置，再看上面的字；
//! - 两种世界的数据来源都从只装了 `real_earth` 的事件总线取，不装进全局；
//! - 不画图，不下载数据。
//!
//! 地图搬成模组以后（变更 diorama-mod）从客户端挪到这里。

use diorama::MapView as Screen;
use modapi::client::ClientContent;
use modapi::client::map_source::MapSource;
use modapi::{DVec3, Env, Identifier, build};
use serde_json::{Value, json};
use std::sync::Arc;

/// 真实地球的生成器。
const EARTH: &str = "real_earth:earth";
const NORMAL: &str = "minecraft:normal";
/// 真实地球用到的数据。
const CREDITS: [&str; 4] = ["Mapterhorn", "ESA WorldCover", "AWS Terrain Tiles", "Natural Earth"];

// ---------------- 辅助 ----------------

/// 装了 `real_earth` 时，这种生成器登记的数据来源。
fn source(generator: Identifier, settings: &Value) -> Option<Arc<dyn MapSource>> {
    let hooks = build(&[&trees::MOD, &real_earth::MOD],&Env::default()).unwrap_or_else(|e| panic!("real_earth 应通过启动检查：{e}"));
    ClientContent::of(&hooks).map_sources().create(generator, settings)
}

fn screen(source: Option<Arc<dyn MapSource>>) -> Screen {
    let mut s = Screen::new(DVec3::new(0.0, 80.0, 0.0), 1.0);
    s.test_source(source);
    s
}

/// 真实地球（纬度 31.04、经度 109.57、比例尺 5）的地图。
fn earth_map() -> Screen {
    let id = Identifier::parse(EARTH).expect("合法的名字");
    let s = source(id, &json!({ "lat": 31.04, "lon": 109.57, "scale": 5.0 }));
    assert!(s.is_some(), "{EARTH} 应登记了地图的数据来源");
    screen(s)
}

/// `minecraft:normal` 的地图。也装着 `real_earth`，只是这个世界的生成器没有登记。
fn normal_map() -> Screen {
    let built = modapi::build_all(&[&trees::MOD, &real_earth::MOD], &Env::default()).unwrap_or_else(|e| panic!("real_earth 应通过启动检查：{e}"));
    let stem = &built.generators.preset(NORMAL).unwrap_or_else(|| panic!("应有预设 {NORMAL}")).overworld;
    let s = source(stem.generator, &stem.settings);
    assert!(s.is_none(), "{NORMAL} 的生成器不应有地图的数据来源");
    screen(s)
}

// ---------------- 地图的数据来源 ----------------

/// earth-mod / 地图的数据来源 / 找地名
#[test]
fn search_finds_places() {
    let mut earth = earth_map();
    let rows = earth.test_search("北京");
    let kinds = earth.test_kinds();
    let first = rows.first().expect("真实地球的地图里搜“北京”应有结果");
    // 一行是“中文名  英文名”；整个中文名要对上，“北京某某”不算
    assert_eq!(first.split_whitespace().next(), Some("北京"), "第一个结果应是北京，结果依次是 {rows:?}");
    // 种类是城市，说明是地名，不是坐标或路标
    assert_eq!(kinds.first(), Some(&"城市"), "第一个结果应是地名，结果 {rows:?} 的种类依次是 {kinds:?}");

    let rows = normal_map().test_search("北京");
    assert!(rows.is_empty(), "{NORMAL} 的地图里搜“北京”不应有结果，实际：{rows:?}");
}

/// earth-mod / 地图的数据来源 / 出处
#[test]
fn settings_show_credits() {
    let earth = earth_map().test_settings();
    let normal = normal_map().test_settings();
    for name in CREDITS {
        assert!(earth.iter().any(|l| l.contains(name)), "真实地球的地图设置底下应写着 {name}，实际：{earth:?}");
        assert!(!normal.iter().any(|l| l.contains(name)), "{NORMAL} 的地图设置里不应有 {name}，实际：{normal:?}");
    }
}
