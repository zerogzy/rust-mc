//! jar 覆盖测试（openspec 变更 mod-item-blockentity，任务 3.4，照 `mods/mcwwindows/tests/integration/jar_coverage.rs` 的做法）：
//! 把 Spooky Foods jar 里每个物品模型定义、每个模型、每张贴图、每个配方都解析一遍，列出不支持的写法。
//! 一条也没有才算过；有的话测试失败，逐条列出来。
//!
//! - 模组 jar 表扫仓库的 `run/mods/`（只读），找不到 jar 直接失败；装成全局的（`modjar::install`），再装带本模组的全局注册表。
//! - 原版 jar 用 `assets::find_jar(None)` 找本机的（`item/generated` 这类父模型在里面），找不到就失败。
//! - 一个测试函数里按顺序做完（日志收集是全进程的）。

use assets::Jar;
use modtest::modjar::{self, Jars};
use modtest::sim::rules::build;
use serde_json::Value;
use world::log::Capture;

/// jar 的文件名（不随程序分发）。
const JAR: &str = "ls_spooky_foods-1.0.3-neoforge-26.3.jar";

/// 仓库 `run/mods/` 里的本模组 jar；不在时 panic，写明要放到哪里。
fn jar_path() -> std::path::PathBuf {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    let p = root.join("run").join("mods").join(JAR);
    assert!(p.is_file(), "缺 Spooky Foods 的 jar：把 {JAR} 放到仓库的 run/mods 目录里（jar 不随程序分发，找的是 {}）", p.display());
    p
}

fn json(jars: &Jars, name: &str) -> Option<Value> {
    let b = jars.by_mod("ls_spooky_foods")?.read(name)?;
    serde_json::from_slice(modjar::strip_bom(&b)).ok()
}

#[test]
fn every_jar_file_parses() {
    let p = jar_path();
    let mut jars = Jars::scan(p.parent().unwrap()).unwrap_or_else(|e| panic!("扫 run/mods 失败：{e}"));
    jars.check(&["ls_spooky_foods"], &[("ls_spooky_foods", ls_spooky_foods::VERSION)]);
    assert!(jars.by_mod("ls_spooky_foods").is_some(), "run/mods 里应认出 Spooky Foods");
    let mut bad: Vec<String> = Vec::new();

    let log = Capture::start();
    modjar::install(jars).unwrap_or_else(|e| panic!("装不上模组 jar 表：{e}"));
    modtest::install_mods(&[&ls_spooky_foods::MOD]).unwrap_or_else(|e| panic!("装不上带 Spooky Foods 的注册表：{e}"));
    bad.extend(log.lines().into_iter().map(|l| format!("建注册表：{l}")));
    drop(log);
    let jars = modjar::get();
    let r = world::reg();
    let vanilla = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar）");
    let jar = Jar::open(&vanilla).unwrap_or_else(|e| panic!("打不开原版 jar：{e}")).with_mods(jars);

    // ---- 物品模型定义：每个物品都有，指向的模型是平面物品，layer0 的贴图找得到 ----
    let items: Vec<&world::blocks::Item> = r.items.iter().filter(|i| i.name.starts_with("ls_spooky_foods:")).collect();
    assert_eq!(items.len(), 14, "Spooky Foods 应注册 14 个物品");
    for i in &items {
        let Some(m) = assets::resource::item_model(&jar, i.name) else {
            bad.push(format!("物品 {}：没有物品模型定义，或者写法不认识", i.name));
            continue;
        };
        let Some(v) = m.split_once(':').and_then(|(ns, path)| json(jars, &format!("assets/{ns}/models/{path}.json"))) else {
            bad.push(format!("物品 {}：模型 {m} 不在 jar 里或读不出来", i.name));
            continue;
        };
        if !v["parent"].as_str().is_some_and(|p| matches!(p.trim_start_matches("minecraft:"), "item/generated" | "item/handheld")) {
            bad.push(format!("模型 {m}：父模型 {} 不是平面物品", v["parent"]));
        }
        match v["textures"]["layer0"].as_str() {
            Some(t) if jar.another().texture(t.trim_start_matches("minecraft:")).is_ok() => {}
            Some(t) => bad.push(format!("模型 {m}：layer0 的贴图 {t} 找不到")),
            None => bad.push(format!("模型 {m}：没有 layer0")),
        }
    }

    // ---- 语言：每个物品和物品页都有英文名字 ----
    let lang = json(jars, "assets/ls_spooky_foods/lang/en_us.json").expect("jar 里应有 en_us.json");
    for i in &items {
        let key = format!("item.{}", i.name.replace(':', "."));
        if !lang[key.as_str()].is_string() {
            bad.push(format!("语言：没有 {key}"));
        }
    }
    if !lang["item_group.ls_spooky_foods.spooky_foods"].is_string() {
        bad.push("语言：没有物品页标题 item_group.ls_spooky_foods.spooky_foods".into());
    }

    // ---- 配方：建规则表不写警告；jar 里每个配方都加进来（用到本项目砍掉的原版物品的除外） ----
    let log = Capture::start();
    let rules = build(jars);
    bad.extend(log.lines().into_iter().map(|l| format!("建规则表：{l}")));
    drop(log);
    let plain = build(&Jars::empty());
    let added = rules.book.len() - plain.book.len();
    let recipe_files = jars.by_mod("ls_spooky_foods").unwrap().list("data/ls_spooky_foods/recipe/");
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
    if recipe_files.len() != 15 || added != 15 - cut {
        bad.push(format!("配方：jar 里有 {} 个，{cut} 个用到砍掉的原版物品，规则表应多 {} 条，实际多了 {added} 条", recipe_files.len(), 15 - cut));
    }

    println!("物品 {}、配方 {}（不加载 {cut}）", items.len(), recipe_files.len());
    assert!(bad.is_empty(), "Spooky Foods jar 里有 {} 处不支持的写法：\n{}", bad.len(), bad.join("\n"));
}
