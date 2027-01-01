//! 蜘蛛。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/spider/Spider.java
//! 改动：没做的见变更的 debt.md（蜘蛛骑士；犰狳底层没有，不躲）。

use modapi::{
    Attribute, AttributeSupplier, Difficulty, Effect, EntityClass, EntityKey, EntityTypeBuilder, Flags, Goal, GoalBehaviour, GoalCtx, Heightmap, MeleeAttackGoal, MobCategory, NearestAttackableTargetGoal, Operation, Registrar,
    Sounds, SpawnFinish, SpawnPlacementType, check_monster_spawn_rules,
};

const SOUNDS: Sounds =
    Sounds { ambient: "minecraft:entity.spider.ambient", baby_ambient: "minecraft:entity.spider.ambient", hurt: "minecraft:entity.spider.hurt", death: "minecraft:entity.spider.death" };

/// `Spider.SpiderAttackGoal`：亮处打着打着可能就不打了。
struct SpiderAttackGoal(MeleeAttackGoal);

impl GoalBehaviour for SpiderAttackGoal {
    fn flags(&self) -> Flags {
        self.0.flags()
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0.can_use(c)
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        if c.brightness() >= 0.5 && c.random_int(100) == 0 {
            c.set_target(None);
            return false;
        }
        self.0.can_continue_to_use(c)
    }
    fn requires_update_every_tick(&self) -> bool {
        self.0.requires_update_every_tick()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.0.start(c);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        self.0.stop(c);
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.0.tick(c);
    }
}

/// `Spider.SpiderTargetGoal`：亮处不找目标。
struct SpiderTargetGoal(NearestAttackableTargetGoal);

impl GoalBehaviour for SpiderTargetGoal {
    fn flags(&self) -> Flags {
        self.0.flags()
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.brightness() < 0.5 && self.0.can_use(c)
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

/// 蜘蛛一类共用的（`Spider.registerGoals`）；`finalizeSpawn` 各自登记。
pub(crate) fn class() -> EntityClass {
    EntityClass::monster()
        .goal(1, Goal::Float)
        .goal(3, Goal::LeapAtTarget { yd: 0.4 })
        .goal(4, Goal::Custom { name: "SpiderAttackGoal", new: || Box::new(SpiderAttackGoal(MeleeAttackGoal::new(1.0, true))) })
        .goal(5, Goal::WaterAvoidingRandomStroll { speed: 0.8 })
        .goal(6, Goal::LookAtPlayer { distance: 8.0 })
        .goal(6, Goal::RandomLookAround)
        .target_goal(1, Goal::HurtByTarget { ignore: &[], alert_others: false })
        .target_goal(2, Goal::Custom { name: "SpiderTargetGoal", new: || Box::new(SpiderTargetGoal(NearestAttackableTargetGoal::new("minecraft:player", true))) })
        .target_goal(3, Goal::Custom { name: "SpiderTargetGoal", new: || Box::new(SpiderTargetGoal(NearestAttackableTargetGoal::new(crate::iron_golem::NAME, true))) })
        .can_be_affected(|e| e != Effect::Poison)
        .climbs_walls()
        .step_sound("minecraft:entity.spider.step")
        .sounds(SOUNDS)
        .never_baby()
}

/// `Spider.SpiderEffectsGroupData`
struct SpiderEffectsGroupData(Option<Effect>);

fn finalize_spawn(c: &mut SpawnFinish) {
    let effect = match c.group.as_ref().and_then(|g| g.downcast_ref::<SpiderEffectsGroupData>()) {
        Some(g) => g.0,
        None => {
            let some = c.difficulty.difficulty() == Difficulty::Hard && c.random_float() < 0.1 * c.difficulty.special_multiplier();
            let effect = some.then(|| match c.random_int(5) {
                0 | 1 => Effect::Speed,
                2 => Effect::Strength,
                3 => Effect::Regeneration,
                _ => Effect::Invisibility,
            });
            *c.group = Some(Box::new(SpiderEffectsGroupData(effect)));
            effect
        }
    };
    if let Some(e) = effect {
        c.add_effect(e, -1, 0);
    }
}

/// `Spider.createAttributes`。
pub(crate) fn attributes() -> AttributeSupplier {
    AttributeSupplier::monster().add(Attribute::MaxHealth, 16.0).add(Attribute::MovementSpeed, 0.3)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let key = crate::mob(r, "spider", EntityTypeBuilder::of(class().finalize_spawn(finalize_spawn), MobCategory::Monster).sized(1.4, 0.9).eye_height(0.65).client_tracking_range(8), attributes());
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_monster_spawn_rules, Operation::And);
    key
}
