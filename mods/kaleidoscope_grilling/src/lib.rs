//! 森罗烧烤（Kaleidoscope Grilling）的移植：烤架、签子、调料、大缸、榨油机、进阶厨具架、串谱（openspec 变更 kaleidoscope-cookery-mod，`specs/kaleidoscope-grilling`）。

/// 自带的贴图、模型、文字、配方、掉落表。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

pub mod blocks;
pub mod book;
pub mod client;
pub mod clicks;
pub mod crops;
pub mod eat;
pub mod effects;
pub mod fluids;
pub mod grill;
pub mod items;
pub mod kit;
pub mod loot;
pub mod net;
pub mod plate;
pub mod press;
pub mod rack;
pub mod rec;
pub mod skewer;
pub mod spice;
pub mod table;
pub mod views;

use modapi::{ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "kaleidoscope_grilling", deps: &["kaleidoscope_cookery"], init };

fn init(r: &mut Registrar) {
    effects::register(r);
    eat::register(r);
    let buckets = fluids::register(r);
    let blocks = blocks::register(r);
    let items = items::register(r, &blocks, &buckets);
    crops::register(r);
    loot::register(r);
    clicks::register(r);
    let menu = rack::register(r);
    let ask = net::register(r);
    client::register(r, ask, menu, &items);
    views::register(r);
}
