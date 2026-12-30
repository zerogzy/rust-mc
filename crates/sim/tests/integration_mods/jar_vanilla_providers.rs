//! 场景测试：官方 26.3 jar 里自带的数值提供器（openspec 变更 commands-chat，specs/commands-chat/spec.md「数值提供器」）。
//! 别的场景在 `scenario/compute.rs`；这个文件要读那个 jar，没有就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。

use modtest::commandhost::{CommandGame, text};
use sim::commands::Commands;
use sim::commands::packs::Packs;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// 执行一行，要成功。得到返回值和反馈的字。
fn go(g: &mut CommandGame, line: &str) -> (i32, String) {
    let o = g.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!((o.results.len(), o.feedback.len()), (1, 1), "{line}：{:?} {:?}", o.results, o.feedback);
    assert!(o.results[0].0, "{line} 没有成功：{:?}", o.results);
    (o.results[0].1, text(&o.feedback[0]))
}

/// 本机的 26.3 客户端 jar，位置照 `assets::find_jar`（sim 的测试没有依赖 assets），只认 26.3。
fn jar() -> PathBuf {
    let dirs = [("USERPROFILE", "horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"), ("APPDATA", ".minecraft/versions/26.3/26.3.jar")];
    let list: Vec<PathBuf> = dirs.iter().filter_map(|(k, p)| Some(PathBuf::from(std::env::var_os(k)?).join(p))).collect();
    list.iter().find(|p| p.is_file()).cloned().unwrap_or_else(|| panic!("找不到官方 26.3 客户端 jar，这组测试必须有它，找过 {list:?}"))
}

// commands-chat / 数值提供器 / 原版自带的
#[test]
fn jar_vanilla_providers() {
    let mut g = CommandGame::new();
    let mut packs = Packs::open(None, None).with_jar(Some(jar()));
    g.commands = Commands::with_packs(packs.clone(), &g.host.game.hooks);
    // 名字照 `ContextFloatProviders`、`ContextIntProviders` 里的 `createKey`
    let floats = ["brewing/speed_default", "cooking/fast_speed_multiplier", "cooking/normal_speed_multiplier", "cooking/speed_default"];
    let ints = [
        "brewing/uses_default",
        "compostable/always_add_one",
        "compostable/low",
        "compostable/low_medium",
        "compostable/medium",
        "compostable/medium_high",
        "cooking/fast_burn_time_reduction_factor",
        "cooking/normal_burn_time_reduction_factor",
        "cooking/time_bamboo",
        "cooking/time_blaze_rod",
        "cooking/time_boats",
        "cooking/time_coal",
        "cooking/time_coal_block",
        "cooking/time_dried_kelp_block",
        "cooking/time_dry_plants",
        "cooking/time_hanging_signs",
        "cooking/time_lava_bucket",
        "cooking/time_roots",
        "cooking/time_wood_blocks",
        "cooking/time_wood_items_extra_small",
        "cooking/time_wood_items_large",
        "cooking/time_wood_items_small",
        "cooking/time_wood_slabs",
        "cooking/time_wool",
        "cooking/time_wool_carpets",
        "cooking/time_wool_slabs",
    ];
    assert_eq!((floats.len(), ints.len()), (4, 26));
    let full = |names: &[&str]| names.iter().map(|n| format!("minecraft:{n}")).collect::<BTreeSet<_>>();
    let [f, i] = g.commands.providers().map(|v| v.into_iter().map(String::from).collect::<BTreeSet<_>>());
    assert_eq!(f, full(&floats));
    assert_eq!(i, full(&ints));

    // 算几个：引用谓词 `block/fast_cooking` 的，和看堆肥桶 `level` 的。引擎还没有烟熏炉、高炉，只测得到不成立的那边
    g.ok("setblock 3 64 2 minecraft:furnace");
    g.ok("setblock 4 64 2 minecraft:composter[level=0]");
    let one = "command.compute.result.named.exact(minecraft:cooking/speed_default, 1)".to_string();
    assert_eq!(go(&mut g, "compute block 3 64 2 float cooking/speed_default"), (1, one));
    // 4001 / 1
    assert_eq!(go(&mut g, "compute block 3 64 2 integer cooking/time_dried_kelp_block").0, 4001);
    // 空的堆肥桶一定加一层
    assert!((0..50).all(|_| go(&mut g, "compute block 4 64 2 integer compostable/low").0 == 1));

    // `vanilla` 包停用了就没有
    packs.set(Vec::new());
    let off = Commands::with_packs(packs, &g.host.game.hooks);
    assert_eq!(off.providers(), [Vec::<&str>::new(), Vec::new()]);
}
