//! 僵尸。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/zombie/Zombie.java、ai/goal/ZombieAttackGoal.java
//! 改动：没做的见变更的 debt.md（骑鸡、破门、踩海龟蛋、用矛、淹成溺尸（溺尸那一批补））。

use modapi::{
    Attribute, AttributeModifier, AttributeSupplier, Cause, ConversionTracker, Difficulty, EntityClass, EntityFields, EntityKey, EntityRef, EntitySpawnReason, EntityTypeBuilder, EquipmentSlot, Flags, Goal, GoalBehaviour, GoalCtx, Heightmap,
    IVec3, Identifier, MeleeAttackGoal, Mob, MobCategory, ModifierOperation, Operation, Registrar, Sounds, SpawnFinish, SpawnPlacementType, check_monster_spawn_rules, serde_json::Value,
};

const SOUNDS: Sounds =
    Sounds { ambient: "minecraft:entity.zombie.ambient", baby_ambient: "minecraft:entity.zombie.ambient", hurt: "minecraft:entity.zombie.hurt", death: "minecraft:entity.zombie.death" };

/// `Attributes.SPAWN_REINFORCEMENTS_CHANCE`
pub const SPAWN_REINFORCEMENTS_CHANCE: Attribute = Attribute::Other("minecraft:spawn_reinforcements");
const LEADER_ZOMBIE_BONUS_ID: &str = "minecraft:leader_zombie_bonus";
const CALLER_CHARGE_ID: &str = "minecraft:reinforcement_caller_charge";
const CALLEE_CHARGE_ID: &str = "minecraft:reinforcement_callee_charge";

/// 随存档的两个开关。破门还没做，只记着；捡东西也没做，只有发射器看它肯不肯穿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ZombieData {
    pub can_break_doors: bool,
    pub can_pick_up_loot: bool,
    /// 泡在水里多久了（`drowningTracker`）；会变的才走。
    pub drowning: ConversionTracker,
    /// 只有僵尸村民用。
    pub villager: crate::zombie_villager::VillagerData,
    /// 同上：替村民带着的、治到哪了。
    pub carried: Option<Box<crate::curing::Carried>>,
}

/// `Zombie.ZombieGroupData`
pub(crate) struct ZombieGroupData {
    pub(crate) is_baby: bool,
}

/// `ZombieAttackGoal`：快打到的时候举起手。
struct ZombieAttackGoal {
    melee: MeleeAttackGoal,
    raise_arm_ticks: i32,
}

impl GoalBehaviour for ZombieAttackGoal {
    fn flags(&self) -> Flags {
        self.melee.flags()
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        self.melee.can_use(c)
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        self.melee.can_continue_to_use(c)
    }
    fn requires_update_every_tick(&self) -> bool {
        self.melee.requires_update_every_tick()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.melee.start(c);
        self.raise_arm_ticks = 0;
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        self.melee.stop(c);
        c.set_aggressive(false);
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.melee.tick(c);
        self.raise_arm_ticks += 1;
        // getAttackInterval() / 2
        c.set_aggressive(self.raise_arm_ticks >= 5 && self.melee.ticks_until_next_attack() < 10);
    }
}

type Fields = modapi::serde_json::Map<String, Value>;

pub(crate) fn save(d: &ZombieData, out: &mut Fields) {
    out.insert("CanBreakDoors".into(), d.can_break_doors.into());
    out.insert("CanPickUpLoot".into(), d.can_pick_up_loot.into());
    out.insert("InWaterTime".into(), d.drowning.affliction_time.into());
    out.insert("DrownedConversionTime".into(), d.drowning.conversion_time.unwrap_or(-1).into());
}

pub(crate) fn read(d: &mut ZombieData, input: &Fields) {
    let on = |k: &str| input.get(k).and_then(Value::as_bool).unwrap_or(false);
    let int = |k: &str, or: i64| input.get(k).and_then(Value::as_i64).unwrap_or(or) as i32;
    d.drowning = ConversionTracker { affliction_time: int("InWaterTime", 0), conversion_time: Some(int("DrownedConversionTime", -1)).filter(|&t| t != -1) };
    (d.can_break_doors, d.can_pick_up_loot) = (on("CanBreakDoors"), on("CanPickUpLoot"));
}

