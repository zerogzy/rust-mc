//! 模组去掉方块的实体碰撞，登记实体在方块里的回调（openspec 变更 passable-foliage-mod，design.md D1；按方块登记是变更
//! bridge-hooks，design.md D9）。
//!
//! NeoForge 没有对应的登记（叶间穿行用的是 Mixin）；回调照 26.3 `BlockBehaviour.entityInside`。

use super::{BlockKey, Registrar};
use crate::entity_inside::{Entry, EntityInsideFn, Which};

impl Registrar<'_> {
    /// 标签 `tag`（完整 id，不带 `#`）里的方块不挡实体和弹丸，寻路当作空的；玩家、生物每刻移动以后，对身子碰着的每一格调一次 `f`。
    /// 标签等全部模组注册完、数据文件读完再查，没有时由 `build_all` 报错。
    pub fn no_collision_blocks(&mut self, tag: &str, f: EntityInsideFn) {
        self.no_collision.push(Entry { mod_id: self.mod_id, which: Which::Tag { tag: tag.to_owned(), passable: true }, f });
    }

    /// 同上，但碰撞不动：身子碰着标签 `tag` 里的方块时每刻对每一格调一次 `f`（`BlockBehaviour.entityInside`）。
    pub fn entity_inside_blocks(&mut self, tag: &str, f: EntityInsideFn) {
        self.no_collision.push(Entry { mod_id: self.mod_id, which: Which::Tag { tag: tag.to_owned(), passable: false }, f });
    }

    /// 同 [`Self::entity_inside_blocks`]，只对这个模组注册的这一个方块。没注册成的不登记。
    pub fn entity_inside_block(&mut self, block: BlockKey, f: EntityInsideFn) {
        if block != BlockKey::NONE {
            self.no_collision.push(Entry { mod_id: self.mod_id, which: Which::Block(block.block), f });
        }
    }
}
