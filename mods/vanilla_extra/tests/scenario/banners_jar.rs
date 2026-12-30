//! 场景测试：旗帜（openspec 变更 vanilla-extra-banners，specs/vanilla-extra-banners/spec.md）里要读官方 26.3 jar 的。
//! 归本机跑（`tools/ci/test.ps1` 的清单），找不到 jar 就失败。

use crate::banners::{line, stack};
use modtest::modjar::pack::Pack;
use modtest::sim::item_use::{GRAY, hover_text};
use serde_json::Value;
use std::collections::BTreeSet;
use vanilla_extra::banner::{Layer, set_layers};

// vanilla-extra-banners / 图案物品 / 每种图案都有贴图
#[test]
fn every_pattern_has_a_texture() {
    let path = assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar");
    let pack = Pack::open(&path).expect("打得开官方 jar");
    let mut jar = assets::Jar::open(&path).expect("打得开官方 jar");
    let json = |file: &str| -> Value {
        let bytes = pack.read(file).unwrap_or_else(|| panic!("jar 里没有 {file}"));
        serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{file} 不是 JSON：{e}"))
    };

    let mut ids = BTreeSet::new();
    let mut wrong = Vec::new();
    for (id, file) in pack.data("banner_pattern", ".json") {
        let v = json(&file);
        let asset = v["asset_id"].as_str().unwrap_or_else(|| panic!("{file} 没写 asset_id"));
        let (ns, name) = asset.split_once(':').unwrap_or(("minecraft", asset));
        if let Err(e) = jar.texture(&format!("{ns}:entity/banner/{name}")) {
            panic!("{id} 的贴图读不到：{e:?}");
        }
        // 模组认得它：提示框里的翻译键就是文件里写的
        let mut s = stack("white_banner", 1);
        set_layers(&mut s, &[Layer::new(&id, "red").unwrap_or_else(|| panic!("造不出 {id}"))]);
        let key = format!("{}.red", v["translation_key"].as_str().unwrap_or_else(|| panic!("{file} 没写 translation_key")));
        let lines = hover_text(&s, false);
        if lines.iter().map(line).collect::<Vec<_>>() != [(key.as_str(), GRAY)] {
            wrong.push(format!("{id}：应是 {key}，提示框里是 {lines:?}"));
        }
        ids.insert(id);
    }
    assert!(wrong.is_empty(), "{} 种图案的提示不对：\n{}", wrong.len(), wrong.join("\n"));

    let tag = json("data/minecraft/tags/banner_pattern/no_item_required.json");
    let free: BTreeSet<String> = tag["values"].as_array().expect("标签应有 values").iter().map(|v| v.as_str().expect("都是名字").to_string()).collect();
    assert_eq!(free.len(), 32);
    assert!(free.is_subset(&ids), "标签里的都有图案文件：{:?}", free.difference(&ids).collect::<Vec<_>>());
    assert!(ids.len() > 32, "还有要图案物品的，一共 {} 个", ids.len());
}
