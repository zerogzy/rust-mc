//! 生物手里、掉出来要用的物品，底层没有的。
//!
//! 照抄原版 26.3 net/minecraft/world/item/Items.java 的 `BOW`、`ARROW`
//! 改动：玩家还不能拉弓（debt.md），弓只有耐久和当燃料的刻数。

use modapi::{ItemProps, Registrar};

/// 弓的物品名。
pub const BOW: &str = "minecraft:bow";
/// 箭的物品名。
pub const ARROW: &str = "minecraft:arrow";

pub fn register(r: &mut Registrar) {
    // Item.Properties().cookingFuel(COOKING_TIME_WOOD_ITEMS_SMALL).durability(384)
    let bow = r.item("bow", ItemProps::of().durability(384).cooking_fuel(300));
    let arrow = r.item("arrow", ItemProps::of());
    r.combat_tab_accept(bow);
    r.combat_tab_accept(arrow);
}
