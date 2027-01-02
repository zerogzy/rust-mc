//! 场景测试：vanilla-extra-workstations（村民的工作方块）里要读官方 26.3 jar 的：掉落、合成、烧炼配方。
//! 找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。

use crate::vanilla_extra::game;
use crate::workstations::NAMES;
use modapi::IVec3;
use modtest::sim::item::Stack;
use modtest::sim::level::View;
use modtest::sim::rules::rules;
use modtest::{block, stack};
use std::collections::BTreeMap;
use std::path::PathBuf;
use world::blocks::reg;
use world::{AIR, BlockId};

fn jar() -> PathBuf {
    assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar")
}

/// 用 `tool` 挖掉一个 `name`，掉了什么。
fn dig(name: &str, tool: Option<&str>) -> Vec<(&'static str, u8)> {
    jar();
    let (mut g, _rules) = game();
    let p = IVec3::new(3, 64, 0);
    g.world.set(p, block(name));
    g.held = tool.map(|t| stack(t, 1));
    assert!(g.dig(p), "挖得掉 {name}");
    assert_eq!(g.world.block(p), AIR, "{name} 没了");
    g.drops().iter().map(|s| (s.name(), s.count)).collect()
}

// vanilla-extra-workstations / 挖掉和合成 / 掉自己
#[test]
fn each_drops_itself() {
    for name in NAMES {
        assert_eq!(dig(name, Some("iron_pickaxe")), [(name, 1)], "铁镐挖 {name}");
    }
}

// vanilla-extra-workstations / 挖掉和合成 / 要镐的
#[test]
fn stone_ones_need_a_pickaxe() {
    for name in ["smoker", "blast_furnace", "grindstone"] {
        assert_eq!(dig(name, None), [], "空手挖 {name}");
    }
    assert_eq!(dig("cartography_table", None), [("cartography_table", 1)], "空手挖制图台");
}

