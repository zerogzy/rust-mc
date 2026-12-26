//! 试点 jar 的切石机配方和方块战利品表（openspec 变更 mod-recipes-loot，任务 6.1，design.md D9）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装按各 jar 现场登记的方块和物品。
//!
//! 读本机 `run/mods/` 里 8 个 Macaw 的 jar（只读，不进仓库；缺了直接失败，所以在 `tools/ci/test.ps1` 的本机清单里）。这些模组还没有
//! Rust 移植版，测试按各 jar 的战利品表和配方现场登记同名的方块和物品，再建规则表核对。登记的只是名字，方块长什么样不管；
//! 表里看 `type` 属性的方块带上台阶的 `type`（bottom、top、double），看 `half` 的带上门的 `half`（lower、upper）。
//!
//! 数量是 2026-12-24 用脚本数的（design.md「Context」的表）。

use modtest::modjar::{self, Jars};
use serde_json::Value;
use sim::behavior::Plain;
use sim::hooks::{ModDef, Registrar};
use sim::rules::{Loot, Rules, build};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use world::blocks::{BlockProps, ItemProps, Property};
use world::log::Capture;
use world::{AIR, BlockId, reg};

/// jar 的文件名、modId、切石机配方几条、方块战利品表几张、其中双层台阶几种。
const PILOTS: [(&str, &str, usize, usize, usize); 8] = [
    ("mcw-bridges-3.1.2-mc26.3neoforge.jar", "mcwbridges", 68, 157, 0),
    ("mcw-doors-1.1.5-mc26.3neoforge.jar", "mcwdoors", 0, 294, 0),
    ("mcw-fences-1.2.1-mc26.3neoforge.jar", "mcwfences", 56, 198, 0),
    ("mcw-lights-1.1.5-mc26.3neoforge.jar", "mcwlights", 0, 145, 4),
    ("mcw-paths-1.1.1-mc26.3neoforge.jar", "mcwpaths", 304, 317, 52),
    ("mcw-roofs-2.3.3-mc26.3neoforge.jar", "mcwroofs", 388, 633, 5),
    ("mcw-stairs-1.0.2-mc26.3neoforge.jar", "mcwstairs", 144, 210, 0),
    ("mcw-trapdoors-1.1.5-mc26.3neoforge.jar", "mcwtrpdoors", 0, 224, 0),
];

fn mods_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录").join("run").join("mods")
}

fn json(b: &[u8], what: &str) -> Value {
    serde_json::from_slice(modjar::strip_bom(b)).unwrap_or_else(|e| panic!("{what} 不是 json：{e}"))
}

/// json 里出现的全部字符串值（不含键）。
fn strings<'v>(v: &'v Value, out: &mut Vec<&'v str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(l) => l.iter().for_each(|x| strings(x, out)),
        Value::Object(m) => m.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

/// 登记这个模组的 jar 里每张方块战利品表的方块，再登记战利品表和配方里提到的本模组的其他物品。
fn init(r: &mut Registrar) {
    let id = r.mod_id();
    let own = |f: &modjar::DataFile| f.namespace == id;
    let (tables, recipes) = (modjar::get().data_files("loot_table"), modjar::get().data_files("recipe"));
    let mut done = BTreeSet::new();
    let mut named = BTreeSet::new();
    for f in tables.iter().filter(|f| own(f)) {
        let Some(path) = f.path.strip_prefix("blocks/") else { continue };
        let text = String::from_utf8_lossy(&f.bytes);
        let mut props = BlockProps::of();
        if text.contains("block_state_property") {
            props = props.prop(Property::of("type", &["top", "bottom", "double"])).default_value("type", "bottom");
        }
        if text.contains("minecraft:match_block") {
            props = props.prop(Property::of("half", &["upper", "lower"])).default_value("half", "lower");
        }
        let b = r.block(path, props, Plain);
        r.block_item(b, ItemProps::of());
        done.insert(path.to_string());
    }
    for f in tables.iter().chain(&recipes).filter(|f| own(f)) {
        let v = json(&f.bytes, &f.path);
        let mut l = Vec::new();
        strings(&v["pools"], &mut l);
        strings(&v["result"], &mut l);
        named.extend(l.into_iter().filter_map(|s| s.strip_prefix(id)?.strip_prefix(':')).map(str::to_string));
    }
    for path in named.difference(&done) {
        r.item(path, ItemProps::of());
    }
}

/// 只留这 8 个 jar 的全局 jar 表，登记好它们的方块和物品，建规则表。返回规则表和建的时候写的日志。
fn setup() -> &'static (Rules, Vec<String>) {
    static DONE: OnceLock<(Rules, Vec<String>)> = OnceLock::new();
    DONE.get_or_init(|| {
        let dir = mods_dir();
        let missing: Vec<&str> = PILOTS.iter().map(|p| p.0).filter(|n| !dir.join(n).is_file()).collect();
        assert!(missing.is_empty(), "缺试点模组的 jar：把 {} 放到仓库的 run/mods 目录里（找的是 {}）", missing.join("、"), dir.display());
        let mut jars = Jars::scan(&dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
        jars.jars.retain(|j| PILOTS.iter().any(|p| p.0 == j.file_name));
        for p in PILOTS {
            assert!(jars.by_mod(p.1).is_some(), "{} 的 modId 应是 {}", p.0, p.1);
        }
        modjar::install(jars).expect("装模组 jar 表");
        let mods: Vec<ModDef> = PILOTS.iter().map(|p| ModDef { id: p.1, deps: &[], init }).collect();
        modtest::install_mods(&mods.iter().collect::<Vec<_>>()).unwrap_or_else(|e| panic!("登记试点 jar 的方块：{e}"));
        let log = Capture::start();
        let rules = build(modjar::get());
        (rules, log.lines())
    })
}

