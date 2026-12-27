//! Carry On（`carryon`）：照 26.3 NeoForge 版 2.12.4 的 jar 移植（`openspec/specs/carryon`）。
//!
//! 搬起、放下、摞、搬着时的减速在 [`handler`]，搬得动什么在 [`rules`]，手上搬着什么存在玩家的附件里（[`data`]）；
//! 客户端的画法和按键在 [`client`]，配置文件在 [`config`]，指令在 [`command`]。语言文件从 `run/mods/` 里的 jar 读。
//! 搬着时不能换快捷栏、丢东西这些限制，原模组靠一串 mixin，这里用引擎的 `Registrar::hands_busy`（carryon-logic design.md D5）。

pub mod client;
pub mod command;
pub mod config;
pub mod data;
mod handler;
pub mod rules;

pub use data::{Carry, Data, State};
use modapi::{ModDef, Registrar};

/// Carry On。
pub static MOD: ModDef = ModDef { id: "carryon", deps: &[], init };

/// 资源从 jar 读；登记附件、配置、事件、指令；注册客户端的画法和按键。
pub fn init(r: &mut Registrar) {
    // 移植时对照的是 2.12.4
    r.resources_from_jar("2.12.4");
    let d = Data::register(r);
    // ConfigLoader.registerConfig：先 Constants.COMMON_CONFIG 还是 CLIENT_CONFIG 不影响，文件各是各的
    let common = config::register_common(r, d);
    let cfg = config::Client::register(r);
    handler::register(r, d, common);
    client::init(r, cfg, d);
    command::register(r, d);
}
