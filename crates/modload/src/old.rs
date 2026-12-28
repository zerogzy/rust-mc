//! 还写在引擎里的老模组（openspec 变更 old-mods-off）：这里只登记 id 和依赖，和别的模组一样默认不装。
//! 真正的开关是 `world::old`，[`crate::start`] 按选中的模组设一次。搬成 `mods/<id>` 的，从这里和 `world::old::ALL` 去掉。

use sim::hooks::{ModDef, Registrar};

/// 东西都在引擎里，没有要登记的。
fn init(_: &mut Registrar) {}

const fn old(id: &'static str, deps: &'static [&'static str]) -> ModDef {
    ModDef { id, deps, init }
}

pub static IMMERSIVEENGINEERING: ModDef = old("immersiveengineering", &[]);
pub static IMMERSIVEPETROLEUM: ModDef = old("immersivepetroleum", &["immersiveengineering"]);
pub static MEKANISM: ModDef = old("mekanism", &[]);
pub static MEKANISMGENERATORS: ModDef = old("mekanismgenerators", &["mekanism"]);

pub(crate) fn find(id: &str) -> Option<&'static ModDef> {
    [&IMMERSIVEENGINEERING, &IMMERSIVEPETROLEUM, &MEKANISM, &MEKANISMGENERATORS].into_iter().find(|m| m.id == id)
}
