//! 苦力怕。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/Creeper.java、ai/goal/SwellGoal.java

use modapi::{Attribute, AttributeSupplier, EntityClass, EntityKey, EntityTypeBuilder, Goal, MobCategory, Registrar, Sounds};

const SOUNDS: Sounds = Sounds { ambient: "", baby_ambient: "", hurt: "minecraft:entity.creeper.hurt", death: "minecraft:entity.creeper.death" };

fn class() -> EntityClass {
    EntityClass::monster()
        .goal(6, Goal::LookAtPlayer { distance: 8.0 })
        .goal(6, Goal::RandomLookAround)
        .sounds(SOUNDS)
}

/// `Creeper.createAttributes`。
fn attributes() -> AttributeSupplier {
    AttributeSupplier::monster().add(Attribute::MovementSpeed, 0.25)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    crate::mob(r, "creeper", EntityTypeBuilder::of(class(), MobCategory::Monster).sized(0.6, 1.7).client_tracking_range(8), attributes())
}
