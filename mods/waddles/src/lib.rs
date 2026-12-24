//! Waddles（`waddles`）：照 NeoForge 26.3 版 0.15.0 的 jar 移植阿德利企鹅（openspec 变更 mod-entities，design.md D13，`specs/waddles`）。
//!
//! 照抄 Waddles 0.15.0 com/girafi/waddles/Waddles.class、Waddles$Events.class、CommonClass.class
//! 改动：多加载器的注册辅助（`com.girafi.waddles.registration.*`）换成本项目的 `Registrar`。
//!
//! - [`config`]：配置 `waddles-local.toml`（`ConfigurationHandler`）
//! - [`entity`]：类型、属性、实体类、刷怪蛋、物品页（`PenguinRegistry`、`AdeliePenguinEntity`）
//! - [`client`]：模型层、渲染器（`ClientHandler`、`PenguinModel`、`PenguinRenderer`）
//! - [`spawn`]：自然生成（`PenguinSpawn`）
//!
//! 贴图、声音、语言、物品模型从 `run/mods/` 里的 jar 读（mod-resources），不在这里。

pub mod client;
pub mod config;
pub mod entity;
pub mod spawn;

use modapi::{ModDef, Registrar};

/// Waddles 模组。
pub static MOD: ModDef = ModDef { id: "waddles", deps: &[], init };

/// `Waddles` 的构造：注册内容、事件处理、客户端的层和渲染器。
pub fn init(r: &mut Registrar) {
    r.resources_from_jar("0.15.0");
    let cfg = config::Config::register(r);
    let penguin = entity::register(r, &cfg);
    spawn::register(r, penguin);
    // ClientHandler：层和渲染器登记进扩展槽，服务器端用不到也不碍事
    client::register(r, penguin, &cfg);
}
