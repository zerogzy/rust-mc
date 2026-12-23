//! 企鹅的自然生成：群系修改器类型和生成位置规则。
//!
//! 照抄 Waddles 0.15.0 com/girafi/waddles/PenguinSpawn.class、PenguinSpawn$PenguinBiomeModifier.class、
//! entity/AdeliePenguinEntity.class 的 canPenguinSpawn
//! 改动：群系换成引擎的气候带（mod-entities design.md D11）。

use modapi::{EntityKey, Registrar};

/// 登记群系修改器类型 `waddles:penguin_spawn` 和企鹅的生成位置规则。
pub fn register(r: &mut Registrar, penguin: EntityKey) {
    let _ = (r, penguin);
    todo!("mod-entities 第 11 组")
}
