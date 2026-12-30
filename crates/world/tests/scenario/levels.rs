//! 场景测试：从数据包的 JSON 读维度类型（openspec 变更 level-identity，specs/levels/spec.md 的「维度类型的全部字段」）。
//!
//! - 官方维度类型从本机的官方 26.3 jar 读，没有就失败；
//! - 可缺省的字段、读不出来的情况用手写的一份 `rmc_test:cave`，每次只改一处。
//!
//! 「世界知道自己的维度」在 `crates/client/src/scenario_world_generator.rs` 和 `crates/server/tests/scenario/player_state.rs`。

use levelgen::feature::IntProvider;
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::sync::LazyLock;
use world::Identifier;
use world::dimension::{CardinalLight, DimensionType, Skybox};

// ---------------- 辅助 ----------------

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

fn id(name: &str) -> Identifier {
    Identifier::parse(name).unwrap_or_else(|e| panic!("前提：{name} 应是合法的名字：{}", e.0))
}

/// 官方 jar 里的 `data/minecraft/dimension_type/<name>.json`，读成 `minecraft:<name>`。
fn official(name: &str) -> DimensionType {
    let path = format!("data/minecraft/dimension_type/{name}.json");
    let file = std::fs::File::open(&*JAR).expect("打不开官方 jar");
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).expect("官方 jar 不是有效的 zip");
    let mut text = String::new();
    zip.by_name(&path).unwrap_or_else(|e| panic!("官方 jar 里没有 {path}：{e}")).read_to_string(&mut text).expect("读 jar 里的文件");
    let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path} 不是有效的 json：{e}"));
    DimensionType::from_json(id(&format!("minecraft:{name}")), &v).unwrap_or_else(|e| panic!("{path} 应读得出来：{e}"))
}

/// 恒为 `v` 的整数提供器。
fn always(v: i32) -> IntProvider {
    IntProvider::from_json(&json!(v), "", v, v).expect("一个数就是恒为它")
}

const CAVE: &str = "rmc_test:cave";

/// 一份对的 JSON，只写必填的字段。
fn cave() -> Value {
    json!({
        "has_skylight": false,
        "has_ceiling": true,
        "has_ender_dragon_fight": false,
        "coordinate_scale": 4.0,
        "min_y": -64,
        "height": 256,
        "logical_height": 128,
        "infiniburn": "#minecraft:infiniburn_nether",
        "ambient_light": 0.5,
        "monster_spawn_light_level": 7,
        "monster_spawn_block_light_limit": 15
    })
}

fn read(v: &Value) -> Result<DimensionType, String> {
    DimensionType::from_json(id(CAVE), v)
}

/// 在 [`cave`] 上加或者换掉一个字段。
fn with(field: &str, value: Value) -> Value {
    let mut v = cave();
    v[field] = value;
    v
}

/// 应读不出来，报错里有维度类型的 id 和单独出现的字段名（`logical_height` 里的 `height` 不算）。
#[track_caller]
fn refused(v: &Value, field: &str, what: &str) {
    let e = match read(v) {
        Ok(d) => panic!("{what}：应读不出来，却得到 {d:?}"),
        Err(e) => e,
    };
    assert!(e.contains(CAVE), "{what}：报错里没有维度类型的 id：{e}");
    let named = e.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|w| w == field);
    assert!(named, "{what}：报错里没有字段名 {field}：{e}");
}

// ---------------- 维度类型的全部字段 ----------------

/// levels / 维度类型的全部字段 / 读官方 jar 里的下界
#[test]
fn official_nether() {
    let d = official("the_nether");
    assert_eq!(d.id, id("minecraft:the_nether"), "id");
    assert!(!d.has_skylight, "没有天空光");
    assert!(d.has_ceiling, "有顶");
    assert!(d.has_fixed_time, "时间固定");
    assert_eq!(d.coordinate_scale, 8.0, "坐标比例");
    assert_eq!((d.height.min_y(), d.height.height()), (0, 256), "最低一格和总高");
    assert_eq!(d.logical_height, 128, "logical_height");
    assert_eq!(d.ambient_light, 0.1, "环境光");
    assert_eq!(d.monster_spawn_light_level, always(7), "怪物生成的光照");
    assert_eq!(d.monster_spawn_block_light_limit, 15, "怪物生成的方块光上限");
    assert_eq!(d.skybox, Skybox::None, "天空");
    assert_eq!(d.cardinal_light, CardinalLight::Nether, "方向光");
    assert_eq!(d.default_clock, None, "默认时钟");
}

