//! 附了魔的工具用的官方方块表（openspec 变更 enchantment-loot，任务 2.2，design.md D2 和风险）。
//! 从官方 26.3 jar 里读，找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。

use modtest::sim::components::Comps;
use modtest::sim::commands::nbt::Tag;
use modtest::sim::item::{Slot, Stack};
use modtest::sim::rules::{Loot, rules};
use std::collections::BTreeSet;
use world::blocks::reg;
use world::{AIR, BlockId};

/// 官方的表提到精准采集、时运的那些，引擎里有的方块（名字）。
fn mentioned() -> Vec<&'static str> {
    crate::vanilla_extra::setup();
    let files = modjar::list_official("data/minecraft/loot_table/blocks/").expect("这组测试要本机的官方 26.3 jar");
    let bytes = modjar::read_official(&files).expect("打得开 jar");
    let hit = |b: &[u8]| {
        let t = std::str::from_utf8(b).expect("json 是 UTF-8");
        t.contains("tool/can_silk_touch") || t.contains("\"minecraft:fortune\"")
    };
    let all: Vec<_> = files.iter().zip(bytes).filter(|(_, b)| hit(b.as_deref().expect("读得到"))).filter_map(|(f, _)| f.rsplit('/').next()?.strip_suffix(".json")).collect();
    assert_eq!(all.len(), 155, "官方 jar 里提到附魔的方块表");
    let have: Vec<_> = all.into_iter().filter_map(|n| reg().find(&format!("minecraft:{n}")).or_else(|| reg().find(n)).map(|b| b.name)).collect();
    assert!(have.len() > 130, "引擎里只找到 {} 种", have.len());
    have
}

fn tool(name: &str, ench: &[(&str, i32)]) -> Slot {
    let mut s = Stack::named(name, 1).unwrap_or_else(|| panic!("没有 {name}"));
    if !ench.is_empty() {
        let c = ench.iter().map(|(id, n)| (format!("minecraft:{id}"), Tag::Int(*n))).collect();
        s = s.with_comps(Comps::new([("minecraft:enchantments".to_string(), Some(Tag::Compound(c)))].into()));
    }
    Some(s)
}

/// 掷 `n` 次，掉过哪些东西。种子固定。
fn kinds(b: BlockId, tool: Slot, n: u32) -> BTreeSet<&'static str> {
    let mut s = u64::from(b) + 1;
    let mut random = || {
        s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (s >> 33) as f64 / (1_u64 << 31) as f64
    };
    (0..n).flat_map(|_| rules().drops(Loot { block: b, tool: tool.clone(), above: &|d| if d == 0 { b } else { AIR }, random: &mut random })).map(|s| s.name()).collect()
}

/// 每张都解析得了：用不支持的写法的会写警告，附了魔也和没附魔时掉的一样。
#[test]
fn every_official_table_with_enchantments_is_read() {
    let want: BTreeSet<_> = mentioned().into_iter().collect();
    let read: BTreeSet<_> = rules().enchanted_tables().collect();
    let missing: Vec<_> = want.iter().filter(|n| !read.contains(*n) && !rules().has_mod_table(n)).collect();
    assert!(missing.is_empty(), "这些官方的表没有读进来：{missing:?}");
}

/// 没有精准采集、时运时，官方的表和规则表掉的种类一样。附一个不相干的耐久，就走官方的表。
#[test]
fn both_ways_drop_the_same_things_without_silk_touch_or_fortune() {
    let mut wrong = Vec::new();
    for name in mentioned() {
        let b = reg().find(name).expect("有这种方块");
        // 头一个和最后一个状态：庄稼没长熟和长熟了
        for id in [b.base, b.base + b.count - 1] {
            for t in ["diamond_pickaxe", "shears"] {
                let (plain, special) = (kinds(id, tool(t, &[]), 4000), kinds(id, tool(t, &[("unbreaking", 1)]), 4000));
                if plain != special {
                    wrong.push(format!("{name} {t} {}：规则表 {plain:?}，官方 {special:?}", id - b.base));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// 官方 jar 有三万多个条目，打开一次就要几十毫秒。联机的客户端第一次挖方块时才建规则表，表里每个标签都重开一次会停住好几秒。
#[test]
fn jar_rules_open_the_official_jar_once() {
    crate::vanilla_extra::setup();
    let before = modjar::official_opened();
    let r = modtest::sim::rules::build(modjar::get());
    assert_eq!(modjar::official_opened() - before, 1, "建一次规则表打开官方 jar 的次数");
    assert!(r.enchanted_tables().count() > 100, "确实读了官方的表");
}
