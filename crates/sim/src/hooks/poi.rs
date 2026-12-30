//! 登记兴趣点类型（openspec 变更 vanilla-extra-villagers，design.md D2）。

use super::Registrar;
use crate::mob::poi::{PoiKey, PoiType, PoiTypes};

/// 全部模组初始化完以后：类型里的方块都要有，一个方块状态最多属于一种类型。
pub(super) fn check(r: &mut Registrar) {
    if r.hooks.poi_types().is_none() {
        return;
    }
    let c = r.content.get_or_insert_with(|| world::blocks::during_init(world::blocks::Builder::vanilla));
    if let Some(Err(e)) = r.hooks.poi_types().map(|t| t.resolve(c.registry())) {
        r.errors.push(e);
    }
}

impl Registrar<'_> {
    /// 登记兴趣点类型 `<模组 id>:<path>`（`DeferredRegister<PoiType>`）。重名、没有的方块、一个方块状态属于两种类型时由
    /// `build` 报错，报错里含有类型的名字。
    pub fn poi_type(&mut self, path: &str, ty: PoiType) -> PoiKey {
        let Some(id) = self.own_id("兴趣点类型", path) else { return PoiKey::NONE };
        match self.ext::<PoiTypes>().add(id, ty) {
            Ok(k) => k,
            Err(e) => {
                let m = self.mod_id;
                self.errors.push(format!("模组 {m} 登记{e}"));
                PoiKey::NONE
            }
        }
    }
}
