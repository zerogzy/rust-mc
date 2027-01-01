//! 骷髅。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/skeleton/AbstractSkeleton.java、Skeleton.java
//! 改动：没做的见变更的 debt.md（附魔）。

use modapi::{
    Attribute, AttributeSupplier, ConversionTracker, Difficulty, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, EquipmentSlot, Flags, Goal, GoalBehaviour, GoalCtx, Heightmap, MeleeAttackGoal, MobCategory, MobEffectInstance, Operation,
    RangedBowAttackGoal, Registrar, Sounds, SpawnFinish, SpawnPlacementType, check_monster_spawn_rules, mob_flag, serde_json::{Map, Value},
};

const SOUNDS: Sounds = Sounds {
    ambient: "minecraft:entity.skeleton.ambient",
    baby_ambient: "minecraft:entity.skeleton.ambient",
    hurt: "minecraft:entity.skeleton.hurt",
    death: "minecraft:entity.skeleton.death",
};

/// 随存档的开关；捡东西还没做，只有发射器看它肯不肯穿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkeletonData {
    pub can_pick_up_loot: bool,
    /// 冻了多久了（`freezingTracker`）；只有骷髅会变。
    pub freezing: ConversionTracker,
    /// 沼骸头上的蘑菇剪掉了。
    pub sheared: bool,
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

/// 骷髅一类共用的（`AbstractSkeleton.registerGoals`）；`bow` 是各自的拉弓。存档的字段、叫声各自登记。
pub(crate) fn class(bow: fn() -> Box<dyn GoalBehaviour>) -> EntityClass {
    EntityClass::monster()
        .goal(2, Goal::RestrictSun)
        .goal(3, Goal::FleeSun { speed: 1.0 })
        .goal(3, Goal::AvoidEntity { avoid: "minecraft:wolf", max_dist: 6.0, walk: 1.0, sprint: 1.2 })
        .goal(4, Goal::Custom { name: "RangedBowAttackGoal", new: bow })
        .goal(4, Goal::Custom { name: "MeleeAttackGoal", new: || Box::new(SkeletonMeleeGoal(MeleeAttackGoal::new(1.2, false))) })
        .goal(5, Goal::WaterAvoidingRandomStroll { speed: 1.0 })
        .goal(6, Goal::LookAtPlayer { distance: 8.0 })
        .goal(6, Goal::RandomLookAround)
        .target_goal(1, Goal::HurtByTarget { ignore: &[], alert_others: false })
        .target_goal(2, Goal::NearestAttackableTarget { target: "minecraft:player", must_see: true })
        .target_goal(3, Goal::NearestAttackableTarget { target: crate::iron_golem::NAME, must_see: true })
        .can_pick_up_loot(|m| m.data::<SkeletonData>().is_some_and(|d| d.can_pick_up_loot))
        .finalize_spawn(finalize_spawn)
        .sinks()
        .never_baby()
}

fn save_loot(d: &SkeletonData, out: &mut Map<String, Value>) {
    out.insert("CanPickUpLoot".into(), d.can_pick_up_loot.into());
}

fn flag(input: &Map<String, Value>, k: &str) -> bool {
    input.get(k).and_then(Value::as_bool).unwrap_or(false)
}

/// 只存捡不捡东西的（流浪者、焦骸）。
pub(crate) fn fields() -> EntityFields {
    EntityFields::of(SkeletonData::default).save(save_loot).read(|d, input| d.can_pick_up_loot = flag(input, "CanPickUpLoot")).into()
}

/// 沼骸另外存剪没剪。
pub(crate) fn sheared_fields() -> EntityFields {
    EntityFields::of(SkeletonData::default)
        .save(|d, out| {
            save_loot(d, out);
            out.insert("sheared".into(), d.sheared.into());
        })
        .read(|d, input| (d.can_pick_up_loot, d.sheared) = (flag(input, "CanPickUpLoot"), flag(input, "sheared")))
        .into()
}

