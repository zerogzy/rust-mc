//! 重制版家具（MrCrayfish's Furniture Mod: Refurbished）的移植：桌椅柜子、电器和电线、厨具、工作站、邮箱和邮筒、电脑
//! （openspec 变更 refurbished-furniture-mod，`specs/refurbished-furniture`）。
//!
//! 方块、外形、配方在 `tables/`（`mods/refurbished_furniture/tools/导出.py` 写的）；规则在 [`blocks`]、[`kitchen`]、[`power`]、[`water`]、[`bench`]、
//! [`tv`]，画面和界面在 [`client`]，两边之间的消息在 [`net`]。

/// 自带的贴图、模型、声音、文字、配方。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

pub mod bench;
pub mod blocks;
pub mod client;
pub mod home;
pub mod items;
pub mod kitchen;
pub mod menu;
pub mod net;
pub mod power;
pub mod shape;
pub mod table;
#[cfg(test)]
mod testkit;
pub mod tv;
mod views;
pub mod water;

use modapi::{ModDef, Registrar};
use std::sync::Arc;

pub static MOD: ModDef = ModDef { id: "refurbished_furniture", deps: &[], init };

fn init(r: &mut Registrar) {
    setup(r);
}

/// 登记全部（测试台也用）。
pub fn setup(r: &mut Registrar) -> client::Shared {
    let app = client::Shared::new(r);
    let to = app.clone();
    let (ask, tell) = net::register(r, move |t| to.tell(t));
    let to = app.clone();
    let menus = menu::register(r, tell, move |kind| Arc::new(client::panel::Painter { kind, app: to.clone() }));
    let (kinds, puffs) = client::particle::register(r);
    let blocks = blocks::register(r, menus.clone(), puffs);
    items::register(r, &blocks, &menus);
    power::register(r);
    app.register(r, ask, kinds);
    app
}