/// 僵尸一类共用的 Goal、字段（`Zombie.registerGoals`）。
pub(crate) fn class() -> EntityClass {
    EntityClass::monster()
        .sinks()
        .goal(3, Goal::Custom { name: "ZombieAttackGoal", new: || Box::new(ZombieAttackGoal { melee: MeleeAttackGoal::new(1.0, false), raise_arm_ticks: 0 }) })
        .goal(6, Goal::Custom { name: "MoveThroughVillageGoal", new: || Box::new(crate::village_night::MoveThroughVillageGoal::new(1.0, true, 4)) })
        .goal(7, Goal::WaterAvoidingRandomStroll { speed: 1.0 })
        .goal(8, Goal::LookAtPlayer { distance: 8.0 })
        .goal(8, Goal::RandomLookAround)
        .target_goal(1, Goal::HurtByTarget { ignore: &[], alert_others: true })
        .target_goal(2, Goal::NearestAttackableTarget { target: "minecraft:player", must_see: true })
        .target_goal(3, Goal::NearestAttackableTarget { target: "minecraft:villager", must_see: false })
        .target_goal(3, Goal::NearestAttackableTarget { target: crate::iron_golem::NAME, must_see: true })
        .fields(EntityFields::of(ZombieData::default).save(save).read(read))
        .can_pick_up_loot(|m| m.data::<ZombieData>().is_some_and(|d| d.can_pick_up_loot))
        .finalize_spawn(finalize_spawn)
        .do_hurt_target(do_hurt_target)
        .hurt_server(hurt_server)
        .killed_entity(crate::curing::killed_entity)
        .step_sound("minecraft:entity.zombie.step")
        .sounds(SOUNDS)
        .baby_sized(0.49, 0.98, 0.775)
        .baby_speed(0.5)
}

pub(crate) fn finalize_spawn(c: &mut SpawnFinish) {
    let k = c.difficulty.special_multiplier();
    // 变过来的不掷，照原来的
    let can_pick_up_loot = (c.reason != EntitySpawnReason::Conversion).then(|| c.random_float() < 0.55 * k);
    // 一群的第一只定整群大小
    let is_baby = match c.group.as_ref().and_then(|g| g.downcast_ref::<ZombieGroupData>()) {
        Some(g) => g.is_baby,
        None => {
            let is_baby = c.random_float() < 0.05;
            *c.group = Some(Box::new(ZombieGroupData { is_baby }));
            is_baby
        }
    };
    if is_baby || c.mob().baby() {
        c.mob_mut().set_baby(true);
    }
    let mut can_break_doors = c.random_float() < k * 0.1;
    if c.reason != EntitySpawnReason::Conversion {
        populate_default_equipment_slots(c);
        c.populate_default_equipment_enchantments();
    }
    can_break_doors |= handle_attributes(c, k);
    if let Some(d) = c.mob_mut().data_mut::<ZombieData>() {
        (d.can_break_doors, d.can_pick_up_loot) = (can_break_doors, can_pick_up_loot.unwrap_or(d.can_pick_up_loot));
    }
}

/// `handleAttributes`：返回 true = 是带头的，会破门。变过来的不回满血。
pub(crate) fn handle_attributes(c: &mut SpawnFinish, k: f32) -> bool {
    let chance = c.random_float() as f64 * 0.1;
    c.mob_mut().set_attribute_base(SPAWN_REINFORCEMENTS_CHANCE, Some(chance));
    let knockback = c.random_float() as f64 * 0.05;
    c.add_permanent_modifier(Attribute::KnockbackResistance, "minecraft:random_spawn_bonus", knockback, ModifierOperation::AddValue);
    let follow = (c.random_float() * 1.5 * k) as f64;
    if follow > 1.0 {
        c.add_permanent_modifier(Attribute::FollowRange, "minecraft:zombie_random_spawn_bonus", follow, ModifierOperation::AddMultipliedTotal);
    }
    if c.random_float() >= k * 0.05 {
        return false;
    }
    let more = c.random_float() as f64 * 0.25 + 0.5;
    c.add_permanent_modifier(SPAWN_REINFORCEMENTS_CHANCE, LEADER_ZOMBIE_BONUS_ID, more, ModifierOperation::AddValue);
    let health = c.random_float() as f64 * 3.0 + 1.0;
    c.add_permanent_modifier(Attribute::MaxHealth, LEADER_ZOMBIE_BONUS_ID, health, ModifierOperation::AddMultipliedTotal);
    if c.reason != EntitySpawnReason::Conversion {
        let m = c.mob_mut();
        m.health = m.attribute_value(Attribute::MaxHealth) as f32;
    }
    true
}

