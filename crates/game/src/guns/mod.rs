//! 枪（Point Blank）归权威一侧的部分：数据、物品上记的组装、动作的结算、命中和飞行物（openspec 变更 game-mods D1、D2）。
//! 状态机、动作、画面在 `client/src/guns`。

mod act;
pub mod bench;
pub mod data;
pub mod shoot;
pub mod stack;

pub use act::{Arms, GunAct, off_ok, spare};
