//! 场景测试：mod-loading 的「游戏装载的模组列表」（openspec 变更 mod-event-bus，specs/mod-loading/spec.md）。
//!
//! 其余 mod-loading 场景在 `crates/sim/tests/scenario_mod_loading.rs`。

use modtest::RulesDir;

// mod-loading / 游戏装载的模组列表 / 列表里有 InControl
#[test]
fn list_has_incontrol() {
    let n = modlist::ALL.iter().filter(|m| m.id == "incontrol").count();
    assert_eq!(n, 1, "游戏的模组列表里应有且只有一个 id 为 incontrol 的模组，列表是 {:?}", modlist::ALL.iter().map(|m| m.id).collect::<Vec<_>>());
}

// mod-loading / 游戏装载的模组列表 / 游戏的列表能通过检查
#[test]
fn game_list_passes_check() {
    let d = RulesDir::new();
    let r = modapi::build(modlist::ALL, &modapi::Env { rules_dir: d.path().to_path_buf() });
    assert!(r.is_ok(), "游戏的模组列表应通过启动检查：{:?}", r.err());
}
