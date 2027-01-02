// 照抄原版 26.3 net/minecraft/world/entity/ai/behavior/ 下的 VillagerGoalPackages.java（getPanicPackage、getHidePackage）、
// VillagerPanicTrigger.java、VillagerCalmDown.java、SetWalkTargetAwayFrom.java、SetHiddenState.java、LocateHidingPlace.java

//! 挨打、看见怪物时逃，听到钟响时躲。

use super::core::{Package, Registered, ValueAbsent, ValuePresent, Want, at, cell, dist2, follow_schedule, minimal_look, near_center, walk_to_point};
use super::social::village_bound_stroll;
use modapi::brain::memory::{self as mem, GlobalPos, MemoryModuleType, WalkTarget};
use modapi::brain::{Activity, Behavior, BoxedBehavior, Conditions, OneShot, boxed};
use modapi::{EntityRef, GoalCtx, Occupancy};

fn scared(c: &GoalCtx) -> bool {
    c.brain().has_memory(&mem::HURT_BY) || c.brain().has_memory(&mem::NEAREST_HOSTILE)
}

/// `VillagerPanicTrigger`
struct PanicTrigger;

pub fn panic_trigger() -> BoxedBehavior {
    boxed(PanicTrigger)
}

impl Behavior for PanicTrigger {
    fn entry_condition(&self) -> Conditions {
        Vec::new()
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _: i64) -> bool {
        scared(c)
    }
    fn tick(&mut self, c: &mut GoalCtx, now: i64) {
        if now % 100 == 0 {
            crate::iron_golem::spawn_golem_if_needed(c, now, 3);
        }
    }
    fn start(&mut self, c: &mut GoalCtx, _: i64) {
        if !scared(c) {
            return;
        }
        let b = c.brain_mut();
        if !b.is_active(Activity::PANIC) {
            b.erase_memory(&mem::PATH);
            b.erase_memory(&mem::WALK_TARGET);
            b.erase_memory(&mem::LOOK_TARGET);
            b.erase_memory(&mem::BREED_TARGET);
            b.erase_memory(&mem::INTERACTION_TARGET);
        }
        b.set_active_activity_if_possible(Activity::PANIC);
    }
}

/// `VillagerCalmDown`
fn calm_down() -> OneShot {
    OneShot::new(vec![(mem::HURT_BY.key(), Registered), (mem::HURT_BY_ENTITY.key(), Registered), (mem::NEAREST_HOSTILE.key(), Registered)], |c, _| {
        let close = c.brain().memory(&mem::HURT_BY_ENTITY).is_some_and(|e| dist2(c, *e) <= 36.0);
        if !scared(c) && !close {
            c.brain_mut().erase_memory(&mem::HURT_BY);
            c.brain_mut().erase_memory(&mem::HURT_BY_ENTITY);
            follow_schedule(c);
        }
        true
    })
}

/// `SetWalkTargetAwayFrom.entity(memory, speed, distance, false)`：正走着别处时不打断。
fn walk_away_from(from: &'static MemoryModuleType<EntityRef>, speed: f32, distance: f64) -> OneShot {
    OneShot::new(vec![(mem::WALK_TARGET.key(), Registered), (from.key(), ValuePresent)], move |c, _| {
        if c.brain().has_memory(&mem::WALK_TARGET) {
            return false;
        }
        let Some(avoid) = c.brain().memory(from).and_then(|e| c.entity(*e)).map(|v| v.pos) else { return false };
        if c.position().distance_squared(avoid) >= distance * distance {
            return false;
        }
        for _ in 0..10 {
            if let Some(p) = c.land_random_pos_away(16, 7, avoid) {
                walk_to_point(c, p, speed, 0);
                break;
            }
        }
        true
    })
}

/// `getPanicPackage`
pub fn panic_package(speed: f32) -> Package {
    let run = speed * 1.5;
    vec![
        (0, calm_down().boxed()),
        (1, walk_away_from(&mem::NEAREST_HOSTILE, run, 6.0).boxed()),
        (1, walk_away_from(&mem::HURT_BY_ENTITY, run, 6.0).boxed()),
        (3, village_bound_stroll(run, 2, 2).boxed()),
        minimal_look(),
    ]
}

/// `SetHiddenState.create(seconds, closeEnoughDist)`
fn hidden_state(seconds: i32, close_enough: f64) -> OneShot {
    let mut hidden = 0;
    OneShot::new(vec![(mem::HIDING_PLACE.key(), ValuePresent), (mem::HEARD_BELL_TIME.key(), ValuePresent)], move |c, now| {
        let (Some(p), Some(&heard)) = (at(c, &mem::HIDING_PLACE), c.brain().memory(&mem::HEARD_BELL_TIME)) else { return false };
        if hidden <= seconds * 20 && heard + 300 > now {
            // closerThan：两格的角对角，不是中心
            if (p - cell(c)).as_dvec3().length_squared() < close_enough * close_enough {
                hidden += 1;
            }
            return true;
        }
        c.brain_mut().erase_memory(&mem::HEARD_BELL_TIME);
        c.brain_mut().erase_memory(&mem::HIDING_PLACE);
        follow_schedule(c);
        hidden = 0;
        true
    })
}

/// `LocateHidingPlace.create(radius, speed, closeEnoughDist)`：躲到床边。
fn locate_hiding_place(radius: i32, speed: f32, close_enough: i32) -> OneShot {
    let conditions = vec![
        (mem::WALK_TARGET.key(), ValueAbsent),
        (mem::HOME.key(), Registered),
        (mem::HIDING_PLACE.key(), Registered),
        (mem::PATH.key(), Registered),
        (mem::LOOK_TARGET.key(), Registered),
        (mem::BREED_TARGET.key(), Registered),
        (mem::INTERACTION_TARGET.key(), Registered),
    ];
    OneShot::new(conditions, move |c, _| {
        let keys = Want::Home.keys(c);
        let home = |k| keys.contains(&k);
        let here = cell(c);
        let near = c.poi().find(home, |_| true, here, close_enough + 1, Occupancy::Any).filter(|p| near_center(c, *p, close_enough as f64));
        let place = near.or_else(|| c.random_poi(home, here, radius)).or_else(|| at(c, &mem::HOME));
        let Some(p) = place else { return true };
        let b = c.brain_mut();
        b.erase_memory(&mem::PATH);
        b.erase_memory(&mem::LOOK_TARGET);
        b.erase_memory(&mem::BREED_TARGET);
        b.erase_memory(&mem::INTERACTION_TARGET);
        b.set_memory(&mem::HIDING_PLACE, GlobalPos::of(p));
        if !near_center(c, p, close_enough as f64) {
            c.brain_mut().set_memory(&mem::WALK_TARGET, WalkTarget::block(p, speed, close_enough));
        }
        true
    })
}

/// `getHidePackage`
pub fn hide_package(speed: f32) -> Package {
    vec![(0, hidden_state(15, 3.0).boxed()), (1, locate_hiding_place(32, speed * 1.25, 2).boxed()), minimal_look()]
}
