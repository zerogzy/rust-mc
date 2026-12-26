//! 专用服务器：配置、名单、登录检查、两种线路、控制台。照原版 `net/minecraft/server/dedicated`、`server/players`。
//! 世界还没接进来，玩家进来看到的是空的（openspec 变更 dedicated-server）。
//!
//! 权威一侧的主体是 [`Server`]（`level_server.rs`，每类状态怎么同步在 `sync/`），单人也用它（openspec 变更 embedded-server）。

pub mod chat;
pub mod console;
pub mod dedicated;
pub mod effects;
pub mod lan;
pub mod lan_ping;
pub mod level_server;
pub mod lists;
mod name_cache;
pub mod players;
pub mod properties;
pub mod stack;
pub mod sync;
mod words;

pub use dedicated::{DedicatedServer, StartError, Tuning};
pub use lan::{Lan, LanOptions};
pub use level_server::{EmbeddedHooks, Server, ServerPlayer};
