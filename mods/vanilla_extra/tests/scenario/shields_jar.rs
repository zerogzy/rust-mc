//! 场景测试：盾牌（openspec 变更 vanilla-extra-shields，specs/vanilla-extra-shields/spec.md）里要读官方 26.3 jar 的：
//! 官方的配方，修理材料和旗帜的标签。
//! 找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。

use crate::shields::{base, grid, shield};
use crate::vanilla_extra::game;
use modtest::modjar::pack::Pack;
use modtest::sim::anvil::forge;
use modtest::sim::item::{Slot, Stack};
use modtest::sim::rules::rules;
use serde_json::Value;
use world::blocks::reg;

fn open() -> Pack {
    let path = assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar");
    let _ = game();
    Pack::open(&path).expect("打得开官方 jar")
}

fn json(pack: &Pack, file: &str) -> Value {
    let bytes = pack.read(file).unwrap_or_else(|| panic!("jar 里没有 {file}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{file} 不是 JSON：{e}"))
}

/// 配料里写的 `minecraft:x` 或 `#minecraft:x`，标签一层层展开成物品的全名。
fn names(pack: &Pack, what: &str) -> Vec<String> {
    let Some(tag) = what.strip_prefix('#') else { return vec![what.to_string()] };
    let tag = tag.strip_prefix("minecraft:").expect("官方的标签");
    let v = json(pack, &format!("data/minecraft/tags/item/{tag}.json"));
    let values = v["values"].as_array().unwrap_or_else(|| panic!("标签 {tag} 没有 values"));
    values.iter().flat_map(|v| names(pack, v.as_str().expect("都是名字"))).collect()
}

/// 同 [`names`]，只留引擎有的，各一个。
fn items(pack: &Pack, what: &str) -> Vec<Stack> {
    names(pack, what).iter().filter_map(|n| reg().item(n)).map(|id| Stack::new(id, 1)).collect()
}

/// 修理和配方里的木板（`#minecraft:wooden_tool_materials`）。
fn planks(pack: &Pack) -> Vec<Stack> {
    let all = items(pack, "#minecraft:wooden_tool_materials");
    assert!(all.len() > 1 && all.iter().any(|s| s.name() == "oak_planks"), "前提：标签里有橡木板和别的木板");
    all
}

// vanilla-extra-shields / 盾牌物品 / 合成和修理（合成）
#[test]
fn 按官方配方合成盾牌() {
    let pack = open();
    let v = json(&pack, "data/minecraft/recipe/shield.json");
    assert_eq!((v["type"].as_str(), v["result"]["id"].as_str()), (Some("minecraft:crafting_shaped"), Some("minecraft:shield")), "前提：是合成盾牌的配方");
    let rows: Vec<&str> = v["pattern"].as_array().expect("有形状").iter().map(|r| r.as_str().expect("一行")).collect();
    let cells: Vec<char> = rows.iter().flat_map(|r| r.chars()).collect();
    assert_eq!(cells.len(), 9, "前提：三乘三，{rows:?}");
    let of = |c: char| items(&pack, v["key"][c.to_string()].as_str().unwrap_or_else(|| panic!("{c} 应是一个名字或标签")));

    let make = |pick: &dyn Fn(usize, &[Stack]) -> Stack| -> Vec<Slot> {
        cells.iter().enumerate().map(|(i, &c)| if c == ' ' { None } else { Some(pick(i, &of(c))) }).collect()
    };
    let planks = planks(&pack);
    let first = make(&|_, l| l[0].clone());
    let count = |f: &dyn Fn(&Stack) -> bool| first.iter().flatten().filter(|s| f(s)).count();
    assert_eq!((count(&|s| planks.contains(s)), count(&|s| s.name() == "iron_ingot")), (6, 1), "6 块木板和 1 个铁锭");

    // 每种木板各一次，再混着放一次
    for k in 0..planks.len() {
        let g = make(&|_, l| l[k % l.len()].clone());
        assert_eq!(rules().craft(&g, 3), Some(shield()), "{}", planks[k].name());
    }
    assert_eq!(rules().craft(&make(&|i, l| l[i % l.len()].clone()), 3), Some(shield()), "几种木板混着放");

    for i in (0..9).filter(|&i| first[i].is_some()) {
        let mut g = first.clone();
        g[i] = None;
        assert_ne!(rules().craft(&g, 3).map(|s| s.name()), Some("shield"), "第 {i} 格空着不成");
    }
}

// vanilla-extra-shields / 盾牌物品 / 合成和修理（铁砧，官方标签里的每种木板）
#[test]
fn 每种木板都能修盾牌() {
    let worn = Stack { damage: 100, ..shield() };
    for p in planks(&open()) {
        // 一块修 336 / 4 = 84 点
        assert_eq!(forge(Some(worn.clone()), Some(p.clone()), "", ""), (Some(Stack { damage: 16, ..worn.clone() }), 1), "{}", p.name());
    }
}

// vanilla-extra-shields / 给盾牌装饰 / 装饰（官方配方里写的旗帜都行）
#[test]
fn 官方配方里的旗帜都能装饰() {
    let pack = open();
    let v = json(&pack, "data/minecraft/recipe/shield_decoration.json");
    assert_eq!(v["type"], "minecraft:crafting_special_shielddecoration", "前提：是装饰盾牌的配方");
    assert_eq!((v["target"].as_str(), v["result"]["id"].as_str()), (Some("minecraft:shield"), Some("minecraft:shield")), "前提：盾牌变盾牌");
    let banners = items(&pack, v["banner"].as_str().expect("旗帜是一个标签"));
    assert_eq!(banners.len(), 16, "前提：16 种颜色的旗引擎都有");
    for b in banners {
        let color = b.name().strip_suffix("_banner").expect("标签里都是旗");
        let out = rules().craft(&grid(&[shield(), b]), 3).unwrap_or_else(|| panic!("{color} 的旗应合得出来"));
        assert_eq!((out.name(), out.count, base(&out).as_deref()), ("shield", 1, Some(color)));
    }
}
