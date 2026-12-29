//! 四种怪物的模型和渲染器、穿着的盔甲、飞着的箭。贴图都从官方 jar 读。

pub mod armor;
pub mod arrow;
pub mod bow;
pub mod creeper;
pub mod humanoid;
pub mod spider;

use modapi::client::model::ModelLayerLocation;
use modapi::{EntityKey, Identifier, ItemKey, Registrar};

const RAD: f32 = std::f32::consts::PI / 180.0;

fn mc(path: &str) -> Identifier {
    Identifier::of("minecraft", path).expect("原版的名字都合法")
}

fn layer(name: &str, part: &'static str) -> ModelLayerLocation {
    ModelLayerLocation::new(mc(name), part)
}

/// 四种的实体类型。
pub struct Keys {
    pub creeper: EntityKey,
    pub skeleton: EntityKey,
    pub spider: EntityKey,
    pub zombie: EntityKey,
}

pub fn register(r: &mut Registrar, bow: ItemKey, k: &Keys) {
    armor::register(r);
    arrow::register(r);
    bow::register(r, bow);
    creeper::register(r, k.creeper);
    humanoid::register(r, k.zombie, k.skeleton);
    spider::register(r, k.spider);
}
