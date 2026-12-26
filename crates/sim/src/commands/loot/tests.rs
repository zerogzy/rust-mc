//! 只看数据，不要世界的部分；掷出来什么在 `tests/scenario_commands_items.rs`。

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
    // 同一种产物，看材料是哪个配方
    assert_eq!(crafted_by("stick", &["oak_planks", "birch_planks"]), ["minecraft:stick"]);
    assert_eq!(crafted_by("stick", &["bamboo", "bamboo"]), ["minecraft:stick_from_bamboo_item"]);
    assert!(crafted_by("stick", &["oak_planks", "bamboo"]).is_empty());
    assert!(crafted_by("stick", &["oak_planks"]).is_empty());
    assert!(crafted_by("bedrock", &["stone"]).is_empty());
}

#[test]
fn vanilla_enchantments_are_not_registered() {
    assert!(!Loot::default().registered("minecraft:sharpness"));
}
