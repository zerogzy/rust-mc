//! 任务 5.4（openspec 变更 mod-item-blockentity，design.md D9）：家具 jar 里 96 个柜台用到的方块状态文件、模型、物品模型
//! 定义、战利品表都解析一遍，列出不支持的写法。一条也没有才算过；有的话测试失败，逐条列出来。照
//! `mods/mcwwindows/tests/integration/jar_coverage.rs` 的做法，只是只查柜台这一族（jar 里其余 680 个家具没有移植，它们的文件不查）。
//!
//! - 模组 jar 表扫 `run/mods/`（只读），装成全局的（`modjar::install`），再装带家具模组的全局注册表
//!   （`modtest::install_mods`，建表时合并 jar 的方块标签），装的时候收日志：柜台的标签有问题会写在这里。
//! - 原版 jar 用 `assets::find_jar(None)` 找本机的（父模型、原版贴图在里面），找不到就失败。
//! - 找不到家具 jar 直接失败（本机测试清单 `tools/ci/test.ps1` 里有它）。
//! - 一个测试函数里按顺序做完（日志收集是全进程的）。

use assets::Jar;
use assets::resource::{self, MISSING};
use modtest::modjar::{self, Jars};
use modtest::sim::item::Slot;
use modtest::sim::rules::{Loot, build};
use serde_json::Value;
use std::collections::BTreeSet;
use world::AIR;
use world::log::Capture;

/// 家具 jar 的文件名（mod-resources「不随程序分发」）。
const JAR: &str = "mcw-furniture-3.4.2-mc26.3neoforge.jar";

/// 本机 `run/mods/` 目录；家具 jar 不在里面时 panic。
fn mods_dir() -> std::path::PathBuf {
    // 本 crate 在 mods/mcwfurnitures
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    let dir = root.join("run").join("mods");
    if !dir.join(JAR).is_file() {
        panic!("缺家具模组的 jar：把 {JAR} 放到仓库的 run/mods 目录里（jar 不随程序分发，找的是 {}）", dir.display());
    }
    dir
}

fn json(jars: &Jars, name: &str) -> Option<Value> {
    let b = jars.by_mod("mcwfurnitures")?.read(name)?;
    serde_json::from_slice(modjar::strip_bom(&b)).ok()
}

/// 方块状态文件里一条条件 `k=v` 是不是这个方块真有的属性和值。
fn check_cond(block: &world::blocks::Block, k: &str, v: &str, file: &str, bad: &mut Vec<String>) {
    let Some(p) = block.props.iter().find(|p| p.name == k) else {
        bad.push(format!("方块状态 {file}：{} 没有属性 {k}", block.name));
        return;
    };
    for x in v.trim_start_matches('!').split('|') {
        if !p.values.contains(&x) {
            bad.push(format!("方块状态 {file}：{} 的属性 {k} 没有值 {x}", block.name));
        }
    }
}

fn check_when(block: &world::blocks::Block, w: &Value, file: &str, bad: &mut Vec<String>) {
    let Some(o) = w.as_object() else { return };
    for (k, v) in o {
        match (k.as_str(), v) {
            ("OR" | "AND", Value::Array(l)) => l.iter().for_each(|x| check_when(block, x, file, bad)),
            (k, Value::String(s)) => check_cond(block, k, s, file, bad),
            (k, v) => check_cond(block, k, &v.to_string(), file, bad),
        }
    }
}

const MODEL_KEYS: [&str; 9] = ["parent", "textures", "elements", "display", "render_type", "ambientocclusion", "gui_light", "credit", "groups"];
const ELEMENT_KEYS: [&str; 6] = ["from", "to", "rotation", "faces", "shade", "light_emission"];
const FACE_KEYS: [&str; 5] = ["uv", "texture", "cullface", "rotation", "tintindex"];
const ROTATION_KEYS: [&str; 4] = ["origin", "axis", "angle", "rescale"];

fn unknown_keys(v: &Value, known: &[&str], what: &str, bad: &mut Vec<String>) {
    for k in v.as_object().into_iter().flatten().map(|(k, _)| k) {
        if !known.contains(&k.as_str()) {
            bad.push(format!("{what}：不认识的键 {k}"));
        }
    }
}

/// 模型 `name`（带命名空间）的 json：模组的从模组 jar 读，原版的从原版 jar 读。
fn model_json(jar: &Jar, name: &str) -> Option<Value> {
    let name = if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") };
    let b = jar.another().read(&assets::asset_path("models", name.trim_start_matches("minecraft:"), ".json")).ok()?;
    serde_json::from_slice(modjar::strip_bom(&b)).ok()
}

