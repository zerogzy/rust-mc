//! 尸壳。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/zombie/Husk.java
//! 改动：没做的见变更的 debt.md（骑着骆驼尸壳、带着焦骸一起来）。

use crate::zombie::{self, ZombieData};
use modapi::{
    Effect, EntityClass, EntityKey, EntityRef, EntitySpawnReason, EntityTypeBuilder, EquipmentSlot, GoalCtx, Heightmap, MobCategory, MobEffectInstance, Operation, Registrar, Sounds, SpawnFinish, SpawnPlacementType,
    check_surface_monsters_spawn_rules, mob_flag,
};

const SOUNDS: Sounds = Sounds { ambient: "minecraft:entity.husk.ambient", baby_ambient: "minecraft:entity.husk.ambient", hurt: "minecraft:entity.husk.hurt", death: "minecraft:entity.husk.death" };

fn class() -> EntityClass {
    zombie::class().tick(tick).finalize_spawn(finalize_spawn).do_hurt_target(do_hurt_target).step_sound("minecraft:entity.husk.step").sounds(SOUNDS).baby_sized(0.49, 0.98, 0.825)
}

/// 头泡在水里 600 刻开始抖，再 300 刻变成僵尸（`Zombie.drowningTracker`）。
fn tick(c: &mut GoalCtx) {
    let wet = c.is_eye_in_water();
    let Some(d) = c.mob_mut().data_mut::<ZombieData>() else { return };
    let done = d.drowning.tick(wet, 600, 300);
    let (converting, was) = (d.drowning.conversion_time.is_some(), d.clone());
    c.mob_mut().set(mob_flag::CONVERTING, converting);
    if !done {
        return;
    }
    let to = c.convert_to("minecraft:zombie", |z| {
        let k = z.difficulty.special_multiplier();
        let leader = zombie::handle_attributes(z, k);
        if let Some(d) = z.mob_mut().data_mut::<ZombieData>() {
            (d.can_break_doors, d.can_pick_up_loot) = (was.can_break_doors || leader, was.can_pick_up_loot);
        }
    });
    if to.is_some() {
        let pitch = (c.random_float() - c.random_float()) * 0.2 + 1.0;
        c.play_sound("minecraft:entity.husk.converted_to_zombie", 2.0, pitch);
    }
}

/// 空着手打中的，饿一阵：140 刻乘区域难度的整数部分。
fn do_hurt_target(c: &mut GoalCtx, e: EntityRef) -> bool {
    let hit = zombie::do_hurt_target(c, e);
    if hit && c.item_by_slot(EquipmentSlot::MainHand).is_none() {
        let k = c.current_difficulty().effective_difficulty();
        c.add_effect_to(e, MobEffectInstance::new(Effect::Hunger, 140 * k as i32, 0));
    }
    hit
}

fn finalize_spawn(c: &mut SpawnFinish) {
    zombie::finalize_spawn(c);
    if c.reason != EntitySpawnReason::Conversion {
        let can = c.random_float() < 0.55 * c.difficulty.special_multiplier();
        if let Some(d) = c.mob_mut().data_mut::<ZombieData>() {
            d.can_pick_up_loot = can;
        }
    }
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let key = crate::mob(r, "husk", EntityTypeBuilder::of(class(), MobCategory::Monster).sized(0.6, 1.95).eye_height(1.74).client_tracking_range(8).experience(zombie::xp), zombie::attributes());
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_surface_monsters_spawn_rules, Operation::And);
    key
}
