//! 洞穴蜘蛛。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/spider/CaveSpider.java

use crate::spider;
use modapi::{
    Attribute, Difficulty, Effect, EntityClass, EntityKey, EntityRef, EntityTypeBuilder, GoalCtx, Heightmap, MobCategory, MobEffectInstance, Operation, Registrar, SpawnPlacementType, check_monster_spawn_rules,
};

/// 它重写的 `finalizeSpawn` 什么也不做：没有随机的药水效果，也没有 `Mob` 的那几样随机。
fn class() -> EntityClass {
    spider::class().do_hurt_target(do_hurt_target)
}

/// 打中的中毒：普通 7 秒，困难 15 秒，简单没有。
fn do_hurt_target(c: &mut GoalCtx, e: EntityRef) -> bool {
    let hit = c.super_do_hurt_target(e);
    let seconds = match c.difficulty() {
        Difficulty::Normal => 7,
        Difficulty::Hard => 15,
        _ => 0,
    };
    if hit && seconds > 0 {
        c.add_effect_to(e, MobEffectInstance::new(Effect::Poison, seconds * 20, 0));
    }
    hit
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let ty = EntityTypeBuilder::of(class(), MobCategory::Monster).sized(0.7, 0.5).eye_height(0.45).client_tracking_range(8);
    let key = crate::mob(r, "cave_spider", ty, spider::attributes().add(Attribute::MaxHealth, 12.0));
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_monster_spawn_rules, Operation::And);
    key
}
