//! 真实地球（`real_earth`）：卫星高程、地表图、气候图做出来的地形（openspec 变更 earth-mod）。
//!
//! - [`places`]：新建世界时选地点。
//! - [`map`]：地图的边界、底图、地名。

pub mod map;
pub mod places;

use modapi::client::ClientRegistrar;
use modapi::{Identifier, ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "real_earth", deps: &[], init };

/// 搬成模组以前的名字，预设和生成器都叫它。
pub fn old_id() -> Identifier {
    Identifier::of("rmc", "earth").expect("合法的名字")
}

pub fn init(r: &mut Registrar) {
    r.register_preset_editor(old_id(), places::Editor);
    r.register_map_source(old_id(), map::create);
}
