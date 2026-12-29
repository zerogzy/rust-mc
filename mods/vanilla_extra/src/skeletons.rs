//! 骷髅的几个变种：流浪者、沼骸、焦骸。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/skeleton/{Stray,Bogged,Parched}.java

use crate::skeleton::{self, SkeletonData};
use modapi::{
    Attribute, AttributeSupplier, Difficulty, Effect, EntityClass, EntityKey, EntityRef, EntityTypeBuilder, GoalBehaviour, GoalCtx, Heightmap, IVec3, Interaction, MobCategory, MobEffectInstance, Operation, RangedBowAttackGoal,
    Registrar, Sounds, SpawnCtx, SpawnPlacementType, SpawnRule, Used, check_monster_spawn_rules, check_surface_monsters_spawn_rules, mob_flag,
};

const STRAY: Sounds = Sounds { ambient: "minecraft:entity.stray.ambient", baby_ambient: "minecraft:entity.stray.ambient", hurt: "minecraft:entity.stray.hurt", death: "minecraft:entity.stray.death" };
const BOGGED: Sounds = Sounds { ambient: "minecraft:entity.bogged.ambient", baby_ambient: "minecraft:entity.bogged.ambient", hurt: "minecraft:entity.bogged.hurt", death: "minecraft:entity.bogged.death" };
const PARCHED: Sounds = Sounds { ambient: "minecraft:entity.parched.ambient", baby_ambient: "minecraft:entity.parched.ambient", hurt: "minecraft:entity.parched.hurt", death: "minecraft:entity.parched.death" };

fn stray_bow() -> Box<dyn GoalBehaviour> {
    Box::new(RangedBowAttackGoal::new(1.0, skeleton::attack_interval, 15.0, |c, t, power| skeleton::shoot(c, t, power, Some(MobEffectInstance::new(Effect::Slowness, 600, 0)))))
}

fn bogged_bow() -> Box<dyn GoalBehaviour> {
    Box::new(RangedBowAttackGoal::new(1.0, slow_interval, 15.0, |c: &mut GoalCtx, t: EntityRef, power| skeleton::shoot(c, t, power, Some(MobEffectInstance::new(Effect::Poison, 100, 0)))))
}

fn parched_bow() -> Box<dyn GoalBehaviour> {
    Box::new(RangedBowAttackGoal::new(1.0, slow_interval, 15.0, |c: &mut GoalCtx, t: EntityRef, power| skeleton::shoot(c, t, power, Some(MobEffectInstance::new(Effect::Weakness, 600, 0)))))
}

/// 沼骸、焦骸射得慢：70 刻一箭，困难 50 刻。
fn slow_interval(c: &GoalCtx) -> i32 {
    if c.difficulty() == Difficulty::Hard { 50 } else { 70 }
}

/// `Stray.checkStraySpawnRules`：头上的细雪不算挡着天。
fn check_stray_spawn_rules(c: &SpawnCtx) -> bool {
    let mut sky = c.pos + IVec3::Y;
    while modapi::reg().block(c.block(sky)).name == "powder_snow" {
        sky += IVec3::Y;
    }
    check_monster_spawn_rules(c) && c.can_see_sky(sky - IVec3::Y)
}

/// `Bogged.mobInteract`、`shear`：剪刀剪下头上的蘑菇，只剪得了一次。
fn shear(c: &mut Interaction) -> Used {
    if c.held != Some("shears") || c.mob().has(mob_flag::SHEARED) {
        return Used::Pass;
    }
    c.play_sound("minecraft:entity.bogged.shear", 1.0, 1.0);
    c.drop_from_shearing_loot_table("minecraft:shearing/bogged");
    let m = c.mob_mut();
    m.set(mob_flag::SHEARED, true);
    if let Some(d) = m.data_mut::<SkeletonData>() {
        d.sheared = true;
    }
    Used::Wear
}

fn weak() -> AttributeSupplier {
    skeleton::attributes().add(Attribute::MaxHealth, 16.0)
}

fn builder(class: EntityClass) -> EntityTypeBuilder {
    EntityTypeBuilder::of(class, MobCategory::Monster).sized(0.6, 1.99).eye_height(1.74).client_tracking_range(8)
}

fn add(r: &mut Registrar, name: &str, builder: EntityTypeBuilder, attributes: AttributeSupplier, rule: SpawnRule) -> EntityKey {
    let key = crate::mob(r, name, builder, attributes);
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, rule, Operation::And);
    key
}

pub fn bogged(r: &mut Registrar) -> EntityKey {
    // 剪没剪跟着存档，画的时候看标志：读回来以后第一刻补上
    let class = skeleton::class(bogged_bow).fields(skeleton::sheared_fields()).mob_interact(shear).tick(|c| {
        let sheared = c.mob().data::<SkeletonData>().is_some_and(|d| d.sheared);
        c.mob_mut().set(mob_flag::SHEARED, sheared);
    });
    add(r, "bogged", builder(class.step_sound("minecraft:entity.bogged.step").sounds(BOGGED)), weak(), check_monster_spawn_rules)
}

pub fn parched(r: &mut Registrar) -> EntityKey {
    let class = skeleton::class(parched_bow).fields(skeleton::fields()).can_be_affected(|e| e != Effect::Weakness);
    add(r, "parched", builder(class.step_sound("minecraft:entity.parched.step").sounds(PARCHED)), weak(), check_surface_monsters_spawn_rules)
}

pub fn stray(r: &mut Registrar) -> EntityKey {
    let class = skeleton::class(stray_bow).fields(skeleton::fields()).step_sound("minecraft:entity.stray.step").sounds(STRAY);
    add(r, "stray", builder(class).immune_to("stray_immune_to"), skeleton::attributes(), check_stray_spawn_rules)
}
