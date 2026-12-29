//! 几种动物共用的。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/AgeableMob.java、world/entity/animal/Animal.java

use modapi::{SpawnCtx, SpawnFinish};

/// `AgeableMobGroupData`：这一群已经放了几只。
struct AgeableMobGroupData(i32);

/// `AgeableMob.finalizeSpawn`：头一只后面的，每只 `baby_spawn_chance` 是小的。
pub fn finalize_spawn(c: &mut SpawnFinish, baby_spawn_chance: f32) {
    let size = match c.group.as_mut().and_then(|g| g.downcast_mut::<AgeableMobGroupData>()) {
        Some(g) => {
            g.0 += 1;
            g.0 - 1
        }
        None => {
            *c.group = Some(Box::new(AgeableMobGroupData(1)));
            0
        }
    };
    if size > 0 && c.random_float() <= baby_spawn_chance {
        c.mob_mut().set_baby(true);
    }
}

/// `isBrightEnoughToSpawn`
pub fn is_bright_enough_to_spawn(c: &SpawnCtx) -> bool {
    c.light > 8
}

/// `checkAnimalSpawnRules`
pub fn check_animal_spawn_rules(c: &SpawnCtx) -> bool {
    c.below_is("animals_spawnable_on") && is_bright_enough_to_spawn(c)
}