// world-recipes / 世界选用的配方 / 精确覆盖（官方 jar 补项也跟随原版包）
#[test]
fn jar_smoker_recipe_follows_vanilla_pack() {
    use modtest::sim::commands::{Commands, packs::Packs};
    let _ = game();
    let mut g = modtest::commandhost::CommandGame::new();
    g.write_pack("rmc-test-smoker", "data/minecraft/recipe/smoker.json",
        r#"{"type":"minecraft:crafting_shapeless","ingredients":["minecraft:gravel"],"result":{"id":"minecraft:stone"}}"#);
    let mut packs = Packs::open(Some(g.datapacks.clone()), None).with_jar(Some(jar()));
    let grid = ["", "oak_log", "", "oak_log", "furnace", "oak_log", "", "oak_log", ""]
        .map(|n| (!n.is_empty()).then(|| stack(n, 1)));
    for (order, smoker, stone) in [
        (vec!["file/rmc-test-smoker", "vanilla"], true, false),
        (vec!["vanilla", "file/rmc-test-smoker"], false, true),
        (vec!["file/rmc-test-smoker"], false, true),
        (vec![], false, false),
    ] {
        packs.set(order.into_iter().map(str::to_owned).collect());
        g.commands = Commands::with_packs(packs.clone(), &g.host.game.hooks);
        let rules = g.commands.world_rules();
        assert_eq!(rules.craft(&grid, 3), smoker.then(|| stack("smoker", 1)));
        assert_eq!(rules.craft(&[Some(stack("gravel", 1))], 1), stone.then(|| stack("stone", 1)));
    }
}

// vanilla-extra-workstations / 挖掉和合成 / 合成得出来
#[test]
fn craftable() {
    jar();
    let _ = game();
    let (log, plank, slab) = ("oak_log", "oak_planks", "oak_slab");
    let (iron, smooth) = ("iron_ingot", "smooth_stone");
    // 26.3 data/minecraft/recipe/<名字>.json 的 pattern
    #[rustfmt::skip]
    let table = [
        ("smoker", ["", log, "", log, "furnace", log, "", log, ""]),
        ("blast_furnace", [iron, iron, iron, iron, "furnace", iron, smooth, smooth, smooth]),
        ("cartography_table", ["paper", "paper", "", plank, plank, "", plank, plank, ""]),
        ("fletching_table", ["flint", "flint", "", plank, plank, "", plank, plank, ""]),
        ("smithing_table", [iron, iron, "", plank, plank, "", plank, plank, ""]),
        ("loom", ["string", "string", "", plank, plank, "", "", "", ""]),
        ("grindstone", ["stick", "stone_slab", "stick", plank, "", plank, "", "", ""]),
        ("lectern", [slab, slab, slab, "", "bookshelf", "", "", slab, ""]),
    ];
    for (name, pattern) in table {
        let grid = pattern.map(|n| if n.is_empty() { None } else { Some(stack(n, 1)) });
        assert_eq!(rules().craft(&grid, 3).map(|s: Stack| (s.name(), s.count)), Some((name, 1)), "合成 {name}");
    }
}

/// 官方 jar 里 `ty` 这种配方：材料 → (产出, 个数)。只留材料和产出引擎都有的；读到几条配方也返回。
fn recipes(ty: &str) -> (usize, BTreeMap<BlockId, (BlockId, u8)>) {
    let pack = modjar::pack::Pack::open(&jar()).unwrap_or_else(|e| panic!("{e}"));
    let (mut n, mut out) = (0, BTreeMap::new());
    for (id, file) in pack.data("recipe", ".json") {
        let bytes = pack.read(&file).unwrap_or_else(|| panic!("读不出 {file}"));
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{id}：{e}"));
        if v["type"] != ty {
            continue;
        }
        n += 1;
        let made = v["result"]["id"].as_str().unwrap_or_else(|| panic!("{id} 没有产出"));
        let count = v["result"]["count"].as_u64().unwrap_or(1) as u8;
        let from: Vec<&str> = match &v["ingredient"] {
            serde_json::Value::Array(a) => a.iter().map(|i| i.as_str().expect("材料是名字")).collect(),
            i => vec![i.as_str().unwrap_or_else(|| panic!("{id} 的材料不认识：{i}"))],
        };
        for i in from {
            assert!(!i.starts_with('#'), "{id} 的材料是标签 {i}，这个测试还不会读");
            if let (Some(a), Some(b)) = (reg().item(i), reg().item(made)) {
                assert_eq!(out.insert(a, (b, count)), None, "{i} 有两条 {ty} 配方");
            }
        }
    }
    (n, out)
}

// vanilla-extra-workstations / 烟熏炉和高炉 / 和原版的配方一致
#[test]
fn cooks_exactly_the_vanilla_recipes() {
    let _ = game();
    let mut wrong = Vec::new();
    for (furnace, ty, sample) in [("smoker", "minecraft:smoking", "beef"), ("blast_furnace", "minecraft:blasting", "raw_iron")] {
        let (n, want) = recipes(ty);
        assert!(n > 0 && want.contains_key(&stack(sample, 1).id), "前提：读到了 {ty} 的配方（{n} 条），里面有 {sample}");
        // 只比原版的物品：别的模组的矿（沉浸工程、通用机械的粗矿……）有它们自己的高炉配方，官方 jar 里没有
        for item in reg().items.iter().filter(|i| i.ident.namespace() == "minecraft") {
            let got = rules().cook_in(furnace, item.id).map(|(s, time)| (s.id, s.count, time));
            let want = want.get(&item.id).map(|&(id, count)| (id, count, 100));
            if got != want {
                let show = |r: Option<(BlockId, u8, i32)>| r.map(|(id, count, time)| format!("{count} 个 {}，{time} 刻", reg().full_id(id)));
                wrong.push(format!("{furnace} 烧 {}：应是 {:?}，是 {:?}", item.name, show(want), show(got)));
            }
        }
    }
    assert!(wrong.is_empty(), "{} 处不一样：\n{}", wrong.len(), wrong.join("\n"));
}