/// levels / 维度类型的全部字段 / 读官方 jar 里的主世界和末地（主世界）
#[test]
fn official_overworld() {
    let d = official("overworld");
    assert_eq!(d.id, id("minecraft:overworld"), "id");
    assert_eq!((d.height.min_y(), d.height.height()), (-64, 384), "最低一格和总高");
    assert!(d.has_skylight, "有天空光");
    assert!(!d.has_ceiling, "没有顶");
    assert!(!d.has_fixed_time, "时间不固定");
    assert_eq!(d.monster_spawn_light_level, IntProvider::uniform(0, 7), "怪物生成的光照");
    assert_eq!(d.monster_spawn_block_light_limit, 0, "怪物生成的方块光上限");
    assert_eq!(d.skybox, Skybox::Overworld, "天空");
    assert_eq!(d.default_clock, Some(id("minecraft:overworld")), "默认时钟");
}

/// levels / 维度类型的全部字段 / 读官方 jar 里的主世界和末地（末地）
#[test]
fn official_end() {
    let d = official("the_end");
    assert_eq!(d.id, id("minecraft:the_end"), "id");
    assert_eq!((d.height.min_y(), d.height.height()), (0, 256), "最低一格和总高");
    assert!(d.has_ender_dragon_fight, "有末影龙战");
    assert!(d.has_fixed_time, "时间固定");
    assert_eq!(d.ambient_light, 0.25, "环境光");
    assert_eq!(d.skybox, Skybox::End, "天空");
    assert_eq!(d.default_clock, Some(id("minecraft:the_end")), "默认时钟");
}

/// levels / 维度类型的全部字段 / 引擎自带的主世界和 jar 里的一样
#[test]
fn builtin_overworld_matches_official() {
    let jar = official("overworld");
    // 这两项不比：照抄 jar 里的，剩下的整个比，以后加了字段也漏不掉
    let builtin = DimensionType { attributes: jar.attributes.clone(), timelines: jar.timelines.clone(), ..DimensionType::overworld() };
    assert_eq!(builtin, jar, "引擎自带的（左）和官方 jar 里的（右）");
}

/// levels / 维度类型的全部字段 / 少字段、超范围
#[test]
fn bad_fields_are_refused() {
    read(&cave()).unwrap_or_else(|e| panic!("前提：没改过的应读得出来：{e}"));

    let mut missing = cave();
    missing.as_object_mut().unwrap().remove("has_skylight").expect("前提：原来有 has_skylight");
    refused(&missing, "has_skylight", "去掉 has_skylight");
    for (field, value) in [
        ("coordinate_scale", json!(0)),
        // 总高是 256
        ("logical_height", json!(257)),
        ("monster_spawn_light_level", json!(16)),
        ("monster_spawn_block_light_limit", json!(-1)),
        ("skybox", json!("sea")),
    ] {
        refused(&with(field, value.clone()), field, &format!("{field} 改成 {value}"));
    }
}

/// levels / 维度类型的全部字段（需求正文：必填的 11 个字段，少哪个都读不出来）
#[test]
fn every_required_field_is_required() {
    read(&cave()).unwrap_or_else(|e| panic!("前提：没改过的应读得出来：{e}"));
    for field in [
        "has_skylight",
        "has_ceiling",
        "has_ender_dragon_fight",
        "coordinate_scale",
        "min_y",
        "height",
        "logical_height",
        "infiniburn",
        "ambient_light",
        "monster_spawn_light_level",
        "monster_spawn_block_light_limit",
    ] {
        let mut v = cave();
        v.as_object_mut().unwrap().remove(field).unwrap_or_else(|| panic!("前提：原来有 {field}"));
        refused(&v, field, &format!("去掉 {field}"));
    }
}

