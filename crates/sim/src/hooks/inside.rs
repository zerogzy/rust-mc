//! 模组去掉方块的实体碰撞，登记实体在方块里的回调（openspec 变更 passable-foliage-mod，design.md D1）。
//!
//! NeoForge 没有对应的登记（叶间穿行用的是 Mixin）；回调照 26.3 `BlockBehaviour.entityInside`。

use super::Registrar;
use crate::entity_inside::EntityInsideFn;

impl Registrar<'_> {
    /// 标签 `tag`（完整 id，不带 `#`）里的方块不挡实体和弹丸，寻路当作空的；玩家、生物每刻移动以后，对身子碰着的每一格调一次 `f`。
    /// 标签等全部模组注册完、数据文件读完再查，没有时由 `build_all` 报错。
    pub fn no_collision_blocks(&mut self, tag: &str, f: EntityInsideFn) {
        self.no_collision.push((self.mod_id, tag.to_owned(), f));
    }
}
