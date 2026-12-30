//! 能穿的东西（openspec 变更 warbornrenewed-mod D2，规格 mod-armor）：穿哪一格、多少护甲、穿上什么声音。
//! 模组的登记在物品属性里（`ItemProps::armor`）。

use crate::components;
use crate::item::Stack;
use world::BlockId;
use world::blocks::{ArmorProps, reg};

/// 这件东西的护甲数值，不是护甲的是 None。
pub fn armor(id: BlockId) -> Option<ArmorProps> {
    reg().item_of(id)?.armor
}

/// 组件 `equippable` 说的格子（`EquipmentSlot` 的名字）。
pub fn equip_slot(s: &Stack) -> Option<String> {
    Some(components::get(s, EQUIPPABLE)?.as_compound()?.get("slot")?.as_str()?.to_string())
}

/// 右键能换到身上（`Equippable.swappable`，不写是能）。
pub fn swappable(s: &Stack) -> bool {
    components::get(s, EQUIPPABLE).is_some_and(|t| t.as_compound().is_some_and(|c| c.get("swappable").is_none_or(|v| v.as_i64() != 0)))
}

const EQUIPPABLE: &str = "minecraft:equippable";
