//! 只按物品名就能知道的穿戴规则：穿哪一格、能不能放进饰品格。画法和姿态在 `client` 的 `warborn`。

use crate::extra;
use world::BlockId;
use world::warborn::{self as wb, Piece};

pub fn piece(id: BlockId) -> Option<&'static Piece> {
    wb::piece(sim::item::name(id))
}

pub fn is_binocular(id: BlockId) -> bool {
    sim::item::name(id) == wb::BINOCULAR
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
    piece(id).map(|p| p.slot).or(straw_hat(id).map(|_| 3)).or(sim::food::bc::armor(id).map(|a| a.0))
}

/// 森罗酒馆的彩灯串（StringLightsBlockItem.getEquipmentSlot = CHEST：能放进胸甲格，右键还是放方块）。
pub fn string_lights(id: BlockId) -> bool {
    sim::item::name(id).starts_with("string_lights_")
}

/// 能穿进第 k 个盔甲格。
pub fn fits_armor(k: usize, id: BlockId) -> bool {
    armor_slot(id) == Some(k) || k == 2 && string_lights(id)
}

/// WarBorn 新加的饰品格各放什么（data/curios/tags/item/*.json）；背上还能放电子战背包。
pub fn fits_extra(slot: &str, id: BlockId) -> bool {
    let n = sim::item::name(id);
    match slot {
        extra::BACK => wb::is_reb(n),
        extra::ARMS => n == "arm_bandage",
        extra::LEGS => n == "leg_bandage",
        extra::HOOD => n.starts_with("ghillie_helmet_"),
        extra::TOP => n.starts_with("ghillie_body_"),
        extra::PANTS => n.starts_with("ghillie_legs_"),
        _ => false,
    }
}
