//! 场景测试：item-data（openspec 变更 item-data-accessors，specs/item-data/spec.md）。

use modtest::stack;
use sim::components::{Comps, Patch, patch};
use sim::commands::nbt::Tag;
use sim::item::{Burst, Firework, Name, Stack};
use sim::tech::ItemData;
use std::path::{Path, PathBuf};

// item-data / 读写物品的数据走方法 / 写进去读出来一样
#[test]
fn 写进去读出来一样() {
    modtest::install_test_mods();
    let more = Patch::from([("minecraft:max_stack_size".to_string(), Some(Tag::Int(7)))]);
    let stick = Stack { title: Name::new("甲"), comps: Comps::new(more.clone()), ..stack("stick", 1) };
    assert_eq!((stick.title.as_str(), patch(&stick.comps), stick.max()), ("甲", &more, 7));
    let plain = Stack { title: Name::new(""), ..stick };
    assert!(!stick.title.is_empty() && plain.title.is_empty());
    assert_eq!((plain.title.clone().as_str(), plain.title), ("", Name::default()));

    let star = |c| Burst { shape: 1, colors: vec![c], fade: vec![], trail: true, twinkle: false };
    let f = Firework { flight: 2, bursts: vec![star(0xFF0000), star(0x00FF00)] };
    let rocket = stack("firework_rocket", 3).with_firework(&f);
    assert_eq!((rocket.count, rocket.firework(), rocket.firework_ref().get()), (3, &f, &f));

    let tablet = stack("energy_tablet", 1).with_tech(ItemData::Joules(1234));
    assert_eq!(tablet.tech(), Some(&ItemData::Joules(1234)));
    assert_eq!(tablet.without_tech().tech(), None);
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("列不了 {}：{e}", dir.display())) {
        let p = e.expect("列目录").path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// 这一行叫了（或定义了）直接拿编号的哪一个函数。名字拆开写，免得查到这个文件自己。
fn raw(line: &str) -> Option<String> {
    let names = [("title", "id"), ("title", "text"), ("patch", "id"), ("firework", "id"), ("data", "tag"), ("item", "data")];
    names.iter().map(|(a, b)| format!("{a}_{b}(")).find(|n| line.match_indices(n.as_str()).any(|(i, _)| !line[..i].ends_with(|c: char| c == '_' || c.is_alphanumeric())))
}

// item-data / 读写物品的数据走方法 / 搜代码
#[test]
fn 别处不碰编号() {
    let call = |a: &str, b: &str| format!("let x = sim::item::{a}_{b}(y);");
    assert!(raw(&call("title", "id")).is_some() && raw(&call("item", "data")).is_some(), "前提：认得出来");
    assert_eq!(raw(&call("sub_title", "text")), None, "别的名字的一截不算");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("在 crates 下");
    let mut files = Vec::new();
    ["crates", "mods"].iter().for_each(|d| rs_files(&root.join(d), &mut files));
    assert!(files.len() > 1000, "前提：找到了源码，只有 {} 个文件", files.len());
    let own = ["crates/sim/src/item.rs", "crates/sim/src/components.rs", "crates/sim/src/tech/mod.rs"].map(|f| root.join(f));
    let (mut found, mut defined) = (Vec::new(), std::collections::BTreeSet::new());
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_else(|e| panic!("读不了 {}：{e}", f.display()));
        let hits = text.lines().enumerate().filter_map(|(i, l)| Some((i + 1, raw(l)?)));
        if own.contains(f) {
            defined.extend(hits.map(|(_, n)| n));
        } else {
            found.extend(hits.map(|(i, n)| format!("{}:{i} {n}", f.display())));
        }
    }
    assert_eq!(defined.len(), 6, "前提：六个名字在定义它们的文件里都找得到，改了名的要跟着改这里：{defined:?}");
    assert!(found.is_empty(), "用 Stack 的方法和 Name、Comps、FireworkRef：{found:#?}");
}
