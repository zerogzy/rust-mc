//! 附件存读档的边角情况，照 NeoForge 26.3 `AttachmentType.Builder`、`AttachmentHolder`（统一审查第 1 轮 S8）。不是场景测试。

use sim::hooks::{AttachmentType, Attachments, Env, ModDef, Registrar, build};
use std::collections::HashMap;

fn env() -> Env {
    Env { rules_dir: std::env::temp_dir().join("rmc-test-attach-edges-unused") }
}

fn register(r: &mut Registrar) {
    // 键不是字符串的 map：serde_json 写不出来
    r.attachment("bad_map", AttachmentType::builder(HashMap::<(u8, u8), u8>::new).serialize().build());
    r.attachment("good", AttachmentType::builder(|| 7u32).serialize().build());
    r.attachment("scratch", AttachmentType::builder(|| 0u32).build());
}
const EDGES: ModDef = ModDef { id: "rmc_test_edges", deps: &[], init: register };

fn copy_without_serialize(r: &mut Registrar) {
    r.attachment("ghost", AttachmentType::builder(|| 0u32).copy_on_death().build());
}
const BAD: ModDef = ModDef { id: "rmc_test_edges_bad", deps: &[], init: copy_without_serialize };

/// 写不出来的附件写警告、不存成 null；别的照存。
#[test]
fn unserializable_value_warns_and_is_skipped() {
    modtest::install_test_mods();
    let h = build(&[&EDGES], &env()).expect("应能装上");
    let mut a = Attachments::new();
    a.set_data(h.attachment::<HashMap<(u8, u8), u8>>("rmc_test_edges:bad_map").unwrap(), HashMap::from([((1, 2), 3)]));
    a.set_data(h.attachment::<u32>("rmc_test_edges:good").unwrap(), 9);
    let log = world::log::Capture::start();
    let saved = a.save().expect("good 应存下来");
    assert!(!saved.contains_key("rmc_test_edges:bad_map"), "写不出来的不该存（不是 null）：{saved:?}");
    assert_eq!(saved.get("rmc_test_edges:good"), Some(&serde_json::json!(9)));
    assert!(log.lines().iter().any(|l| l.contains("rmc_test_edges:bad_map")), "应有一条含 id 的警告：{:#?}", log.lines());
    // 再存几次（自动存档）：不再警告（统一审查第 2 轮 S12）
    for _ in 0..3 {
        a.save();
    }
    assert_eq!(log.lines().iter().filter(|l| l.contains("rmc_test_edges:bad_map")).count(), 1, "同一种附件只警告一次：{:#?}", log.lines());
}

/// 不随存档的附件类型标了死后保留：注册报错（NeoForge 抛 "copyOnDeath requires a serializer"）。
#[test]
fn copy_on_death_requires_serialize() {
    modtest::install_test_mods();
    let e = build(&[&BAD], &env()).err().expect("应报错");
    assert!(e.contains("rmc_test_edges_bad:ghost"), "报错里应有附件 id：{e}");
}

/// 读档遇到不随存档的类型：写警告、跳过。
#[test]
fn loading_non_serialized_type_warns() {
    modtest::install_test_mods();
    let h = build(&[&EDGES], &env()).expect("应能装上");
    let map = serde_json::json!({"rmc_test_edges:scratch": 5}).as_object().unwrap().clone();
    let log = world::log::Capture::start();
    let a = Attachments::load(&map, &h);
    assert!(a.is_empty());
    assert!(log.lines().iter().any(|l| l.contains("rmc_test_edges:scratch")), "应有一条含 id 的警告：{:#?}", log.lines());
}