/// levels / 维度类型的全部字段（需求正文：可缺省字段的默认值；必填的照写着的读）
#[test]
fn optional_fields_have_defaults() {
    let d = read(&cave()).unwrap_or_else(|e| panic!("只写必填的应读得出来：{e}"));
    assert!(!d.has_fixed_time, "has_fixed_time 默认 false");
    assert_eq!(d.skybox, Skybox::Overworld, "skybox 默认 overworld");
    assert_eq!(d.cardinal_light, CardinalLight::Default, "cardinal_light 默认 default");
    assert_eq!(d.attributes, json!({}), "attributes 默认是空的");
    assert_eq!(d.timelines, Vec::<String>::new(), "timelines 默认是空的");
    assert_eq!(d.default_clock, None, "default_clock 默认没有");

    assert_eq!(d.id, id(CAVE), "id 是给的那个");
    assert!(!d.has_skylight, "has_skylight");
    assert!(d.has_ceiling, "has_ceiling");
    assert!(!d.has_ender_dragon_fight, "has_ender_dragon_fight");
    assert_eq!(d.coordinate_scale, 4.0, "coordinate_scale");
    assert_eq!((d.height.min_y(), d.height.height(), d.logical_height), (-64, 256, 128), "min_y、height、logical_height");
    assert_eq!(d.infiniburn, ["#minecraft:infiniburn_nether"], "infiniburn");
    assert_eq!(d.ambient_light, 0.5, "ambient_light");
    assert_eq!(d.monster_spawn_light_level, always(7), "monster_spawn_light_level");
    assert_eq!(d.monster_spawn_block_light_limit, 15, "monster_spawn_block_light_limit");
}

/// levels / 维度类型的全部字段（需求正文：可缺省的字段写了就照写着的读）
#[test]
fn optional_fields_are_read() {
    let read = |field: &str, value: Value| read(&with(field, value)).unwrap_or_else(|e| panic!("写了 {field} 应读得出来：{e}"));
    assert!(read("has_fixed_time", json!(true)).has_fixed_time, "has_fixed_time");
    for (name, want) in [("none", Skybox::None), ("overworld", Skybox::Overworld), ("end", Skybox::End)] {
        assert_eq!(read("skybox", json!(name)).skybox, want, "skybox 写 {name}");
    }
    for (name, want) in [("default", CardinalLight::Default), ("nether", CardinalLight::Nether)] {
        assert_eq!(read("cardinal_light", json!(name)).cardinal_light, want, "cardinal_light 写 {name}");
    }
    let attributes = json!({ "minecraft:visual/fog_color": "#c0d8ff", "minecraft:gameplay/fast_lava": true });
    assert_eq!(read("attributes", attributes.clone()).attributes, attributes, "attributes 原样存着");
    assert_eq!(read("timelines", json!("#minecraft:in_nether")).timelines, ["#minecraft:in_nether"], "timelines 写一个标签");
    assert_eq!(read("timelines", json!(["minecraft:day", "minecraft:moon"])).timelines, ["minecraft:day", "minecraft:moon"], "timelines 写一列 id");
    assert_eq!(read("default_clock", json!("minecraft:the_end")).default_clock, Some(id("minecraft:the_end")), "default_clock");
}

/// levels / 维度类型的全部字段（需求正文：不认识的字段忽略）
#[test]
fn unknown_fields_are_ignored() {
    let plain = read(&cave()).unwrap_or_else(|e| panic!("前提：没改过的应读得出来：{e}"));
    let extra = read(&with("rmc_test_unknown", json!({ "a": [1, 2] }))).unwrap_or_else(|e| panic!("多一个不认识的字段也应读得出来：{e}"));
    assert_eq!(extra, plain, "多一个不认识的字段，读出来的应不变");
}

/// levels / 维度类型的全部字段（需求正文：总高最多 2048）
#[test]
fn height_is_at_most_2048() {
    // 最低 −64：两种总高都没有超过原版的最高处 2031，只差在引擎的上限
    let d = read(&with("height", json!(2048))).unwrap_or_else(|e| panic!("总高 2048 应读得出来：{e}"));
    assert_eq!((d.height.min_y(), d.height.height()), (-64, 2048), "最低一格和总高");
    refused(&with("height", json!(2064)), "height", "总高 2064");
}
