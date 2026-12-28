//! 导出的表（`tables/`，格式和森罗厨房的一样）：方块、物品、串串配方、串和调料的样子。

use kaleidoscope_cookery::table::{Item, Row, Table};
use modapi::{BlockId, SoundType, StateView, reg};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

pub const NS: &str = "kaleidoscope_grilling:";

pub static TABLE: LazyLock<Table> = LazyLock::new(|| Table::parse(include_bytes!("../tables/blocks.json")));

/// 自己的物品、方块的全名。
pub fn full(path: &str) -> String {
    format!("{NS}{path}")
}

/// 自己的方块，默认状态。
pub fn base(path: &str) -> BlockId {
    let n = full(path);
    reg().default_of(&n).unwrap_or_else(|| panic!("没有方块 {n}"))
}

pub fn row(name: &str) -> &'static Row {
    TABLE.blocks.iter().find(|r| r.name == name).unwrap_or_else(|| panic!("表里没有方块 {name}"))
}

pub fn item(name: &str) -> Option<&'static Item> {
    let n = name.strip_prefix(NS)?;
    TABLE.items.iter().find(|i| i.name == n)
}

/// 自己拼的声音：烤架这些用厨房那种低一点的灯笼声，调料瓶一种。
pub fn own_sound(name: &str) -> SoundType {
    const BOTTLE: &str = "kaleidoscope_grilling:seasoning_bottle_place";
    match name {
        "seasoning_bottle" => SoundType { break_sound: BOTTLE, step: "block.glass.step", place: BOTTLE, hit: BOTTLE, volume: 1.0, pitch: 1.0 },
        _ => kaleidoscope_cookery::table::own_sound(name),
    }
}

/// 外形编号 → 盒子。
pub fn boxes(i: u16) -> &'static [modapi::Box6] {
    &TABLE.shapes[i as usize]
}

pub fn state_of(row: &Row, s: &StateView) -> [u16; 4] {
    row.state(s)
}

/// 一种串烤着、咬着的样子（整个模型名）。
#[derive(Default, Deserialize)]
pub struct Look {
    /// 翻一次、两次、三次、熟了、糊了。
    pub cook: Vec<String>,
    /// 咬了几口。
    pub bite: Vec<String>,
}

#[derive(Deserialize)]
pub struct Looks {
    /// 物品名（不带前缀）→ 样子。
    pub skewers: HashMap<String, Look>,
    /// 调料物品 → 瓶里两种颜色。
    pub spice: HashMap<String, [i32; 2]>,
}

pub static LOOKS: LazyLock<Looks> = LazyLock::new(|| serde_json::from_slice(include_bytes!("../tables/looks.json")).expect("tables/looks.json 是自己导出的"));
