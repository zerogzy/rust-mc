//! 权威一侧的游戏逻辑（openspec 变更 game-crate）：不碰图形、声音、窗口和界面，以后服务端直接用它。

pub mod access;
pub mod action;
pub mod body;
pub mod bus;
pub mod cc_jobs;
mod click_thing;
pub mod cmd;
pub mod command;
pub mod curio;
pub mod drops;
pub mod effortless;
pub mod gear;
pub mod guns;
pub mod interact;
pub mod inventory;
pub mod menu;
mod mod_host;
pub mod pack_work;
pub mod show;
pub mod spawn;
mod state;
pub mod step;
pub mod still_valid;
pub mod stored;
mod tick;
pub mod time;
pub mod ui;
pub mod vehicle;
pub mod wear;
pub mod world_options;

pub use action::{Action, Outcome, PlayerAct, Pointed};
pub use drops::Drops;
pub use show::{Particle, Show, Source};
pub use state::*;
pub use step::{Client, Host, NoHost, Ticked};
pub use time::Time;