/// 骷髅另外存冻了多久。
fn freezing_fields() -> EntityFields {
    EntityFields::of(SkeletonData::default)
        .save(|d, out| {
            save_loot(d, out);
            out.insert("FreezingTime".into(), d.freezing.affliction_time.into());
            out.insert("StrayConversionTime".into(), d.freezing.conversion_time.unwrap_or(-1).into());
        })
        .read(|d, input| {
            let int = |k: &str, or: i64| input.get(k).and_then(Value::as_i64).unwrap_or(or) as i32;
            d.can_pick_up_loot = flag(input, "CanPickUpLoot");
            d.freezing = ConversionTracker { affliction_time: int("FreezingTime", 0), conversion_time: Some(int("StrayConversionTime", -1)).filter(|&t| t != -1) };
        })
        .into()
}

/// 在细雪里 140 刻开始抖，再 300 刻变成流浪者（`Skeleton.freezingTracker`）。
fn tick(c: &mut GoalCtx) {
    let cold = c.is_in_powder_snow();
    let Some(d) = c.mob_mut().data_mut::<SkeletonData>() else { return };
    let done = d.freezing.tick(cold, 140, 300);
    let (converting, can_pick_up_loot) = (d.freezing.conversion_time.is_some(), d.can_pick_up_loot);
    c.mob_mut().set(mob_flag::CONVERTING, converting);
    let to = done.then(|| {
        c.convert_to("minecraft:stray", |s| {
            if let Some(d) = s.mob_mut().data_mut::<SkeletonData>() {
                d.can_pick_up_loot = can_pick_up_loot;
            }
        })
    });
    if to.flatten().is_some() {
        let pitch = (c.random_float() - c.random_float()) * 0.2 + 1.0;
        c.play_sound("minecraft:entity.skeleton.converted_to_stray", 2.0, pitch);
    }
}

/// `getAttackInterval`、`getHardAttackInterval`
pub(crate) fn attack_interval(c: &GoalCtx) -> i32 {
    if c.difficulty() == Difficulty::Hard { 20 } else { 40 }
}

/// `performRangedAttack`
fn perform_ranged_attack(c: &mut GoalCtx, target: EntityRef, power: f32) {
    shoot(c, target, power, None);
}

/// `effect` 是箭上带的（各种的 `getArrow`）。
pub(crate) fn shoot(c: &mut GoalCtx, target: EntityRef, power: f32, effect: Option<MobEffectInstance>) {
    let Some(t) = c.entity(target) else { return };
    // 箭从眼睛下面 0.1 出来（`AbstractArrow` 的构造）
    let from = c.eye_position() - modapi::DVec3::Y * 0.1;
    let mut d = t.pos - c.position();
    d.y = t.pos.y + (t.bbox.max.y - t.bbox.min.y) / 3.0 - from.y + d.x.hypot(d.z) * 0.2;
    // rangedAttackUncertainty
    let uncertainty = 14 - c.difficulty().id() as i32 * 4;
    let arrow = c.shoot_arrow(from, d, 1.6, uncertainty as f64, power as f64);
    if let (Some(id), Some(e)) = (arrow, effect) {
        c.add_arrow_effect(id, e);
    }
    let pitch = 1.0 / (c.random_float() * 0.4 + 0.8);
    c.play_sound("minecraft:entity.skeleton.shoot", 1.0, pitch);
}

fn finalize_spawn(c: &mut SpawnFinish) {
    c.populate_default_equipment_slots();
    c.equip(EquipmentSlot::MainHand, "bow");
    c.populate_default_equipment_enchantments();
    let can_pick_up_loot = c.random_float() < 0.55 * c.difficulty.special_multiplier();
    if let Some(d) = c.mob_mut().data_mut::<SkeletonData>() {
        d.can_pick_up_loot = can_pick_up_loot;
    }
}

/// `AbstractSkeleton.createAttributes`。
pub(crate) fn attributes() -> AttributeSupplier {
    AttributeSupplier::monster().add(Attribute::MovementSpeed, 0.25)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let own = class(|| Box::new(RangedBowAttackGoal::new(1.0, attack_interval, 15.0, perform_ranged_attack))).fields(freezing_fields()).tick(tick).step_sound("minecraft:entity.skeleton.step").sounds(SOUNDS);
    let key = crate::mob(r, "skeleton", EntityTypeBuilder::of(own, MobCategory::Monster).sized(0.6, 1.99).eye_height(1.74).client_tracking_range(8), attributes());
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_monster_spawn_rules, Operation::And);
    key
}
