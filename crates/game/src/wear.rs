//! 只按物品就能知道的穿戴规则：穿哪一格、是不是举着看的。画法在 `client` 的 `outfit`。

use world::BlockId;

/// 按住右键举着看的（`ItemProps::spyglass`）。
pub fn is_spyglass(id: BlockId) -> bool {
    world::blocks::reg().item_of(id).is_some_and(|i| i.spyglass)
}

/// 穿哪个盔甲格（3 头、2 胸、1 腿）。
pub fn armor_slot(id: BlockId) -> Option<usize> {
    sim::armor::armor(id).map(|a| a.slot)
}

/// 绑定诅咒这类，穿上就脱不下来（`EnchantmentEffectComponents.PREVENT_ARMOR_CHANGE`）。创造模式由调用方放行。
pub fn bound(s: &sim::item::Slot, lv: &sim::level::Level) -> bool {
    use sim::{enchantment_helper::on_item, mob::monster::EquipmentSlot};
    s.clone().is_some_and(|s| on_item(&s, &lv.enchantments, EquipmentSlot::Chest).iter().any(|h| h.enchantment.works.prevent_armor_change))
}

/// 能穿进第 k 个盔甲格。
pub fn fits_armor(k: usize, id: BlockId) -> bool {
    armor_slot(id) == Some(k)
}
