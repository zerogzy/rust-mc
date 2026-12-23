//! Carry On（`carryon`）：照 26.3 NeoForge 版 2.12.4 的 jar 移植（openspec 变更 mod-client-render，`specs/carryon`）。
//!
//! 这次只移植客户端的画法（[`client`]）：第一人称的画手事件、第三人称玩家模型的层、端着的手臂姿势。
//! 搬起、放下、搬着时的限制还在引擎里（`sim/src/haul.rs`、`client/src/interact.rs`），模组靠
//! `LocalPlayer::legacy_carry` 知道搬着什么（遗留：逻辑迁成模组以后改读模组自己的数据附件 `carryon:carry_on_data`）。
//! 语言文件从 `run/mods/` 里的 jar 读。

pub mod client;

use modapi::{ModDef, Registrar};

/// Carry On。
pub static MOD: ModDef = ModDef { id: "carryon", deps: &[], init };

/// 资源从 jar 读；注册客户端的画法。
pub fn init(r: &mut Registrar) {
    // 移植时对照的是 2.12.4
    r.resources_from_jar("2.12.4");
    client::init(r);
}
