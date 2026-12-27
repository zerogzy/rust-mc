//! 农夫琐事2（`farmers_dislikes`）：农场动物要喂、要照顾，老鼠麻雀祸害庄稼，饲料槽、鸡笼、熟肥、镰刀
//! （openspec 变更 farmers-dislikes-mod，`specs/farmers-dislikes`）。

/// 自带的贴图、声音、文字、物品外观、数据。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

pub mod animals;
mod blocks;
mod bucket;
mod cage;
mod client;
mod crops;
mod feed;
mod items;
mod tips;
mod util;

use modapi::{ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "farmers_dislikes", deps: &[], init };

fn init(r: &mut Registrar) {
    tips::register(r);
    let mut all = Vec::new();
    blocks::register(r, &mut all);
    cage::register(r, &mut all);
    crops::register(r);
    items::register(r, &mut all);
    animals::register(r, &mut all);
    items::tab(r, all);
}
