//! 骷髅。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/skeleton/AbstractSkeleton.java、Skeleton.java

use modapi::{Attribute, AttributeSupplier, EntityClass, EntityKey, EntityTypeBuilder, Goal, MobCategory, Registrar, Sounds};

const SOUNDS: Sounds = Sounds {
    ambient: "minecraft:entity.skeleton.ambient",
    baby_ambient: "minecraft:entity.skeleton.ambient",
    hurt: "minecraft:entity.skeleton.hurt",
    death: "minecraft:entity.skeleton.death",
};

fn class() -> EntityClass {
    EntityClass::monster()
        .goal(6, Goal::LookAtPlayer { distance: 8.0 })
        .goal(6, Goal::RandomLookAround)
        .sounds(SOUNDS)
}

/// `AbstractSkeleton.createAttributes`。
fn attributes() -> AttributeSupplier {
    AttributeSupplier::monster().add(Attribute::MovementSpeed, 0.25)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    crate::mob(r, "skeleton", EntityTypeBuilder::of(class(), MobCategory::Monster).sized(0.6, 1.99).eye_height(1.74).client_tracking_range(8), attributes())
}
