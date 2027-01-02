//! 屠宰工艺（Butchercraft）的移植：肉钩、屠宰台、绞肉机、尸体和各种肉、动物头、兽皮、衣服、屠宰刀、肥皂和几个效果
//! （openspec 变更 butchercraft-mod，`specs/butchercraft`）。
//!
//! 方块、外形、配方、盒子模型在 `tables/`（`mods/butchercraft/tools/导出.py` 写的）；规则在 [`station`]、[`grinder`]、[`items`]、[`effects`]、
//! [`animals`]，画面在 [`client`]。

/// 自带的贴图、模型、文字、配方、掉落表。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

pub mod animals;
pub mod blocks;
pub mod client;
pub mod effects;
pub mod grinder;
pub mod items;
pub mod station;
pub mod table;
mod views;

use modapi::{ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "butchercraft", deps: &[], init };

fn init(r: &mut Registrar) {
    let fx = effects::register(r);
    let blocks = blocks::register(r);
    items::register(r, &blocks, fx);
    animals::register(r);
    client::register(r);
    views::register(r);
}
