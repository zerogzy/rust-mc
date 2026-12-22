//! 任务 11.7（openspec 变更 mod-registry，design.md D9）：把窗户 jar 里每个方块状态文件、每个模型、每个物品模型定义、
//! 每张战利品表、每个配方、每个标签都解析一遍，列出不支持的写法。一条也没有才算过；有的话测试失败，逐条列出来。
//!
//! - 模组 jar 表扫 `run/mods/`（`modtest::windows_jar()`，只读），装成全局的（`modjar::install`），再装带窗户模组的全局
//!   注册表（`modtest::install_mods`，建表时合并 jar 的方块标签），装的时候收日志：标签有问题会写在这里。
//! - 原版 jar 用 `assets::find_jar(None)` 找本机的（父模型、原版贴图在里面），找不到就失败。
//! - 一个测试函数里按顺序做完（日志收集是全进程的，分成几个测试并行跑会互相串）。

use assets::Jar;
use assets::resource::{self, MISSING};
use modtest::modjar::{self, Jars};
use modtest::sim::item::Slot;
use modtest::sim::rules::{Loot, build};
use serde_json::Value;
use std::collections::BTreeSet;
use world::AIR;
use world::log::Capture;

/// 读 jar 里的 json（去 BOM）。
fn json(jars: &Jars, name: &str) -> Option<Value> {
    let b = jars.by_mod("mcwwindows")?.read(name)?;
    serde_json::from_slice(modjar::strip_bom(&b)).ok()
}

/// 方块状态文件里一条条件 `k=v`（`v` 可以是 `a|b`、`!a`）是不是这个方块真有的属性和值。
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

/// 认得的键：模型顶层、元素、面、元素旋转。`credit`、`groups` 是 Blockbench 写的，26.3 也不读。
const MODEL_KEYS: [&str; 9] = ["parent", "textures", "elements", "display", "render_type", "ambientocclusion", "gui_light", "credit", "groups"];
const ELEMENT_KEYS: [&str; 6] = ["from", "to", "rotation", "faces", "shade", "light_emission"];
const FACE_KEYS: [&str; 5] = ["uv", "texture", "cullface", "rotation", "tintindex"];
const ROTATION_KEYS: [&str; 4] = ["origin", "axis", "angle", "rescale"];
const RENDER_TYPES: [&str; 5] = ["solid", "cutout", "cutout_mipped", "translucent", "minecraft:translucent"];

/// 模型 `name`（带命名空间）的 json：模组的从模组 jar 读，原版的从原版 jar 读。
fn model_json(jar: &Jar, name: &str) -> Option<Value> {
    let name = if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") };
    let b = jar.another().read(&assets::asset_path("models", name.trim_start_matches("minecraft:"), ".json")).ok()?;
    serde_json::from_slice(modjar::strip_bom(&b)).ok()
}

/// 模型的父链（自己在最前），最多 32 层。`builtin/...` 不在里面。
fn chain(jar: &Jar, name: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut cur = Some(name.to_string());
    while let Some(n) = cur.take().filter(|_| out.len() < 32) {
        let Some(v) = model_json(jar, &n) else { break };
        cur = v["parent"].as_str().map(str::to_string).filter(|p| !p.trim_start_matches("minecraft:").starts_with("builtin/"));
        out.push(v);
    }
    out
}

/// 平面物品（父链里有 `item/generated` / `builtin/generated`）的 `layer0` 贴图名；不是平面物品时是 None。
fn generated_layer0(jar: &Jar, name: &str) -> Option<Option<String>> {
    let c = chain(jar, name);
    let flat = c.iter().any(|v| v["parent"].as_str().is_some_and(|p| matches!(p.trim_start_matches("minecraft:"), "item/generated" | "builtin/generated")));
    if !flat {
        return None;
    }
    let mut key = "layer0".to_string();
    for _ in 0..16 {
        let Some(t) = c.iter().find_map(|v| v["textures"][key.as_str()].as_str()) else { return Some(None) };
        match t.strip_prefix('#') {
            Some(k) => key = k.to_string(),
            None => return Some(Some(t.to_string())),
        }
    }
    Some(None)
}

