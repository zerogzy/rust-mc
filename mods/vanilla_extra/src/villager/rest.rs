// 照抄原版 26.3 net/minecraft/world/entity/ai/behavior/ 下的 VillagerGoalPackages.java（getRestPackage）、SleepInBed.java、
// SetClosestHomeAsWalkTarget.java、InsideBrownianWalk.java、GoToClosestVillage.java

//! 晚上回家睡觉。

use super::core::{Package, Registered, ValueAbsent, ValuePresent, Want, at, bed_occupied, cell, minimal_look, near_center, path_to_pois, update_activity, validate_nearby_poi, walk_to_memory, walk_to_point};
use super::sensors::BedBatch;
use modapi::brain::memory::{self as mem, WalkTarget};
use modapi::brain::{Activity, Behavior, Conditions, DoNothing, GateBehavior, OneShot, boxed, close_doors};
use modapi::{GoalCtx, IVec3, Occupancy};

/// `SleepInBed`
#[derive(Default)]
struct SleepInBed {
    next_start: i64,
}

impl Behavior for SleepInBed {
    fn entry_condition(&self) -> Conditions {
        vec![
            (mem::HOME.key(), ValuePresent),
            (mem::LAST_WOKEN.key(), Registered),
            (mem::LAST_SLEPT.key(), Registered),
            (mem::WALK_TARGET.key(), Registered),
            (mem::CANT_REACH_WALK_TARGET_SINCE.key(), Registered),
        ]
    }
    fn can_time_out(&self) -> bool {
        false
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        let Some(bed) = at(c, &mem::HOME).filter(|_| c.mob().on == 0) else { return false };
        let awake = c.brain().memory(&mem::LAST_WOKEN).map(|t| c.game_time().saturating_sub(*t));
        !awake.is_some_and(|t| t > 0 && t < 100) && near_center(c, bed, 2.0) && bed_occupied(c, bed) == Some(false)
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _: i64) -> bool {
        let Some(bed) = at(c, &mem::HOME) else { return false };
        c.brain().is_active(Activity::REST) && c.position().y > bed.y as f64 + 0.4 && near_center(c, bed, 1.14)
    }
    fn start(&mut self, c: &mut GoalCtx, now: i64) {
        if now <= self.next_start {
            return;
        }
        if c.brain().has_memory(&mem::DOORS_TO_CLOSE) {
            close_doors(c, None);
        }
        if at(c, &mem::HOME).is_some_and(|bed| c.start_sleeping(bed)) {
            c.brain_mut().set_memory(&mem::LAST_SLEPT, now);
        }
        c.brain_mut().erase_memory(&mem::WALK_TARGET);
        c.brain_mut().erase_memory(&mem::CANT_REACH_WALK_TARGET_SINCE);
    }
    fn stop(&mut self, c: &mut GoalCtx, now: i64) {
        if c.mob().is_sleeping() {
            c.stop_sleeping();
            self.next_start = now + 40;
        }
    }
}

/// `SetClosestHomeAsWalkTarget`：没有家的，凑到最近的床边去。
fn closest_home(speed: f32) -> OneShot {
    let mut batch = BedBatch::default();
    OneShot::new(vec![(mem::WALK_TARGET.key(), ValueAbsent), (mem::HOME.key(), ValueAbsent)], move |c, now| {
        if now - batch.updated < 20 || !c.can_path() {
            return false;
        }
        let keys = Want::Home.keys(c);
        let here = cell(c);
        let closest = c.poi().find_closest(|k| keys.contains(&k), |_| true, here, 48, Occupancy::Any);
        if closest.is_none_or(|p| (p - here).length_squared() <= 4) {
            return false;
        }
        batch.updated = now + c.random_int(20) as i64;
        let (beds, tried) = batch.next(c);
        if let Some(p) = path_to_pois(c, &beds).filter(|p| p.can_reach()).map(|p| p.target()) {
            if c.poi().type_at(p).is_some() {
                c.brain_mut().set_memory(&mem::WALK_TARGET, WalkTarget::block(p, speed, 1));
            }
        } else if tried < 5 {
            batch.forget_old();
        }
        true
    })
}

/// `InsideBrownianWalk`：在屋里一格一格地挪。
fn inside_brownian_walk(speed: f32) -> OneShot {
    OneShot::new(vec![(mem::WALK_TARGET.key(), ValueAbsent)], move |c, _| {
        let here = cell(c);
        if c.can_see_sky(here) {
            return false;
        }
        let mut l: Vec<IVec3> = (-1..=1).flat_map(|z| (-1..=1).flat_map(move |y| (-1..=1).map(move |x| here + IVec3::new(x, y, z)))).collect();
        for i in (2..=l.len()).rev() {
            l.swap(i - 1, c.random_int(i as i32) as usize);
        }
        if let Some(p) = l.into_iter().find(|p| !c.can_see_sky(*p) && c.can_stand_on(*p)) {
            c.brain_mut().set_memory(&mem::WALK_TARGET, WalkTarget::block(p, speed, 0));
        }
        true
    })
}

/// `GoToClosestVillage`
fn closest_village(speed: f32, close_enough: i32) -> OneShot {
    OneShot::new(vec![(mem::WALK_TARGET.key(), ValueAbsent)], move |c, _| {
        let here = cell(c);
        if c.poi().is_village(here) {
            return false;
        }
        let from = c.poi().sections_to_village(here);
        let mut target = None;
        for _ in 0..5 {
            let Some(p) = c.land_random_pos_by(15, 7, |c, p| -c.poi().sections_to_village(p) as f32) else { continue };
            let to = c.poi().sections_to_village(p.floor().as_ivec3());
            if to <= from {
                target = Some(p);
            }
            if to < from {
                break;
            }
        }
        if let Some(p) = target {
            walk_to_point(c, p, speed, close_enough);
        }
        true
    })
}

/// `getRestPackage`
pub fn rest_package(speed: f32) -> Package {
    let homeless = vec![
        (closest_home(speed).boxed(), 1),
        (inside_brownian_walk(speed).boxed(), 4),
        (closest_village(speed, 4).boxed(), 2),
        (DoNothing::boxed(20, 40), 2),
    ];
    vec![
        (2, walk_to_memory(&mem::HOME, speed, 1, 150, 1200).boxed()),
        (3, validate_nearby_poi(Want::Home, &mem::HOME).boxed()),
        (3, boxed(SleepInBed::default())),
        (5, GateBehavior::run_one(vec![(mem::HOME.key(), ValueAbsent)], homeless)),
        minimal_look(),
        (99, update_activity()),
    ]
}
