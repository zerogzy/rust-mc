//! 场景测试：vanilla-extra-workstations（村民的工作方块）里不装模组的那一半。这个测试程序里没有 `vanilla_extra`；
//! 装上以后的在 `mods/vanilla_extra/tests/scenario/workstations.rs`。

// vanilla-extra-workstations / 九种工作方块 / 不装就没有
#[test]
fn absent_without_the_mod() {
    modtest::install_test_mods();
    let r = world::blocks::reg();
    assert!(r.find("furnace").is_some() && r.find("minecraft:furnace").is_some(), "前提：这样查得到引擎有的");
    for name in ["smoker", "blast_furnace", "cartography_table", "fletching_table", "smithing_table", "loom", "grindstone", "lectern", "brewing_stand"] {
        for name in [name.to_string(), format!("minecraft:{name}")] {
            assert!(r.find(&name).is_none() && r.default_of(&name).is_none(), "不装模组不该有方块 {name}");
        }
    }
}
