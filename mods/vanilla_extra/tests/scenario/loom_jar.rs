//! 场景测试：织布机（openspec 变更 vanilla-extra-loom，specs/vanilla-extra-loom/spec.md）和官方 26.3 jar 对照的：
//! 图案清单、哪些东西放得进、界面用的贴图。找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。

use crate::loom::{BANNER, DYE, PATTERN, Table, short};
use crate::loom_screen::textures;
use modtest::modjar::pack::Pack;
use modtest::sim::item::Stack;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use vanilla_extra::loom::{NO_ITEM_REQUIRED, PATTERN_ITEM};
use world::{AIR, reg};

fn jar() -> PathBuf {
    assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar")
}

fn pack() -> Pack {
    Pack::open(&jar()).unwrap_or_else(|e| panic!("打不开官方 jar：{e}"))
}

/// 标签文件 `data/minecraft/tags/<path>.json` 里写的，照原来的次序。
fn values(pack: &Pack, path: &str) -> Vec<String> {
    let file = format!("data/minecraft/tags/{path}.json");
    let bytes = pack.read(&file).unwrap_or_else(|| panic!("jar 里没有 {file}"));
    let v: Value = serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{file} 不是 JSON：{e}"));
    let list = v["values"].as_array().unwrap_or_else(|| panic!("{file} 应有 values"));
    list.iter().map(|v| v.as_str().unwrap_or_else(|| panic!("{file} 里都应是名字：{v}")).to_owned()).collect()
}

/// 物品标签 `name` 里的物品，里面套的标签也展开。
fn items(pack: &Pack, name: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for v in values(pack, &format!("item/{name}")) {
        match v.strip_prefix('#') {
            Some(inner) => out.extend(items(pack, short(inner))),
            None => _ = out.insert(v),
        }
    }
    out
}

// vanilla-extra-loom / 织布机的规则：需求里的"图案格空着时能选 `no_item_required` 的 32 种"，连次序一样（按钮按次序编号）
#[test]
fn basic_patterns_match_the_tag() {
    let want = values(&pack(), "banner_pattern/no_item_required");
    assert_eq!(want.len(), 32, "前提：标签里有 32 种");
    let want: Vec<&str> = want.iter().map(|n| short(n)).collect();
    let got: Vec<&str> = NO_ITEM_REQUIRED.iter().map(|n| short(n)).collect();
    assert_eq!(got, want);
}

// vanilla-extra-loom / 织布机的规则：需求里的"放着旗帜图案时只有它带的那种"
#[test]
fn pattern_items_match_the_tags() {
    let pack = pack();
    let mut want = BTreeMap::new();
    for (id, _) in pack.data("tags/banner_pattern/pattern_item", ".json") {
        let name = short(&id).to_owned();
        let v = values(&pack, &format!("banner_pattern/pattern_item/{name}"));
        let [one] = &v[..] else { panic!("{id} 应正好一种图案：{v:?}") };
        want.insert(name, short(one).to_owned());
    }
    assert_eq!(want.len(), 10, "前提：jar 里有十种");
    let got: BTreeMap<String, String> = PATTERN_ITEM.iter().map(|(tag, pattern)| (short(tag).to_owned(), short(pattern).to_owned())).collect();
    assert_eq!(got, want);
}

// vanilla-extra-loom / 织布机的规则 / 什么能放：原版的每一种物品，三个格子收的正好是标签里的
#[test]
fn slots_accept_exactly_the_tagged_items() {
    let pack = pack();
    let mut t = Table::new();
    // 旗帜格原版看的是 `BannerItem`，和 `banners` 标签是同样的 16 种
    for (slot, tag, n) in [(BANNER, "banners", 16), (DYE, "loom_dyes", 16), (PATTERN, "loom_patterns", 10)] {
        let want = items(&pack, tag);
        assert_eq!(want.len(), n, "前提：{tag} 里有几种");
        let mut got = BTreeSet::new();
        let mut asked = 0;
        for item in reg().items.iter().filter(|i| i.ident.namespace() == "minecraft" && i.id != AIR) {
            asked += 1;
            t.put(slot, Stack::new(item.id, 1));
            if t.slot(slot).is_some() {
                got.insert(item.ident.as_str().to_owned());
            }
            t.g.inv.craft = Default::default();
        }
        assert!(asked > 500, "前提：问过原版的物品，只有 {asked} 种");
        assert_eq!(got, want, "第 {slot} 格（{tag}）");
    }
}

// vanilla-extra-loom / 织布机的界面 / 画面：用到的贴图 jar 里都有
#[test]
fn every_texture_is_in_the_jar() {
    let mut jar = assets::Jar::open(&jar()).expect("打得开官方 jar");
    let used = textures();
    // 真的看过各种样子：背景、九张精灵、42 种图案和底色
    let sprites = [
        "slot/banner",
        "slot/dye",
        "slot/banner_pattern",
        "loom/scroller",
        "loom/scroller_disabled",
        "loom/pattern",
        "loom/pattern_selected",
        "loom/pattern_highlighted",
        "loom/error",
    ];
    let mut need: Vec<String> = sprites.iter().map(|s| format!("minecraft:gui/sprites/container/{s}")).collect();
    need.push("minecraft:gui/container/loom".to_owned());
    need.push("minecraft:entity/banner/base".to_owned());
    need.extend(NO_ITEM_REQUIRED.iter().chain(PATTERN_ITEM.iter().map(|(_, p)| p)).map(|p| format!("minecraft:entity/banner/{}", short(p))));
    let missing: Vec<&String> = need.iter().filter(|n| !used.contains(*n)).collect();
    assert!(missing.is_empty(), "前提：界面应用到 {missing:?}");
    let bad: Vec<String> = used.iter().filter_map(|n| jar.texture(n).err().map(|e| format!("{n}：{e:?}"))).collect();
    assert!(bad.is_empty(), "jar 里读不到：\n{}", bad.join("\n"));
}
