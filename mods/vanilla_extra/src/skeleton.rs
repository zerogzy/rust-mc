//! 骷髅。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/skeleton/AbstractSkeleton.java、Skeleton.java
//! 改动：没做的见变更的 debt.md（冻成流浪者、附魔）。

use modapi::{
    Attribute, AttributeSupplier, Difficulty, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, EquipmentSlot, Flags, Goal, GoalBehaviour, GoalCtx, Heightmap, MeleeAttackGoal, MobCategory, Operation,
    RangedBowAttackGoal, Registrar, Sounds, SpawnFinish, SpawnPlacementType, check_monster_spawn_rules, serde_json::Value,
};

const SOUNDS: Sounds = Sounds {
    ambient: "minecraft:entity.skeleton.ambient",
    baby_ambient: "minecraft:entity.skeleton.ambient",
    hurt: "minecraft:entity.skeleton.hurt",
    death: "minecraft:entity.skeleton.death",
};

/// 随存档的开关；捡东西还没做，只记着。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkeletonData {
    pub can_pick_up_loot: bool,
}

/// 手里没有弓时的近战（`AbstractSkeleton.meleeGoal`）。原版换了手里的东西就换 Goal（`reassessWeaponGoal`），
/// 这里两个都登记，各看手里有没有弓。
struct SkeletonMeleeGoal(MeleeAttackGoal);

impl GoalBehaviour for SkeletonMeleeGoal {
    fn flags(&self) -> Flags {
        self.0.flags()
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.mob().is_holding("bow") && self.0.can_use(c)
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.mob().is_holding("bow") && self.0.can_continue_to_use(c)
    }
    fn requires_update_every_tick(&self) -> bool {
        self.0.requires_update_every_tick()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.0.start(c);
        c.set_aggressive(true);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        self.0.stop(c);
        c.set_aggressive(false);
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.0.tick(c);
    }
}

fn class() -> EntityClass {
    EntityClass::monster()
        .goal(2, Goal::RestrictSun)
        .goal(3, Goal::FleeSun { speed: 1.0 })
        .goal(3, Goal::AvoidEntity { avoid: "minecraft:wolf", max_dist: 6.0, walk: 1.0, sprint: 1.2 })
        .goal(4, Goal::Custom { name: "RangedBowAttackGoal", new: || Box::new(RangedBowAttackGoal::new(1.0, attack_interval, 15.0, perform_ranged_attack)) })
        .goal(4, Goal::Custom { name: "MeleeAttackGoal", new: || Box::new(SkeletonMeleeGoal(MeleeAttackGoal::new(1.2, false))) })
        .goal(5, Goal::WaterAvoidingRandomStroll { speed: 1.0 })
        .goal(6, Goal::LookAtPlayer { distance: 8.0 })
        .goal(6, Goal::RandomLookAround)
        .target_goal(1, Goal::HurtByTarget { ignore: &[], alert_others: false })
        .target_goal(2, Goal::NearestAttackableTarget { target: "minecraft:player", must_see: true })
        .fields(
            EntityFields::of(SkeletonData::default)
                .save(|d, out| {
                    out.insert("CanPickUpLoot".into(), d.can_pick_up_loot.into());
                })
                .read(|d, input| d.can_pick_up_loot = input.get("CanPickUpLoot").and_then(Value::as_bool).unwrap_or(false)),
        )
        .finalize_spawn(finalize_spawn)
        .step_sound("minecraft:entity.skeleton.step")
        .sounds(SOUNDS)
        .never_baby()
}

/// `getAttackInterval`、`getHardAttackInterval`
fn attack_interval(c: &GoalCtx) -> i32 {
    if c.difficulty() == Difficulty::Hard { 20 } else { 40 }
}

/// `performRangedAttack`
fn perform_ranged_attack(c: &mut GoalCtx, target: EntityRef, power: f32) {
    let Some(t) = c.entity(target) else { return };
    // 箭从眼睛下面 0.1 出来（`AbstractArrow` 的构造）
    let from = c.eye_position() - modapi::DVec3::Y * 0.1;
    let mut d = t.pos - c.position();
    d.y = t.pos.y + (t.bbox.max.y - t.bbox.min.y) / 3.0 - from.y + d.x.hypot(d.z) * 0.2;
    // rangedAttackUncertainty
    let uncertainty = 14 - c.difficulty().id() as i32 * 4;
    c.shoot_arrow(from, d, 1.6, uncertainty as f64, power as f64);
    let pitch = 1.0 / (c.random_float() * 0.4 + 0.8);
    c.play_sound("minecraft:entity.skeleton.shoot", 1.0, pitch);
}

fn finalize_spawn(c: &mut SpawnFinish) {
    c.populate_default_equipment_slots();
    c.equip(EquipmentSlot::MainHand, "bow");
    let can_pick_up_loot = c.random_float() < 0.55 * c.difficulty.special_multiplier();
    if let Some(d) = c.mob_mut().data_mut::<SkeletonData>() {
        d.can_pick_up_loot = can_pick_up_loot;
    }
}

/// `AbstractSkeleton.createAttributes`。
fn attributes() -> AttributeSupplier {
    AttributeSupplier::monster().add(Attribute::MovementSpeed, 0.25)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let key = crate::mob(r, "skeleton", EntityTypeBuilder::of(class(), MobCategory::Monster).sized(0.6, 1.99).eye_height(1.74).client_tracking_range(8), attributes());
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_monster_spawn_rules, Operation::And);
    key
}
