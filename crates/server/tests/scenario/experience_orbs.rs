//! 场景测试：经验球存档（openspec 变更 experience-orbs，specs/experience-orbs/spec.md「经验球怎么动」）。
//!
//! 走存档里那一份世界数据：`LevelData::capture` → JSON → `LevelData::restore`。

use std::collections::HashMap;

use glam::DVec3;
use server::world::save::LevelData;
use sim::level::Level;
use sim::orb::Orb;

/// 写成 JSON 再读回来，放进一个新的世界。
fn load(json: &str) -> Level {
    let data: LevelData = serde_json::from_str(json).unwrap_or_else(|e| panic!("读不出世界数据：{e}\n{json}"));
    let mut lv = Level::new(1);
    data.restore(&mut lv, &HashMap::new());
    lv
}

/// experience-orbs / 经验球怎么动 / 存和读
#[test]
fn orb_survives_save_and_load() {
    let mut lv = Level::new(1);
    // 坐标和速度取二进制里能精确表示的数
    let mut o = Orb::new(DVec3::new(1.5, 70.25, -3.5), DVec3::new(0.125, -0.25, 0.0625), 17);
    (o.count, o.age, o.health) = (3, 1200, 4);
    lv.orbs.push(o.clone());
    let json = serde_json::to_string(&LevelData::capture(&lv, None)).expect("写不出世界数据");

    let back = load(&json);
    assert_eq!(back.orbs.len(), 1, "应读回一个球：{json}");
    let b = &back.orbs[0];
    assert_eq!((b.pos, b.delta), (o.pos, o.delta), "位置、速度");
    assert_eq!((b.value, b.count, b.age, b.health), (17, 3, 1200, 4), "点数、个数、年龄、血");
}

/// experience-orbs / 经验球怎么动 / 存和读（没有经验球数据的旧存档照样能读）
#[test]
fn save_without_orbs_still_loads() {
    let lv = load(r#"{"time":5}"#);
    assert_eq!(lv.time, 5, "别的数据照常读");
    assert!(lv.orbs.is_empty());
}
