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

/// 能穿进第 k 个盔甲格。
pub fn fits_armor(k: usize, id: BlockId) -> bool {
    armor_slot(id) == Some(k)
}
