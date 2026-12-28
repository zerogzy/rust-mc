//! 森罗厨房（Kaleidoscope Cookery）的移植：炉灶、炒锅、汤锅、蒸笼、石磨、茶壶、案板、桌椅、农作物、摆着吃的菜和十二种效果
//! （openspec 变更 kaleidoscope-cookery-mod，`specs/kaleidoscope-cookery`）。
//!
//! 方块、外形、配方、盒子模型在 `tables/`（`tools/厨房导出/导出.py` 写的）。森罗烧烤（`mods/kaleidoscope_grilling`）接在 [`addon`] 上。

/// 自带的贴图、模型、文字、配方、掉落表。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

pub mod addon;
pub mod blocks;
pub mod client;
pub mod crops;
pub mod deco;
pub mod effects;
pub mod hand;
pub mod items;
pub mod loot;
pub mod lunch;
pub mod mill;
pub mod net;
pub mod recipe_item;
pub mod recipes;
pub mod shelf;
pub mod steamer;
pub mod stockpot;
pub mod stove;
pub mod table;
pub mod teapot;
pub mod trash;
pub mod views;

use modapi::{ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "kaleidoscope_cookery", deps: &[], init };

fn init(r: &mut Registrar) {
    effects::register(r);
    let ask = net::register(r);
    let blocks = blocks::register(r);
    recipes::register(r);
    let items = items::register(r, &blocks);
    loot::register(r);
    client::register(r, ask, &items);
    views::views(r);
}
