//! 北极熊。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/animal/polarbear/PolarBear.java
//! 改动：站起来的进度由服务端数、一起同步（design.md D3）；没做的见变更的 debt.md。

use crate::anger::{self, Anger, NeutralMob, ResetUniversalAnger};
use crate::animal;
use modapi::{
    Attribute, AttributeSupplier, DVec3, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, Flags, Goal, GoalBehaviour, GoalCtx, Heightmap, HurtByTargetGoal, MeleeAttackGoal, Mob, MobCategory, NearestAttackableTargetGoal,
    Operation, Registrar, Sounds, SpawnCtx, SpawnPlacementType,
};

const SOUNDS: Sounds = Sounds { ambient: "minecraft:entity.polar_bear.ambient", baby_ambient: "minecraft:entity.polar_bear.ambient_baby", hurt: "minecraft:entity.polar_bear.hurt", death: "minecraft:entity.polar_bear.death" };

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PolarBearData {
    pub standing: bool,
    /// 站起来的进度，上一刻的、这一刻的，0 到 6（`clientSideStandAnimationO`、`clientSideStandAnimation`）。
    pub stand: [u8; 2],
    warning_sound_ticks: i32,
    pub anger: Anger,
}

impl NeutralMob for PolarBearData {
    fn anger(&self) -> &Anger {
        &self.anger
    }
    fn anger_mut(&mut self) -> &mut Anger {
        &mut self.anger
    }
}

fn set_standing(c: &mut GoalCtx, on: bool) {
    if let Some(d) = c.data_mut::<PolarBearData>() {
        d.standing = on;
    }
}

/// `playWarningSound`
fn play_warning_sound(c: &mut GoalCtx) {
    let Some(d) = c.data_mut::<PolarBearData>().filter(|d| d.warning_sound_ticks <= 0) else { return };
    d.warning_sound_ticks = 40;
    // makeSound：音高照 getVoicePitch
    let pitch = (c.random_float() - c.random_float()) * 0.2 + if c.mob().baby() { 1.5 } else { 1.0 };
    c.play_sound("minecraft:entity.polar_bear.warning", 1.0, pitch);
}

/// `tick` 里 `super.tick()` 后面的。
fn after_tick(c: &mut GoalCtx) {
    if let Some(d) = c.data_mut::<PolarBearData>() {
        let now = d.stand[1];
        d.stand = [now, if d.standing { (now + 1).min(6) } else { now.saturating_sub(1) }];
        d.warning_sound_ticks = (d.warning_sound_ticks - 1).max(0);
    }
    anger::update::<PolarBearData>(c);
}

/// `PolarBearMeleeAttackGoal`
struct PolarBearMeleeAttack(MeleeAttackGoal);

