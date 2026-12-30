//! 精妙背包（Sophisticated Backpacks、Sophisticated Core）的移植：五档背包、四十八张升级卡、背包界面和存储设置
//! （openspec 变更 sophisticatedbackpacks-mod，`specs/sophisticatedbackpacks`）。
//!
//! 背包里的东西在服务器上的附件 [`packs::Store`] 里，物品自己只带编号；规则两端跑同一份（[`menu`]），服务端的算数。

/// 自带的贴图、模型、文字、配方。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

mod client;
pub mod defs;
pub mod items;
pub mod menu;
pub mod net;
pub mod packs;
pub mod server;
#[cfg(test)]
mod testkit;
mod views;
pub mod work;

use modapi::{ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "sophisticatedbackpacks", deps: &[], init };

fn init(r: &mut Registrar) {
    let app = client::app::Shared::new(r);
    let to = app.clone();
    let (host, ask) = server::register(r, move |t| to.tell(t));
    let packs = items::register(r, &host);
    app.register(r, ask, &packs);
}
