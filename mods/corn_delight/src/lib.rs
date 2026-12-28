//! 玉米乐事（Corn Delight）的移植：两格高的玉米、野玉米、玉米片拼盘、爆米花桶和玉米做的吃的
//! （openspec 变更 farmersdelight-mod，`specs/corn-delight`）。
//!
//! 方块、外形、物品在 `tables/`（`tools/乐事导出/导出.py` 写的）；锅、砧板、宴席、吃的效果用农夫乐事公开的。

/// 自带的贴图、模型、文字、配方、掉落表。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

mod blocks;
pub mod corn;
mod views;

use farmersdelight::items::{Meal, food_props, tabs};
use farmersdelight::table::{Row, Table};
use modapi::{ItemBehaviour, ItemKey, ModDef, Registrar};
use std::sync::LazyLock;

pub const NS: &str = "corn_delight:";

pub static MOD: ModDef = ModDef { id: "corn_delight", deps: &["farmersdelight"], init };

pub static TABLE: LazyLock<Table> = LazyLock::new(|| Table::parse(include_bytes!("../tables/blocks.json")));

/// 玉米芯烟斗：能戴在头上（CobPipeItem.getEquipmentSlot）。
struct Pipe;

impl ItemBehaviour for Pipe {
    fn can_equip(&self, slot: usize) -> bool {
        // 脚、腿、胸、头从 0 数
        slot == 3
    }
}

fn init(r: &mut Registrar) {
    let rows: &'static [Row] = &TABLE.blocks;
    let blocks = blocks::register(r, rows);
    let mut list: Vec<(&'static str, ItemKey)> = Vec::new();
    for it in &TABLE.items {
        let (name, p) = (it.name.as_str(), food_props(it));
        let key = match &it.block {
            Some(b) => r.block_item_named(name, blocks.iter().find(|x| x.0 == b).unwrap_or_else(|| panic!("方块 {b} 不在表里")).1, p),
            None => r.item(name, p),
        };
        let key = if it.is("CobPipeItem") {
            r.behave(key, Pipe)
        } else if it.food.is_some() {
            r.behave(key, Meal(it))
        } else {
            key
        };
        list.push((name, key));
    }
    tabs(r, &TABLE, NS, &list);
    views::register(r);
}
