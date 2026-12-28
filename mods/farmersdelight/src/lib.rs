//! 农夫乐事（Farmer's Delight）的移植：厨具、作物、沃土、绳子、榻榻米、派和宴席、帆布告示牌
//! （openspec 变更 farmersdelight-mod，`specs/farmers-delight`）。
//!
//! 方块、外形、物品在 `tables/`（`tools/乐事导出/导出.py` 写的）；规则在 [`kitchen`]、[`plants`]、[`ropes`]、[`feasts`]、[`items`]、
//! [`effects`]，画面在 [`client`]。玉米乐事接着用这里公开的那几个。

/// 自带的贴图、模型、文字、配方、掉落表。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

pub mod blocks;
pub mod client;
pub mod effects;
pub mod feasts;
pub mod hand;
pub mod items;
pub mod kitchen;
pub mod menu;
pub mod plants;
pub mod recipes;
pub mod ropes;
pub mod table;
mod views;

use modapi::{ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "farmersdelight", deps: &[], init };

fn init(r: &mut Registrar) {
    effects::register(r);
    recipes::register(r);
    let menus = menu::register(r);
    let blocks = blocks::register(r, menus);
    items::register(r, &blocks);
    client::register(r);
    views::register(r, menus);
}
