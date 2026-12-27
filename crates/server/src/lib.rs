//! 专用服务器：配置、名单、登录检查、两种线路、控制台、世界。照原版 `net/minecraft/server/dedicated`、`server/players`。
//!
//! 权威一侧的主体是 [`Server`]（`level_server.rs`，每类状态怎么同步在 `sync/`），单人也用它（openspec 变更 embedded-server）。

pub mod action;
pub mod building;
pub mod chat;
pub mod console;
pub mod dedicated;
pub mod effects;
pub mod guests;
mod hands;
pub mod integrated;
pub mod lan;
pub mod lan_ping;
pub mod level_server;
pub mod limits;
pub mod lists;
mod name_cache;
pub mod payloads;
pub mod play;
pub mod players;
pub mod properties;
pub mod stack;
pub mod sync;
mod words;
pub mod world;

pub use dedicated::{DedicatedServer, StartError, Tuning, WorldSetup};
pub use integrated::IntegratedServer;
pub use lan::{Lan, LanOptions};
pub use level_server::{EmbeddedHooks, Server, ServerPlayer};
