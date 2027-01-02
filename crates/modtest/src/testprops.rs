//! 登记防火、附魔值和修理材料用的测试物品。

use sim::hooks::Registrar;
use world::blocks::{ArmorProps, ItemProps};

pub(super) fn register(r: &mut Registrar) {
    r.item("alloy_ingot", ItemProps::of().fire_resistant());
    let helmet = ArmorProps { slot: 3, defense: 1.0, toughness: 0.0, knockback_resistance: 0.0, equip_sound: None };
    r.item("alloy_helmet", ItemProps::of().durability(100).armor(helmet).enchantable(15).repairable("rmc_test_a:alloy_ingot").fire_resistant());
    r.item("plank_blade", ItemProps::of().durability(100).enchantable(5).repairable("#minecraft:planks"));
    r.item("plain_blade", ItemProps::of().durability(100));
}
