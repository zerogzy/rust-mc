//! Better Animals Plus（`betteranimalsplus`）：鹿、驯鹿、瞪羚、野猪、棕熊、黑熊、野狼、郊狼、獾、松鼠、雉鸡、火鸡
//! （openspec 变更 better-animals-plus-mod，`specs/better-animals-plus`）。
//!
//! 照抄 Better Animals Plus 1.21.1 dev/itsmeow/betteranimalsplus 的实体数值、模型和贴图
//! 改动：
//! - 行为走引擎自带的那套（`EntityClass::wild`，狼、狐狸、猫用的），数值在 [`animals`]，不逐个移植 Goal。
//! - 只收了这十二种动物和它们的肉、皮毛、蛋；别的动物、方块、头颅、饰品没收。
//! - 自然生成按引擎的五个气候带排（[`spawn`]），原件按群系标签。
//!
//! 掉落、配方、生成名单是 `data/betteranimalsplus/` 里的 json，数据包可以盖掉。

pub mod animals;
pub mod items;
pub mod model;
pub mod render;
pub mod spawn;

use modapi::client::entity::EntityRenderersRegistrar;
use modapi::client::model::ModelLayerLocation;
use modapi::{Identifier, ModDef, Registrar};

/// Better Animals Plus。
pub static MOD: ModDef = ModDef { id: ID, deps: &[], init };

pub const ID: &str = "betteranimalsplus";

/// 自带的贴图、文字、物品外观、数据。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

/// `betteranimalsplus:<名字>#main`。
pub fn layer(name: &str) -> ModelLayerLocation {
    ModelLayerLocation::new(Identifier::of(ID, name).expect("名字都合法"), "main")
}

pub fn init(r: &mut Registrar) {
    items::register(r);
    for name in model::names() {
        r.register_layer_definition(layer(name), move || model::source(name).layer());
    }
    for (name, key) in animals::register(r) {
        r.register_entity_renderer(key, move |ctx| Ok(Box::new(render::Animal::new(name, ctx)?)));
    }
    spawn::register(r);
}