#[test]
fn every_counter_file_parses() {
    let mut jars = Jars::scan(&mods_dir()).unwrap_or_else(|e| panic!("扫 run/mods 失败：{e}"));
    jars.check(&["mcwfurnitures"], &[("mcwfurnitures", "3.4.2")]);
    assert!(jars.by_mod("mcwfurnitures").is_some(), "run/mods 里应认出家具模组");
    let mut bad: Vec<String> = Vec::new();

    let log = Capture::start();
    modjar::install(jars).unwrap_or_else(|e| panic!("装不上模组 jar 表：{e}"));
    modtest::install_mods(&[&mcwfurnitures::MOD]).unwrap_or_else(|e| panic!("装不上带家具模组的注册表：{e}"));
    // 标签文件里写着没移植的家具（`mcwfurnitures:oak_wardrobe` 之类）时的警告不算：那些方块本来就没有（记进 debt）
    let tag_warnings: Vec<String> = log.lines();
    bad.extend(tag_warnings.iter().filter(|l| l.contains("_counter")).map(|l| format!("建注册表（标签）：{l}")));
    drop(log);
    let jars = modjar::get();
    let r = world::reg();
    let vanilla = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar）");
    let jar = Jar::open(&vanilla).unwrap_or_else(|e| panic!("打不开原版 jar：{e}")).with_mods(jars);

    // ---- 方块状态：每个柜台都有文件，条件里的属性和值都对得上，每个状态都选中模型 ----
    let blocks: Vec<&world::blocks::Block> = r.blocks.iter().filter(|b| b.name.starts_with("mcwfurnitures:")).collect();
    assert_eq!(blocks.len(), 96, "家具模组应注册 96 个柜台");
    let mut used: BTreeSet<String> = BTreeSet::new();
    for b in &blocks {
        let path = b.name.trim_start_matches("mcwfurnitures:");
        let file = format!("assets/mcwfurnitures/blockstates/{path}.json");
        let Some(v) = json(jars, &file) else {
            bad.push(format!("方块状态 {file} 不在 jar 里或读不出来"));
            continue;
        };
        for k in v.as_object().into_iter().flatten().map(|(k, _)| k) {
            if k != "variants" && k != "multipart" {
                bad.push(format!("方块状态 {file}：不认识的键 {k}"));
            }
        }
        for key in v["variants"].as_object().into_iter().flatten().map(|(k, _)| k) {
            for kv in key.split(',').filter(|s| !s.is_empty()) {
                match kv.split_once('=') {
                    Some((k, x)) => check_cond(b, k, x, &file, &mut bad),
                    None => bad.push(format!("方块状态 {file}：变体键 {key} 的写法不认识")),
                }
            }
        }
        for part in v["multipart"].as_array().into_iter().flatten() {
            check_when(b, &part["when"], &file, &mut bad);
        }
        for s in b.base..b.base + b.count {
            let m = resource::state_models(&jar, s);
            if m.is_empty() {
                bad.push(format!("方块状态 {}：没有选中任何模型", r.full_name(s)));
            }
            for x in m {
                if x.x % 90 != 0 || x.y % 90 != 0 {
                    bad.push(format!("方块状态 {}：旋转 x={} y={} 不是 90 的倍数", r.full_name(s), x.x, x.y));
                }
                used.insert(x.model);
            }
        }
    }

    // ---- 物品模型定义：每个柜台物品都有 ----
    let items: Vec<&world::blocks::Item> = r.items.iter().filter(|i| i.name.starts_with("mcwfurnitures:")).collect();
    assert_eq!(items.len(), 96, "家具模组应注册 96 个柜台物品");
    for i in &items {
        match resource::item_model(&jar, i.name) {
            Some(m) => {
                used.insert(m);
            }
            None => bad.push(format!("物品 {}：没有物品模型定义，或者写法不认识", i.name)),
        }
    }

    // ---- 用到的模型：键都认得，烘出来有面、没有缺失贴图、没有警告 ----
    for m in &used {
        if let Some(v) = model_json(&jar, m) {
            unknown_keys(&v, &MODEL_KEYS, &format!("模型 {m}"), &mut bad);
            for e in v["elements"].as_array().into_iter().flatten() {
                unknown_keys(e, &ELEMENT_KEYS, &format!("模型 {m} 的元素"), &mut bad);
                if e.get("rotation").is_some() {
                    unknown_keys(&e["rotation"], &ROTATION_KEYS, &format!("模型 {m} 的元素旋转"), &mut bad);
                }
                for (_, face) in e["faces"].as_object().into_iter().flatten() {
                    unknown_keys(face, &FACE_KEYS, &format!("模型 {m} 的面"), &mut bad);
                }
            }
        }
        let log = Capture::start();
        let faces = resource::bake_model(&jar, m, 0, 0, false);
        bad.extend(log.lines().into_iter().map(|l| format!("烘焙模型 {m}：{l}")));
        if faces.is_empty() {
            bad.push(format!("模型 {m}：烘出来没有面"));
        }
        let missing = faces.iter().filter(|f| f.texture == MISSING).count();
        if missing > 0 {
            bad.push(format!("模型 {m}：{missing} 个面是缺失贴图"));
        }
    }

    // ---- 战利品表：每个柜台空手挖掉 1 个自己 ----
    let rules = build(jars);
    let above = |_: i32| AIR;
    for b in &blocks {
        let mut random = || 0.5;
        let tool: Slot = None;
        let drops = rules.drops(Loot { block: b.base, tool, above: &above, random: &mut random });
        let own = r.item(b.name);
        if drops.len() != 1 || drops.first().map(|s| (Some(s.id), s.count)) != Some((own, 1)) {
            bad.push(format!("战利品表 {}：空手挖掉应掉 1 个自己，实际 {drops:?}", b.name));
        }
    }

    println!("方块 {}、物品 {}、用到的模型 {}、标签警告 {}（只算柜台的）", blocks.len(), items.len(), used.len(), tag_warnings.len());
    assert!(bad.is_empty(), "家具 jar 里柜台有 {} 处不支持的写法：\n{}", bad.len(), bad.join("\n"));
}
