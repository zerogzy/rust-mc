//! 能穿的东西（openspec 变更 warbornrenewed-mod D2，规格 mod-armor）：穿哪一格、多少护甲、穿上什么声音。
//! 模组的登记在物品属性里（`ItemProps::armor`）。

use world::BlockId;
use world::blocks::{ArmorProps, reg};

/// 这件东西的护甲数值，不是护甲的是 None。
pub fn armor(id: BlockId) -> Option<ArmorProps> {
    reg().item_of(id)?.armor
}

/// 这一叠穿在第 `k` 个盔甲格，物品默认的护甲数值。穿错格子的没有；坏了的、自己写了修饰符组件的也没有，
/// 它写的另外加（[`crate::item_modifiers::changes`]）。
pub fn worn_in(s: &crate::item::Slot, k: usize) -> Option<ArmorProps> {
    let s = s.as_ref().filter(|s| crate::item_modifiers::has_defaults(s))?;
    armor(s.id).filter(|a| a.slot == k)
}

/// 身上护甲加起来（只算盔甲格里的：护甲的属性修饰符只对自己那个盔甲格生效）。
/// 原版属性的上下限：护甲 0..30、韧性 0..20、击退抗性 0..1。
pub fn guard(worn: &[crate::item::Slot]) -> crate::vitals::Guard {
    let mut g = crate::vitals::Guard::default();
    for (k, s) in worn.iter().enumerate() {
        if let Some(a) = worn_in(s, k) {
            g.armor += a.defense;
            g.toughness += a.toughness;
            g.knockback += a.knockback_resistance;
        }
    }
    g.armor = g.armor.clamp(0.0, 30.0);
    g.toughness = g.toughness.clamp(0.0, 20.0);
    g.knockback = g.knockback.clamp(0.0, 1.0);
    g.lower = worn[..2].iter().filter(|s| s.is_some()).count() as u8;
    g
}
