//! 桶：里面是什么、几份，放在地上的桶是哪个状态。

use crate::util::*;
use modapi::{BlockId, reg};

pub const PLACED: &str = "farmers_dislikes:placed_bucket";

/// 桶里是什么、几份：(内容, 份数)。不是桶返回 None。
pub fn contents(name: &str) -> Option<(&'static str, u32)> {
    Some(match name {
        "bucket" => ("empty", 0),
        "milk_bucket" => ("milk", 3),
        "water_bucket" => ("water", 3),
        "lava_bucket" => ("lava", 3),
        "powder_snow_bucket" => ("powder_snow", 3),
        "farmers_dislikes:partial_milk_bucket_1" => ("milk", 1),
        "farmers_dislikes:partial_milk_bucket_2" => ("milk", 2),
        "farmers_dislikes:partial_water_bucket_1" => ("water", 1),
        "farmers_dislikes:partial_water_bucket_2" => ("water", 2),
        _ => return None,
    })
}

/// 装着 `n` 份 `content` 的桶叫什么。
pub fn name(content: &str, n: u32) -> &'static str {
    match (content, n) {
        (_, 0) => "bucket",
        ("milk", 1) => "farmers_dislikes:partial_milk_bucket_1",
        ("milk", 2) => "farmers_dislikes:partial_milk_bucket_2",
        ("milk", _) => "milk_bucket",
        ("water", 1) => "farmers_dislikes:partial_water_bucket_1",
        ("water", 2) => "farmers_dislikes:partial_water_bucket_2",
        ("water", _) => "water_bucket",
        ("lava", _) => "lava_bucket",
        _ => "powder_snow_bucket",
    }
}

/// 放在地上的桶 → (内容, 份数)。
pub fn placed(id: BlockId) -> Option<(&'static str, u32)> {
    is(id, PLACED).then(|| (reg().get(id, "content").unwrap_or("empty"), num(id, "level")))
}

pub fn placed_id(content: &str, n: u32) -> BlockId {
    let b = base(PLACED);
    if n == 0 { b } else { set_num(reg().with(b, "content", content), "level", n) }
}
