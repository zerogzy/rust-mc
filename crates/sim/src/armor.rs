//! 能穿的东西（openspec 变更 warbornrenewed-mod D2，规格 mod-armor）：穿哪一格、多少护甲、穿上什么声音。
//! 模组的登记在物品属性里（`ItemProps::armor`）；森罗的草帽、屠宰工艺的衣服还在引擎里，数值写在这里。

use world::BlockId;
use world::blocks::{ArmorProps, reg};

const LEATHER: &str = "item.armor.equip_leather";

/// 这件东西的护甲数值，不是护甲的是 None。
pub fn armor(id: BlockId) -> Option<ArmorProps> {
    let own = |slot, defense| ArmorProps { slot, defense, toughness: 0.0, knockback_resistance: 0.0, equip_sound: Some(LEATHER) };
    let name = crate::item::name(id);
    // StrawHatItem：头盔，农夫材质，护甲 3
    if matches!(name, "straw_hat" | "straw_hat_flower") {
        return Some(own(3, 3.0));
    }
    // BCArmorMaterial：每件护甲 1、韧性 0
    if let Some((k, ..)) = crate::food::bc::armor(id) {
        return Some(own(k, 1.0));
    }
    reg().item_of(id)?.armor
}
