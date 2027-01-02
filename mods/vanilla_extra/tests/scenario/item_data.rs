use crate::banners::stack;
use modtest::sim::anvil::forge;
use modtest::sim::item::Stack;

// item-data / 铁砧的修理材料看组件 / 原来修不了的原版盔甲
#[test]
fn 原来修不了的原版盔甲() {
    for (item, damage, material, left) in [
        ("leather_helmet", 40, "leather", 27),
        ("chainmail_helmet", 100, "iron_ingot", 59),
        ("turtle_helmet", 200, "turtle_scute", 132),
    ] {
        let worn = Stack { damage, ..stack(item, 1) };
        let got = forge(Some(worn.clone()), Some(stack(material, 1)), "", "");
        assert_eq!(got, (Some(Stack { damage: left, ..worn }), 1), "{item}");
    }
    let leather = Stack { damage: 40, ..stack("leather_helmet", 1) };
    assert_eq!(forge(Some(leather), Some(stack("iron_ingot", 1)), "", ""), (None, 0));
}

// item-data / 铁砧的修理材料看组件 / 原来修得了的照旧
#[test]
fn 原来修得了的照旧() {
    for (item, material) in [
        ("wooden_sword", "oak_planks"),
        ("stone_sword", "cobblestone"),
        ("copper_sword", "copper_ingot"),
        ("iron_sword", "iron_ingot"),
        ("golden_sword", "gold_ingot"),
        ("diamond_sword", "diamond"),
        ("copper_helmet", "copper_ingot"),
        ("iron_helmet", "iron_ingot"),
        ("golden_helmet", "gold_ingot"),
        ("diamond_helmet", "diamond"),
        ("shield", "oak_planks"),
        ("elytra", "phantom_membrane"),
    ] {
        let mut worn = stack(item, 1);
        let max = worn.durability();
        assert!(max >= 4, "{item} 有耐久");
        worn.damage = max / 2;
        let got = forge(Some(worn.clone()), Some(stack(material, 1)), "", "");
        assert_eq!(got, (Some(Stack { damage: max / 2 - max / 4, ..worn }), 1), "{item}");
    }
}
