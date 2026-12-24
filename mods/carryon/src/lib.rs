//! Carry On（`carryon`）：照 26.3 NeoForge 版 2.12.4 的 jar 移植（openspec 变更 mod-client-render，`specs/carryon`）。
//!
//! 这次只移植客户端的画法（[`client`]）：第一人称的画手事件、第三人称玩家模型的层、端着的手臂姿势。
//! 搬起、放下、搬着时的限制还在引擎里（`sim/src/haul.rs`、`client/src/interact.rs`），模组靠
//! `LocalPlayer::legacy_carry` 知道搬着什么（遗留：逻辑迁成模组以后改读模组自己的数据附件 `carryon:carry_on_data`）。
//! 配置文件（[`config`]）由模组声明，搬运的数值经 `legacy_haul_rules` 交给引擎（mod-config-commands design.md D5）。
//! 语言文件从 `run/mods/` 里的 jar 读。

pub mod client;
pub mod command;
pub mod config;

use modapi::{ModDef, Registrar};

/// Carry On。
pub static MOD: ModDef = ModDef { id: "carryon", deps: &[], init };

/// 资源从 jar 读；登记配置；注册客户端的画法。
pub fn init(r: &mut Registrar) {
    // 移植时对照的是 2.12.4
    r.resources_from_jar("2.12.4");
    // ConfigLoader.registerConfig：先 Constants.COMMON_CONFIG 还是 CLIENT_CONFIG 不影响，文件各是各的
    config::register_common(r);
    let cfg = config::Client::register(r);
    client::init(r, cfg);
    command::register(r);
}
