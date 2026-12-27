//! 还写在引擎里的老模组（openspec 变更 old-mods-off）：这里只登记 id 和依赖，写进 `--mods` 才装。
//! 真正的开关是 `world::old`，[`crate::start_with`] 按选中的模组设一次。搬成 `mods/<id>` 的，从这里和 `world::old::ALL` 去掉。

use modapi::{ModDef, Registrar};

/// 东西都在引擎里，没有要登记的。
fn init(_: &mut Registrar) {}

const fn old(id: &'static str, deps: &'static [&'static str]) -> ModDef {
    ModDef { id, deps, init }
}

pub static BETTERANIMALMODELS: ModDef = old("betteranimalmodels", &[]);
pub static BETTERANIMALSPLUS: ModDef = old("betteranimalsplus", &[]);
pub static FARMERS_DISLIKES: ModDef = old("farmers_dislikes", &[]);
pub static CURIOS: ModDef = old("curios", &[]);
pub static JEI: ModDef = old("jei", &[]);
pub static EFFORTLESS: ModDef = old("effortless", &[]);
pub static POINTBLANK: ModDef = old("pointblank", &[]);
pub static REFURBISHED_FURNITURE: ModDef = old("refurbished_furniture", &[]);
pub static FARMERSDELIGHT: ModDef = old("farmersdelight", &[]);
pub static CORN_DELIGHT: ModDef = old("corn_delight", &["farmersdelight"]);
pub static KALEIDOSCOPE_COOKERY: ModDef = old("kaleidoscope_cookery", &[]);
pub static KALEIDOSCOPE_GRILLING: ModDef = old("kaleidoscope_grilling", &["kaleidoscope_cookery"]);
pub static KALEIDOSCOPE_TAVERN: ModDef = old("kaleidoscope_tavern", &[]);
pub static BUTCHERCRAFT: ModDef = old("butchercraft", &[]);
pub static SOPHISTICATEDBACKPACKS: ModDef = old("sophisticatedbackpacks", &[]);
pub static WARBORNRENEWED: ModDef = old("warbornrenewed", &["curios"]);
pub static IMMERSIVEENGINEERING: ModDef = old("immersiveengineering", &[]);
pub static IMMERSIVEPETROLEUM: ModDef = old("immersivepetroleum", &["immersiveengineering"]);
pub static MEKANISM: ModDef = old("mekanism", &[]);
pub static MEKANISMGENERATORS: ModDef = old("mekanismgenerators", &["mekanism"]);
pub static CC_SYSTEM_DEVICES: ModDef = old("cc_system_devices", &[]);
