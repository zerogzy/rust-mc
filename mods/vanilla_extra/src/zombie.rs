//! 僵尸。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/zombie/Zombie.java

use modapi::{Attribute, AttributeSupplier, EntityClass, EntityKey, EntityTypeBuilder, Goal, MobCategory, Registrar, Sounds};

const SOUNDS: Sounds =
    Sounds { ambient: "minecraft:entity.zombie.ambient", baby_ambient: "minecraft:entity.zombie.ambient", hurt: "minecraft:entity.zombie.hurt", death: "minecraft:entity.zombie.death" };

fn class() -> EntityClass {
    EntityClass::monster()
        .goal(8, Goal::LookAtPlayer { distance: 8.0 })
        .goal(8, Goal::RandomLookAround)
        .sounds(SOUNDS)
}

/// `Zombie.createAttributes`。
fn attributes() -> AttributeSupplier {
    AttributeSupplier::monster().add(Attribute::FollowRange, 35.0).add(Attribute::MovementSpeed, 0.23).add(Attribute::AttackDamage, 3.0).add(Attribute::Armor, 2.0)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    crate::mob(r, "zombie", EntityTypeBuilder::of(class(), MobCategory::Monster).sized(0.6, 1.95).eye_height(1.74).client_tracking_range(8), attributes())
}
