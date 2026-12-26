//! 试点数据包 Factory Mechanics 1.0.1（openspec 变更 vanilla-commands，任务 3.4）。
//!
//! 读本机 `run/mods/factory-mechanics-1.0.1.jar`（只读，不进仓库；缺了直接失败，所以在 `tools/ci/test.ps1` 的本机清单里）。
//! 每个函数缺什么的清单：`cargo test -p sim --test integration_mods -- jar_factory_mechanics:: --nocapture`，输出贴在变更目录的 `gaps.md` 里。

use modtest::modjar::pack::Pack;
use sim::commands::Commands;
use sim::hooks::Hooks;
use std::collections::BTreeMap;
use std::path::Path;

/// 能力 commands-functions / 缺口清单 / Factory Mechanics
#[test]
fn every_function_parses() {
    modtest::install_test_mods();
    let jar = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录").join("run/mods/factory-mechanics-1.0.1.jar");
    let pack = Pack::open(&jar).unwrap_or_else(|e| panic!("{e}；从 rust-mc-wt\\jars\\ 复制到本 worktree 的 run/mods/"));
    let files = pack.data("function", ".mcfunction").count();
    assert_eq!(files, 196, "jar 里的函数文件数");

    let hooks = Hooks::default();
    let mut c = Commands::new(None, &hooks);
    c.load_packs(&[pack], &hooks);
    assert!(c.failed().is_empty(), "解析不过的 {} 个：{:#?}", c.failed().len(), c.failed());
    assert_eq!(c.functions().len(), 196);

    // 每个缺口有哪些函数用到，和每个函数缺什么
    let mut by_gap: BTreeMap<&str, usize> = BTreeMap::new();
    for g in c.gaps().values().flatten() {
        *by_gap.entry(g).or_default() += 1;
    }
    println!("## 缺什么（几个函数用到）\n");
    let mut list: Vec<_> = by_gap.iter().collect();
    list.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (g, n) in &list {
        println!("- {g}：{n}");
    }
    println!("\n## 每个函数\n");
    for f in c.functions() {
        match c.gaps().get(&f) {
            Some(g) => println!("- `{f}`：{}", g.join("、")),
            None => println!("- `{f}`：不缺"),
        }
    }
    // jar 里用到的 `item modify`、`loot` 引擎还没有，清单里不能没有
    for want in ["命令 item", "命令 loot"] {
        assert!(by_gap.contains_key(want), "清单里没有 {want}：{by_gap:#?}");
    }
    // 展示实体、掉落物、实体和方块的 NBT、`nbt=` 已经有了（commands-entity-data），不能再列为缺
    for have in ["实体 minecraft:item_display", "实体 minecraft:item", "实体的 NBT", "方块的 NBT", "选择器的 nbt="] {
        assert!(!by_gap.keys().any(|g| *g == have || g.starts_with(&format!("{have} "))), "还列着 {have}：{by_gap:#?}");
    }
}
