//! 系统高级电脑和系统口袋电脑（cc_sable_control 的 `cc_system_devices`，加它底下 CC: Tweaked 的那一部分；openspec 变更
//! cc-system-devices-mod，`specs/cc-system-devices`）。
//!
//! Lua 在 `computer/` 里跑，一个后台线程；[`host`] 是电脑在世界里的那一半，[`blocks`] 是方块和物品，[`server`] 管每个人开着哪台、
//! 看得到听得到什么，[`net`] 是两边之间的消息，[`client`] 是终端界面、拿在手上的画面和声音。

/// 自带的贴图、模型、文字、配方。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

pub mod blocks;
pub mod client;
pub mod dfpwm;
pub mod host;
pub mod input;
pub mod jobs;
pub mod net;
pub mod server;
mod views;

use modapi::{ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "cc_system_devices", deps: &[], init: |r| drop(setup(r)) };

/// 登记全部（测试台也用）。
pub fn setup(r: &mut Registrar) -> client::App {
    let app = client::App::new(r);
    let to = app.clone();
    let (host, ask) = server::register(r, move |t| to.tell(t));
    let items = blocks::register(r, &host);
    app.register(r, ask, items);
    app
}
