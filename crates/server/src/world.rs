//! 服务端的世界（openspec 变更 dedicated-world）：没有画面的方块和光照，存档，打开、保存和玩家进出。后两样单人也用这一份。

pub mod edit;
pub mod recipe;
pub mod save;
pub mod session;
pub mod stems;

pub use edit::{StoreEdit, Stored};
