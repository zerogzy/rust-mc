//! 权威一侧的游戏逻辑（openspec 变更 game-crate）：不碰图形、声音、窗口和界面，以后服务端直接用它。

pub mod access;
pub mod bus;
pub mod cc_jobs;
pub mod curio;
pub mod drops;
pub mod inventory;
pub mod pack_work;
pub mod wear;