/// 材料写法（id、列表）里的 id；标签在这些 jar 的切石配方里没有，出现了就失败。
fn ingredient(v: &Value) -> Vec<&str> {
    let l = match v {
        Value::Array(l) => l.iter().filter_map(Value::as_str).collect(),
        v => vec![v.as_str().unwrap_or_else(|| panic!("材料写法 {v}"))],
    };
    assert!(l.iter().all(|s| !s.starts_with('#')), "切石配方的材料用了标签：{l:?}");
    l
}

// mod-recipes / 切石机配方 / Macaw 的 960 条
#[test]
fn macaw_stonecutting() {
    let (rules, log) = setup();
    let mut bad = Vec::new();
    let (mut total, mut loaded) = (0, 0);
    for (jar, id, want, ..) in PILOTS {
        let mut n = 0;
        for f in modjar::get().data_files("recipe").iter().filter(|f| f.jar == jar) {
            let name = format!("{}:{}", f.namespace, f.path);
            let v = json(&f.bytes, &name);
            if v["type"] != "minecraft:stonecutting" {
                continue;
            }
            n += 1;
            let from = ingredient(&v["ingredient"]);
            let to = v["result"]["id"].as_str().unwrap_or_else(|| panic!("{name} 没有产出"));
            let count = v["result"].get("count").map_or(1, |c| c.as_u64().unwrap());
            let missing: Vec<&str> = from.iter().chain([&to]).copied().filter(|s| reg().item(s).is_none()).collect();
            if !missing.is_empty() {
                if missing.iter().any(|s| !s.starts_with("minecraft:")) {
                    bad.push(format!("{name}：{missing:?} 没登记，又不是原版物品"));
                }
                continue;
            }
            loaded += 1;
            for i in from {
                if !rules.cut(reg().item(i).unwrap()).iter().any(|s| s.id == reg().item(to).unwrap() && s.count as u64 == count) {
                    bad.push(format!("{name}：切石机里 {i} 切不出 {count} 个 {to}"));
                }
            }
        }
        assert_eq!(n, want, "{id} 的切石机配方条数");
        total += n;
    }
    assert_eq!(total, 960);
    println!("切石机配方 {total} 条，用上 {loaded} 条，其余用到没收进来的原版物品");
    assert!(loaded > 0, "一条都没用上");
    bad.extend(log.iter().filter(|l| l.contains("stonecutting")).cloned());
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}

// mod-loot / 旧键不起作用 / Macaw 的战利品表
#[test]
fn macaw_block_loot() {
    let (rules, log) = setup();
    let mut bad = Vec::new();
    for (jar, id, _, want, want_double) in PILOTS {
        let (mut n, mut doubles, mut halves) = (0, 0, 0);
        for f in modjar::get().data_files("loot_table").iter().filter(|f| f.jar == jar) {
            let Some(path) = f.path.strip_prefix("blocks/") else { continue };
            n += 1;
            let v = json(&f.bytes, &f.path);
            let item = v["pools"][0]["entries"][0]["name"].as_str().unwrap_or_else(|| panic!("{id}:{path} 的表不是一条物品"));
            let block = reg().default_of(&format!("{}:{path}", f.namespace)).unwrap_or_else(|| panic!("{id}:{path} 没登记"));
            let mut states: Vec<BlockId> = vec![block];
            if reg().block(block).has("type") {
                doubles += 1;
                states.push(reg().with(block, "type", "double"));
            }
            // 门的表写的是 26.3 的新键：只有下半扇掉
            if reg().block(block).has("half") {
                halves += 1;
                let up = rules.drops(Loot { block: reg().with(block, "half", "upper"), tool: None, above: &|_| AIR, random: &mut || 0.5 });
                if !up.is_empty() {
                    bad.push(format!("{id}:{path}：上半扇不该掉东西"));
                }
            }
            for s in states {
                let got = rules.drops(Loot { block: s, tool: None, above: &|_| AIR, random: &mut || 0.5 });
                if !matches!(&got[..], [one] if one.count == 1 && Some(one.id) == reg().item(item)) {
                    let got: Vec<_> = got.iter().map(|s| (s.name(), s.count)).collect();
                    bad.push(format!("{id}:{path}：应掉 1 个 {item}，实际 {got:?}"));
                }
            }
        }
        assert_eq!((n, doubles), (want, want_double), "{id} 的方块战利品表张数、双层台阶种数");
        assert_eq!(halves, if id == "mcwdoors" { 294 } else { 0 }, "{id} 的表看 half 的张数");
    }
    bad.extend(log.iter().filter(|l| l.contains("战利品表")).cloned());
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}