fn unknown_keys(v: &Value, known: &[&str], what: &str, bad: &mut Vec<String>) {
    for k in v.as_object().into_iter().flatten().map(|(k, _)| k) {
        if !known.contains(&k.as_str()) {
            bad.push(format!("{what}：不认识的键 {k}"));
        }
    }
}

#[test]
fn every_jar_file_parses() {
    let jar_path = modtest::windows_jar();
    let mut jars = Jars::scan(jar_path.parent().expect("窗户 jar 应在 run/mods 目录里")).unwrap_or_else(|e| panic!("扫 run/mods 失败：{e}"));
    jars.check(&["mcwwindows"], &[("mcwwindows", "2.4.3")]);
    assert!(jars.by_mod("mcwwindows").is_some(), "run/mods 里应认出窗户模组");
    let mut bad: Vec<String> = Vec::new();

    // ---- 标签：装全局的模组 jar 表和注册表，建表时合并 jar 的方块标签 ----
    let log = Capture::start();
    modjar::install(jars).unwrap_or_else(|e| panic!("装不上模组 jar 表：{e}"));
    modtest::install_mods(&[&modtest::mcwwindows::MOD]).unwrap_or_else(|e| panic!("装不上带窗户模组的注册表：{e}"));
    bad.extend(log.lines().into_iter().map(|l| format!("建注册表（标签）：{l}")));
    drop(log);
    let jars = modjar::get();
    let r = world::reg();
    let vanilla = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar）");
    let jar = Jar::open(&vanilla).unwrap_or_else(|e| panic!("打不开原版 jar：{e}")).with_mods(jars);

    // ---- 方块状态：每个方块都有文件，条件里的属性和值都对得上，每个状态都选中模型 ----
    let blocks: Vec<&world::blocks::Block> = r.blocks.iter().filter(|b| b.name.starts_with("mcwwindows:")).collect();
    assert_eq!(blocks.len(), 346, "窗户模组应注册 346 个方块");
    let mut used: BTreeSet<String> = BTreeSet::new();
    for b in &blocks {
        let path = b.name.trim_start_matches("mcwwindows:");
        let file = format!("assets/mcwwindows/blockstates/{path}.json");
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

    // ---- 物品模型定义：每个物品都有，指向的模型能烘出来 ----
    let items: Vec<&world::blocks::Item> = r.items.iter().filter(|i| i.name.starts_with("mcwwindows:")).collect();
    for i in &items {
        match resource::item_model(&jar, i.name) {
            Some(m) => {
                used.insert(m);
            }
            None => bad.push(format!("物品 {}：没有物品模型定义，或者写法不认识", i.name)),
        }
    }

    // ---- 模型：jar 里每个模型文件的键都认得；用到的模型烘出来有面、没有缺失贴图、没有警告 ----
    let model_files = jars.by_mod("mcwwindows").unwrap().list("assets/mcwwindows/models/");
    assert!(!model_files.is_empty(), "jar 里应有模型文件");
    for f in &model_files {
        let Some(v) = json(jars, f) else {
            bad.push(format!("模型 {f} 读不出来"));
            continue;
        };
        unknown_keys(&v, &MODEL_KEYS, &format!("模型 {f}"), &mut bad);
        if let Some(t) = v.get("render_type")
            && !t.as_str().is_some_and(|t| RENDER_TYPES.contains(&t) || t.strip_prefix("minecraft:").is_some_and(|t| RENDER_TYPES.contains(&t)))
        {
            bad.push(format!("模型 {f}：render_type {t} 不认识"));
        }
        for e in v["elements"].as_array().into_iter().flatten() {
            unknown_keys(e, &ELEMENT_KEYS, &format!("模型 {f} 的元素"), &mut bad);
            if e.get("rotation").is_some() {
                unknown_keys(&e["rotation"], &ROTATION_KEYS, &format!("模型 {f} 的元素旋转"), &mut bad);
            }
            for (_, face) in e["faces"].as_object().into_iter().flatten() {
                unknown_keys(face, &FACE_KEYS, &format!("模型 {f} 的面"), &mut bad);
            }
        }
        for (k, t) in v["textures"].as_object().into_iter().flatten() {
            if !t.is_string() {
                bad.push(format!("模型 {f}：贴图键 {k} 的写法 {t} 不认识"));
            }
        }
    }
    for m in &used {
        // 平面物品不走元素烘焙（游戏里按 layer0 的贴图挤出厚度）：查贴图在不在
        if let Some(layer0) = generated_layer0(&jar, m) {
            match layer0 {
                Some(t) if jar.another().texture(t.trim_start_matches("minecraft:")).is_ok() => {}
                Some(t) => bad.push(format!("平面物品模型 {m}：layer0 的贴图 {t} 找不到")),
                None => bad.push(format!("平面物品模型 {m}：没有 layer0")),
            }
            continue;
        }
        let log = Capture::start();
        let faces = resource::bake_model(&jar, m, 0, 0, false);
        bad.extend(log.lines().into_iter().map(|l| format!("烘焙模型 {m}：{l}")));
        // 父链里一个元素也没有的（原版 block/air，收起的百叶窗下半格用它）本来就什么也不画
        let has_elements = chain(&jar, m).iter().any(|v| v["elements"].as_array().is_some_and(|e| !e.is_empty()));
        if faces.is_empty() && has_elements {
            bad.push(format!("模型 {m}：有元素，烘出来却没有面"));
        }
        if faces.is_empty() && !has_elements && m != "minecraft:block/air" {
            bad.push(format!("模型 {m}：父链里没有元素，也不是平面物品"));
        }
        let missing = faces.iter().filter(|f| f.texture == MISSING).count();
        if missing > 0 {
            bad.push(format!("模型 {m}：{missing} 个面是缺失贴图"));
        }
    }

    // ---- 战利品表和配方：建规则表不写警告；每个方块空手挖都掉东西；配方多出 353 条 ----
    let log = Capture::start();
    let rules = build(jars);
    bad.extend(log.lines().into_iter().map(|l| format!("建规则表：{l}")));
    drop(log);
    let plain = build(&Jars::empty());
    let added = rules.book.len() - plain.book.len();
    // 用到本项目砍掉的原版物品（minecraft: 命名空间、注册表里没有）的配方不加载（design.md D9），其余都应加进来
    let recipe_files = jars.by_mod("mcwwindows").unwrap().list("data/mcwwindows/recipe/");
    let mut cut = 0;
    for f in &recipe_files {
        let v = json(jars, f).unwrap_or_else(|| panic!("配方 {f} 读不出来"));
        let mut ids: Vec<&str> = v["key"].as_object().into_iter().flatten().filter_map(|(_, x)| x.as_str()).collect();
        ids.extend(v["ingredients"].as_array().into_iter().flatten().filter_map(Value::as_str));
        ids.extend(v["result"]["id"].as_str());
        if ids.iter().any(|id| !id.starts_with('#') && id.starts_with("minecraft:") && r.item(id).is_none()) {
            cut += 1;
        }
    }
    if recipe_files.len() != 353 || added != 353 - cut {
        bad.push(format!("配方：jar 里有 {} 个，{cut} 个用到砍掉的原版物品，规则表应多 {} 条，实际多了 {added} 条", recipe_files.len(), 353 - cut));
    }
    let above = |_: i32| AIR;
    for b in &blocks {
        let mut random = || 0.5;
        let tool: Slot = None;
        if rules.drops(Loot { block: b.base, tool, above: &above, random: &mut random }).is_empty() {
            bad.push(format!("战利品表 mcwwindows:blocks/{}：空手挖掉什么也不掉", b.name.trim_start_matches("mcwwindows:")));
        }
    }

    println!("方块 {}、物品 {}、模型文件 {}、用到的模型 {}、配方 {}（不加载 {cut}）", blocks.len(), items.len(), model_files.len(), used.len(), recipe_files.len());
    assert!(bad.is_empty(), "窗户 jar 里有 {} 处不支持的写法：\n{}", bad.len(), bad.join("\n"));
}
