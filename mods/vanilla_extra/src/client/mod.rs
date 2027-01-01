//! 怪物的模型和渲染器、穿着的盔甲、飞着的箭，制图台、织布机的界面。贴图都从官方 jar 读。

pub mod armor;
pub mod arrow;
pub mod banner;
pub mod bat;
pub mod bow;
pub mod brewing;
pub mod cartography;
pub mod creeper;
pub mod enderman;
pub mod fish;
pub mod humanoid;
pub mod iron_golem;
pub mod loom;
pub mod merchant;
pub mod polar_bear;
pub mod potion;
pub mod shield;
pub mod slime;
pub mod spider;
pub mod squid;
pub mod villager;
pub mod zombie_villager;

use modapi::client::model::ModelLayerLocation;
use modapi::{EntityKey, Identifier, ItemKey, Registrar};

const RAD: f32 = std::f32::consts::PI / 180.0;

fn mc(path: &str) -> Identifier {
    Identifier::of("minecraft", path).expect("原版的名字都合法")
}

fn layer(name: &str, part: &'static str) -> ModelLayerLocation {
    ModelLayerLocation::new(mc(name), part)
}

/// 各种的实体类型。
pub struct Keys {
    pub bat: EntityKey,
    pub bogged: EntityKey,
    pub cave_spider: EntityKey,
    pub creeper: EntityKey,
    pub enderman: EntityKey,
    pub fish: fish::Keys,
    pub glow_squid: EntityKey,
    pub husk: EntityKey,
    pub iron_golem: EntityKey,
    pub magma_cube: EntityKey,
    pub parched: EntityKey,
    pub polar_bear: EntityKey,
    pub skeleton: EntityKey,
    pub slime: EntityKey,
    pub spider: EntityKey,
    pub squid: EntityKey,
    pub stray: EntityKey,
    pub zombie: EntityKey,
    pub villager: EntityKey,
    pub zombie_villager: EntityKey,
}

pub fn register(r: &mut Registrar, bow: ItemKey, banners: &[ItemKey], k: &Keys) {
    armor::register(r);
    arrow::register(r);
    let on_head = banner::register(r, banners);
    bat::register(r, k.bat);
    bow::register(r, bow);
    creeper::register(r, k.creeper);
    enderman::register(r, k.enderman);
    fish::register(r, &k.fish);
    humanoid::register(r, k, &on_head);
    iron_golem::register(r, k.iron_golem);
    merchant::register(r);
    polar_bear::register(r, k.polar_bear);
    slime::register(r, k.slime, k.magma_cube);
    spider::register(r, k.spider, k.cave_spider);
    squid::register(r, k.squid, k.glow_squid);
    villager::register(r, k.villager);
}
