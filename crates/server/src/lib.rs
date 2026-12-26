//! 专用服务器：配置、名单、登录检查、两种线路、控制台。照原版 `net/minecraft/server/dedicated`、`server/players`。
//! 世界还没接进来，玩家进来看到的是空的（openspec 变更 dedicated-server）。

pub mod console;
pub mod dedicated;
pub mod lists;
pub mod players;
pub mod properties;

pub use dedicated::{DedicatedServer, StartError, Tuning};
