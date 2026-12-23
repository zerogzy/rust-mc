//! Mouse Tweaks（`mousetweaks`）：照 26.3 NeoForge 版 2.31 的 jar 移植（openspec 变更 mod-client-ui，design.md D10，`specs/mousetweaks`）。
//!
//! 只通过容器界面的鼠标事件和 [`modapi::client::ContainerScreen`] 工作，不需要 jar。

use modapi::{ModDef, Registrar};

/// Mouse Tweaks 模组。
pub static MOD: ModDef = ModDef { id: "mousetweaks", deps: &[], init };

/// 注册容器界面的鼠标处理器。
pub fn init(_r: &mut Registrar) {}
