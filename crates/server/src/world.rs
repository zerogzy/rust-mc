//! 服务端的世界（openspec 变更 dedicated-world）：没有画面的方块和光照，存档。存档单人也用这一份。

pub mod edit;
pub mod save;

pub use edit::StoreEdit;