fn populate_default_equipment_slots(c: &mut SpawnFinish) {
    c.populate_default_equipment_slots();
    if c.random_float() < if c.difficulty.difficulty() == Difficulty::Hard { 0.05 } else { 0.01 } {
        let weapon = match c.random_int(6) {
            0 => "iron_sword",
            1 => "iron_spear",
            _ => "iron_shovel",
        };
        c.equip(EquipmentSlot::MainHand, weapon);
    }
}

pub(crate) fn do_hurt_target(c: &mut GoalCtx, e: EntityRef) -> bool {
    let hit = c.super_do_hurt_target(e);
    if hit {
        let k = c.current_difficulty().effective_difficulty();
        if c.item_by_slot(EquipmentSlot::MainHand).is_none() && c.mob().on_fire() && c.random_float() < k * 0.3 {
            // igniteForSeconds(2 * (int) k)
            c.ignite(e, 2 * k as i32 * 20);
        }
    }
    hit
}

/// 困难难度下挨了打叫增援。
fn hurt_server(c: &mut GoalCtx, _cause: Cause, by: Option<EntityRef>) {
    let Some(target) = c.target().or(by) else { return };
    if c.difficulty() != Difficulty::Hard || c.random_float() as f64 >= c.attribute_value(SPAWN_REINFORCEMENTS_CHANCE) || !c.is_spawning_monsters() {
        return;
    }
    let (kind, at) = (c.mob().kind, c.position().floor().as_ivec3());
    for _ in 0..50 {
        let mut far = || (c.random_int(34) + 7) * (c.random_int(3) - 1);
        let p = at + IVec3::new(far(), far(), far());
        let Some(id) = c.try_spawn(kind, p, EntitySpawnReason::Reinforcement, 7.0) else { continue };
        c.set_target_of(id, target);
        let charge = |id: &str, amount: f64| AttributeModifier { id: Identifier::parse(id).expect("修饰符的 id"), amount, operation: ModifierOperation::AddValue };
        let was = c.mob().get_modifier(SPAWN_REINFORCEMENTS_CHANCE, charge(CALLER_CHARGE_ID, 0.0).id).map_or(0.0, |m| m.amount);
        c.add_modifier(SPAWN_REINFORCEMENTS_CHANCE, charge(CALLER_CHARGE_ID, was - 0.05), true);
        if let Some(m) = c.other_mut(id) {
            m.add_modifier(SPAWN_REINFORCEMENTS_CHANCE, charge(CALLEE_CHARGE_ID, -0.05), true);
        }
        break;
    }
}

/// `Zombie.createAttributes`。
pub(crate) fn attributes() -> AttributeSupplier {
    AttributeSupplier::monster()
        .add(Attribute::FollowRange, 35.0)
        .add(Attribute::MovementSpeed, 0.23)
        .add(Attribute::AttackDamage, 3.0)
        .add(Attribute::Armor, 2.0)
        .add(SPAWN_REINFORCEMENTS_CHANCE, 0.0)
}

/// `Zombie.getBaseExperienceReward`：小的是 2.5 倍，去掉小数。
pub fn xp(m: &Mob) -> i32 {
    if m.baby() { 12 } else { 5 }
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let key = crate::mob(r, "zombie", EntityTypeBuilder::of(class(), MobCategory::Monster).sized(0.6, 1.95).eye_height(1.74).client_tracking_range(8).experience(xp), attributes());
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_monster_spawn_rules, Operation::And);
    key
}
