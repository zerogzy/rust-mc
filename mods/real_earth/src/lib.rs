//! 真实地球（`real_earth`）：卫星高程、地表图、气候图做出来的地形（openspec 变更 earth-mod）。
//!
//! - [`planet`]：区块生成器。数据来自 `earth`（下载、河湖海、地面高度）。
//! - [`flora`]：哪里长什么树和花草；[`cover`]：远景和地图上的树冠。
//! - [`ore`]：矿，按离地面多深放。
//! - [`koppen`]：柯本气候 → 气温、草木颜色、水色；[`tint`]：颜色图。
//! - [`places`]：新建世界时选地点。
//! - [`map`]：地图的边界、底图、地名。
//! - [`stub`]：测试用的平地。

mod cover;
mod flora;
pub mod koppen;
pub mod map;
mod ore;
pub mod places;
pub mod planet;
#[doc(hidden)]
pub mod stub;
pub mod tint;

use modapi::client::ClientRegistrar;
use modapi::generator::{DimensionType, LevelStem};
use modapi::{Identifier, LevelUnload, ModDef, Prio, Registrar};

/// 树是模组 `trees` 的圆枝干树（openspec 变更 trees-mod）：没有它，长好的树砍断了不倒、树苗长出来的是另一种树。
pub static MOD: ModDef = ModDef { id: "real_earth", deps: &["trees"], init };

/// 生成器和预设都叫它。
pub fn id() -> Identifier {
    Identifier::of("real_earth", "earth").expect("合法的名字")
}

pub fn init(r: &mut Registrar) {
    let settings = modapi::serde_json::json!({ "lat": 30.9, "lon": 103.6, "scale": places::SCALE });
    r.chunk_generator("earth", planet::factory);
    r.world_preset("earth", "真实地球", LevelStem { dimension: DimensionType::tall(), generator: id(), settings });
    // 搬成模组以前叫 rmc:earth，老世界里写的是它
    let old = Identifier::of("rmc", "earth").expect("合法的名字");
    r.chunk_generator_alias(old, id());
    r.world_preset_alias(old, id());
    r.register_preset_editor(id(), places::Editor);
    r.register_map_source(id(), map::create);
    // 退出世界：还没开始的下载不要了
    r.on::<LevelUnload>(Prio::Normal, |_, _| earth::net::cancel());
}
