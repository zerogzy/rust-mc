//! 场景测试：真实地球的地图数据来源（openspec 变更 earth-mod，specs/earth-mod/spec.md「地图的数据来源」）。
//!
//! 这里写了场景「经纬度」；「找地名」「出处」要走地图界面，在 `crates/client/src/scenario_earth_map.rs`。
//!
//! 事件总线只装 `real_earth`，不装进全局；只换算坐标，不下载数据。

use modapi::client::ClientContent;
use modapi::serde_json::json;
use modapi::{Env, Identifier, build};

/// 真实地球的生成器。搬成模组以后换成 `real_earth:earth`。
const EARTH: &str = "rmc:earth";

/// earth-mod / 地图的数据来源 / 经纬度
#[test]
fn lat_lon_round_trip() {
    let hooks = build(&[&real_earth::MOD], &Env::default()).unwrap_or_else(|e| panic!("real_earth 应通过启动检查：{e}"));
    let id = Identifier::parse(EARTH).expect("合法的名字");
    let settings = json!({ "lat": 31.04, "lon": 109.57, "scale": 5.0 });
    let source = ClientContent::of(&hooks).map_sources().create(id, &settings).unwrap_or_else(|| panic!("{EARTH} 应登记了地图的数据来源"));

    // 北纬、东经是正数
    let (lat, lon) = source.lat_lon(0.0, 0.0);
    assert!((lat - 31.04).abs() < 1e-6, "(0, 0) 的纬度应是 31.04，实际 {lat}");
    assert!((lon - 109.57).abs() < 1e-6, "(0, 0) 的经度应是 109.57，实际 {lon}");

    for (x, z) in [(0.0, 0.0), (12345.0, -67890.0)] {
        let (lat, lon) = source.lat_lon(x, z);
        let (bx, bz) = source.block_of(lat, lon);
        assert!((bx - x).abs() < 0.01 && (bz - z).abs() < 0.01, "({x}, {z}) 换成纬度 {lat}、经度 {lon}，换回来是 ({bx}, {bz})");
    }
}
