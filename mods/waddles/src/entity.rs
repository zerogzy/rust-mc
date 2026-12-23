//! 企鹅的类型、属性、实体类、刷怪蛋。
//!
//! 照抄 Waddles 0.15.0 com/girafi/waddles/init/PenguinRegistry.class、entity/AdeliePenguinEntity.class、
//! entity/AdeliePenguinEntity$EntityAIExtinguishFire.class、init/WaddlesSounds.class、utils/WaddlesTags.class、
//! utils/ConfigurationHandler.class
//! 改动：实体类写成 `EntityClass` 数据（mod-entities design.md D3、D4）；配置取 jar 里的默认值写成常量。

use modapi::{EntityKey, Registrar};

/// 注册企鹅的类型、属性、刷怪蛋，把蛋加进刷怪蛋物品页。返回企鹅的类型。
pub fn register(r: &mut Registrar) -> EntityKey {
    let _ = r;
    todo!("mod-entities 第 9 组")
}