impl GoalBehaviour for PolarBearMeleeAttack {
    fn flags(&self) -> Flags {
        self.0.flags()
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0.can_use(c)
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0.can_continue_to_use(c)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.0.start(c);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        set_standing(c, false);
        self.0.stop(c);
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.0.tick_with(c, |goal, c, target| {
            let reach = target.bbox.max.x - target.bbox.min.x + 3.0;
            if goal.can_perform_attack(c, target.entity) {
                goal.reset_attack_cooldown();
                c.do_hurt_target(target.entity);
                set_standing(c, false);
            } else if c.position().distance_squared(target.pos) < reach * reach {
                if goal.is_time_to_attack() {
                    set_standing(c, false);
                    goal.reset_attack_cooldown();
                }
                if goal.ticks_until_next_attack() <= 10 {
                    set_standing(c, true);
                    play_warning_sound(c);
                }
            } else {
                goal.reset_attack_cooldown();
                set_standing(c, false);
            }
        });
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
    fn act(&self) -> modapi::Act {
        self.0.act()
    }
}

/// `PolarBearHurtByTargetGoal`：小熊挨了打只叫来大熊，自己不还手。
struct PolarBearHurtByTarget(HurtByTargetGoal);

impl GoalBehaviour for PolarBearHurtByTarget {
    fn flags(&self) -> Flags {
        self.0.flags()
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0.can_use(c)
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0.can_continue_to_use(c)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.0.start(c);
        if c.mob().baby() {
            if let Some((by, _)) = c.last_hurt_by() {
                c.alert_others_if(by, |o| !o.baby());
            }
            self.0.stop(c);
        }
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        self.0.stop(c);
    }
}

/// `PolarBearAttackPlayersGoal`：大熊身边有小熊时才打靠近的玩家。
struct PolarBearAttackPlayers(NearestAttackableTargetGoal);

impl GoalBehaviour for PolarBearAttackPlayers {
    fn flags(&self) -> Flags {
        self.0.flags()
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.mob().baby() && self.0.can_use(c) && c.any_nearby(c.mob().kind, DVec3::new(8.0, 4.0, 8.0), Mob::baby)
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0.can_continue_to_use(c)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.0.start(c);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        self.0.stop(c);
    }
}

/// `checkPolarBearSpawnRules`：冻洋里刷在冰上。
fn check_polar_bear_spawn_rules(c: &SpawnCtx) -> bool {
    if c.biome_is("#minecraft:polar_bears_spawn_on_alternate_blocks") {
        animal::is_bright_enough_to_spawn(c) && c.below_is("polar_bears_spawnable_on_alternate")
    } else {
        animal::check_animal_spawn_rules(c)
    }
}

fn angry(c: &GoalCtx, e: EntityRef) -> bool {
    anger::is_angry_at::<PolarBearData>(c, e)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let class = EntityClass::animal()
        .goal(0, Goal::Float)
        .goal(1, Goal::Custom { name: "PolarBearMeleeAttackGoal", new: || Box::new(PolarBearMeleeAttack(MeleeAttackGoal::new(1.25, true))) })
        // 小的什么都怕，大的只怕火、岩浆这些
        .goal(1, Goal::Panic { speed: 2.0, when: Some(|m| m.is_baby() || m.burnt_by_surroundings()) })
        .goal(4, Goal::FollowParent { speed: 1.25 })
        .goal(5, Goal::RandomStroll { speed: 1.0 })
        .goal(6, Goal::LookAtPlayer { distance: 6.0 })
        .goal(7, Goal::RandomLookAround)
        .target_goal(1, Goal::Custom { name: "PolarBearHurtByTargetGoal", new: || Box::new(PolarBearHurtByTarget(HurtByTargetGoal::new(&[]))) })
        .target_goal(2, Goal::Custom {
            name: "PolarBearAttackPlayersGoal",
            new: || Box::new(PolarBearAttackPlayers(NearestAttackableTargetGoal::new("minecraft:player", true).interval(20).follow_distance(0.5))),
        })
        .target_goal(3, Goal::Custom { name: "NearestAttackableTargetGoal", new: || Box::new(NearestAttackableTargetGoal::new("minecraft:player", true).selector(|c, v| angry(c, v.entity))) })
        .target_goal(4, Goal::Custom { name: "NearestAttackableTargetGoal", new: || Box::new(NearestAttackableTargetGoal::new("minecraft:fox", true).selector(|c, _| !c.mob().baby())) })
        .target_goal(5, Goal::Custom { name: "ResetUniversalAngerTargetGoal", new: || Box::new(ResetUniversalAnger::<PolarBearData>::default()) })
        .fields(
            EntityFields::of(PolarBearData::default).save(|d, out| d.anger.save(out)).read(|d, input| d.anger.read(input)).sync(
                |d, out| out.extend(d.stand),
                |d, b| {
                    if let &[old, now] = b {
                        d.stand = [old, now];
                    }
                },
            ),
        )
        .ai_step(after_tick)
        .finalize_spawn(|c| animal::finalize_spawn(c, 1.0))
        .water_slow_down(0.98f32 as f64)
        .baby_sized(0.7, 0.7, 0.34375)
        .step_sound("minecraft:entity.polar_bear.step")
        .sounds(SOUNDS);
    let attributes = AttributeSupplier::animal().add(Attribute::MaxHealth, 30.0).add(Attribute::FollowRange, 20.0).add(Attribute::MovementSpeed, 0.25).add(Attribute::AttackDamage, 6.0);
    let key = crate::mob(r, "polar_bear", EntityTypeBuilder::of(class, MobCategory::Creature).sized(1.4, 1.4).client_tracking_range(10).immune_to("polar_bear_immune_to"), attributes);
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_polar_bear_spawn_rules, Operation::And);
    key
}
