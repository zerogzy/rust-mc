//! 注册菜单类型（openspec 变更 mod-menus，design.md D1）。

use super::Registrar;
use crate::menu::{MenuKey, MenuType, MenuTypes};

impl Registrar<'_> {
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
