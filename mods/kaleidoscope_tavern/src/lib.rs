//! 森罗酒馆（Kaleidoscope Tavern）的移植：葡萄和藤架、压榨桶、酒桶、龙头、酒瓶、调酒、酒架、沙发桌椅、黑板、香薰和喝酒的效果
//! （openspec 变更 kaleidoscope-tavern-mod，`specs/kaleidoscope-tavern`）。
//!
//! 方块、外形、配方、盒子模型在 `tables/`（`mods/kaleidoscope_tavern/tools/导出.py` 写的）；规则在 [`barrel`]、[`tap`]、[`tub`]、[`grapes`]、[`bottles`]、
//! [`shaker`]、[`racks`]、[`decor`]、[`effects`]，画面在 [`client`]。

/// 自带的贴图、模型、文字、配方、掉落表。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

pub mod barrel;
pub mod blocks;
pub mod bottles;
pub mod client;
pub mod decor;
pub mod effects;
pub mod grapes;
pub mod hand;
pub mod items;
pub mod net;
pub mod racks;
pub mod shaker;
pub mod table;
pub mod tap;
pub mod tub;
mod views;

use modapi::{ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "kaleidoscope_tavern", deps: &[], init };

fn init(r: &mut Registrar) {
    effects::register(r);
    let app = client::Shared::new(r);
    let (ask, open) = net::register(r, app.clone());
    let blocks = blocks::register(r, open.clone());
    let items = items::register(r, &blocks);
    client::register(r, app, ask, &items);
    views::register(r, open);
}
