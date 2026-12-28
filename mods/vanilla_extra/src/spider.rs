//! 蜘蛛。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/spider/Spider.java

use modapi::{Attribute, AttributeSupplier, EntityClass, EntityKey, EntityTypeBuilder, Goal, MobCategory, Registrar, Sounds};

const SOUNDS: Sounds =
    Sounds { ambient: "minecraft:entity.spider.ambient", baby_ambient: "minecraft:entity.spider.ambient", hurt: "minecraft:entity.spider.hurt", death: "minecraft:entity.spider.death" };

fn class() -> EntityClass {
    EntityClass::monster()
        .goal(6, Goal::LookAtPlayer { distance: 8.0 })
        .goal(6, Goal::RandomLookAround)
        .sounds(SOUNDS)
}

/// `Spider.createAttributes`。
fn attributes() -> AttributeSupplier {
    AttributeSupplier::monster().add(Attribute::MaxHealth, 16.0).add(Attribute::MovementSpeed, 0.3)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    crate::mob(r, "spider", EntityTypeBuilder::of(class(), MobCategory::Monster).sized(1.4, 0.9).eye_height(0.65).client_tracking_range(8), attributes())
}
