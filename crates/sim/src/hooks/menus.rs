//! 注册菜单类型、登记物品能力（openspec 变更 mod-menus，design.md D1、D7）。

use super::{BlockKey, Registrar};
use crate::capability::{ItemHandlers, ItemProvider};
use crate::menu::{MenuKey, MenuType, MenuTypes};
use world::Identifier;

/// 全部模组初始化完以后：登记了物品能力的方块实体类型都要注册过。
pub(super) fn check(r: &mut Registrar) {
    let gone = r.hooks.ext::<ItemHandlers>().map_or_else(Vec::new, |h| h.unknown(|id| r.block_entities.iter().any(|(i, _)| *i == id)));
    r.errors.extend(gone.into_iter().map(|id| format!("登记物品能力：没有方块实体类型 {id}")));
}

impl Registrar<'_> {
    /// 给方块实体类型 `id`（完整 id，可以是别的模组的）登记物品能力（`RegisterCapabilitiesEvent.registerBlockEntity`）。同一个
    /// 方块登记了几个时按登记的先后，用第一个返回了处理器的。没有这种类型时由 `build` 报错，报错里含有 id。
    pub fn item_handler_block_entity(&mut self, id: &str, provider: ItemProvider) {
        match Identifier::parse(id) {
            Ok(id) => self.ext::<ItemHandlers>().add_block_entity(id, provider),
            Err(e) => {
                let m = self.mod_id;
                self.errors.push(format!("模组 {m} 登记物品能力：方块实体类型 {id} 的名字不合法：{}", e.0));
            }
        }
    }

    /// 给方块登记物品能力（`RegisterCapabilitiesEvent.registerBlock`），不用有方块实体。
    pub fn item_handler_block(&mut self, block: BlockKey, provider: ItemProvider) {
        // 注册失败的方块键指向空气，那个错误已经记下了
        if block != BlockKey::NONE {
            self.ext::<ItemHandlers>().add_block(block.block, provider);
        }
    }

    /// 注册菜单类型 `<模组 id>:<path>`（`DeferredRegister<MenuType<?>>`）。重名、格子编号超出时由 `build` 报错，报错里含有 id。
    pub fn menu_type(&mut self, path: &str, ty: MenuType) -> MenuKey {
        let Some(id) = self.own_id("菜单类型", path) else { return MenuKey::NONE };
        match self.ext::<MenuTypes>().add(id, ty) {
            Ok(k) => k,
            Err(e) => {
                let m = self.mod_id;
                self.errors.push(format!("模组 {m} 注册{e}"));
                MenuKey::NONE
            }
        }
    }
}
