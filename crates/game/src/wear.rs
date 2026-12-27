//! 只按物品就能知道的穿戴规则：穿哪一格、是不是举着看的。画法在 `client` 的 `outfit`。

use world::BlockId;

/// 按住右键举着看的（`ItemProps::spyglass`）。
pub fn is_spyglass(id: BlockId) -> bool {
    world::blocks::reg().item_of(id).is_some_and(|i| i.spyglass)
}

/// 森罗的草帽（StrawHatItem：头盔，农夫材质，护甲 3）：Some(带花)。
pub fn straw_hat(id: BlockId) -> Option<bool> {
    match sim::item::name(id) {
        "straw_hat" => Some(false),
        "straw_hat_flower" => Some(true),
        _ => None,
    }
}

/// 穿哪个盔甲格（3 头、2 胸、1 腿）。
pub fn armor_slot(id: BlockId) -> Option<usize> {
    sim::armor::armor(id).map(|a| a.slot)
}

/// 森罗酒馆的彩灯串（StringLightsBlockItem.getEquipmentSlot = CHEST：能放进胸甲格，右键还是放方块）。
pub fn string_lights(id: BlockId) -> bool {
    sim::item::name(id).starts_with("string_lights_")
}

/// 能穿进第 k 个盔甲格。
pub fn fits_armor(k: usize, id: BlockId) -> bool {
    armor_slot(id) == Some(k) || k == 2 && string_lights(id)
}
