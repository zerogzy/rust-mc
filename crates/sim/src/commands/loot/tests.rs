//! 只看数据，不要世界的部分；掷出来什么在 `tests/scenario_commands_loot.rs`。

use super::*;

#[test]
fn recipes_without_packs() {
    let loot = Loot::default();
    let all = loot.recipes();
    assert_eq!(all.get("minecraft:stick"), Some(&1));
    // 复制地图能放 1～8 张空地图，配方书里有 8 条
    assert_eq!(all.get("minecraft:map_cloning"), Some(&8));
    // 特殊配方学不会
    assert_eq!(all.get("minecraft:firework_rocket"), None);
    let mut by: Vec<_> = crafted_by("minecraft:stick").collect();
    by.sort_unstable();
    assert_eq!(by, ["minecraft:stick", "minecraft:stick_from_bamboo_item"]);
    assert_eq!(crafted_by("minecraft:bedrock").count(), 0);
}

#[test]
fn vanilla_enchantments_are_not_registered() {
    assert!(!Loot::default().registered("minecraft:sharpness"));
}
