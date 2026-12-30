//! 把记忆变成动作的行为：走向 `walk_target`、看向 `look_target`、路过门时开门关门。
//!
//! 照 26.3 `MoveToTargetSink.java`、`LookAtTargetSink.java`、`InteractWithDoor.java`。

use super::super::ai::{EntityRef, GoalCtx};
use super::NavPath;
use super::behavior::{Behavior, Conditions, OneShot};
use super::memory::{self as mem, GlobalPos, MemoryStatus::*, WalkTarget};
use glam::{DVec3, IVec3};

/// 走向 `walk_target`（`MoveToTargetSink`）。
pub struct MoveToTargetSink {
    timeout: (i32, i32),
    remaining_cooldown: i32,
    path: Option<NavPath>,
    last_target_pos: Option<IVec3>,
    speed_modifier: f32,
}

impl MoveToTargetSink {
    pub fn new() -> Self {
        Self::with_timeout(150, 250)
    }

    pub fn with_timeout(min: i32, max: i32) -> Self {
        Self { timeout: (min, max), remaining_cooldown: 0, path: None, last_target_pos: None, speed_modifier: 0.0 }
    }

    /// `reachedTarget`；要去的那只不在了是 None。
    fn reached(c: &GoalCtx, t: &WalkTarget) -> Option<bool> {
        let d = (c.tracker_block(&t.target)? - c.position().floor().as_ivec3()).abs();
        Some(d.x + d.y + d.z <= t.close_enough_dist)
    }

    fn try_compute_path(&mut self, c: &mut GoalCtx, t: &WalkTarget) -> bool {
        let Some(to) = c.tracker_block(&t.target) else { return false };
        self.path = c.create_path(to, 0);
        self.speed_modifier = t.speed_modifier;
        if Self::reached(c, t) == Some(true) {
            c.brain_mut().erase_memory(&mem::CANT_REACH_WALK_TARGET_SINCE);
            return false;
        }
        if self.path.as_ref().is_some_and(NavPath::can_reach) {
            c.brain_mut().erase_memory(&mem::CANT_REACH_WALK_TARGET_SINCE);
        } else if !c.brain().has_memory(&mem::CANT_REACH_WALK_TARGET_SINCE) {
            let now = c.game_time();
            c.brain_mut().set_memory(&mem::CANT_REACH_WALK_TARGET_SINCE, now);
        }
        if self.path.is_some() {
            return true;
        }
        if let Some(p) = c.random_pos_towards(10, 7, to.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)) {
            self.path = c.create_path(p.floor().as_ivec3(), 0);
        }
        self.path.is_some()
    }
}

impl Default for MoveToTargetSink {
    fn default() -> Self {
        Self::new()
    }
}

impl Behavior for MoveToTargetSink {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::CANT_REACH_WALK_TARGET_SINCE.key(), Registered), (mem::PATH.key(), ValueAbsent), (mem::WALK_TARGET.key(), ValuePresent)]
    }
    fn duration(&self) -> (i32, i32) {
        self.timeout
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        if self.remaining_cooldown > 0 {
            self.remaining_cooldown -= 1;
            return false;
        }
        let Some(t) = c.brain().memory(&mem::WALK_TARGET).copied() else { return false };
        let reached = Self::reached(c, &t);
        // 这一刻找路的份额用完了：目标留着，下一刻再来
        if reached == Some(false) && !c.can_path() {
            return false;
        }
        if reached == Some(false) && self.try_compute_path(c, &t) {
            self.last_target_pos = c.tracker_block(&t.target);
            return true;
        }
        c.brain_mut().erase_memory(&mem::WALK_TARGET);
        if reached == Some(true) {
            c.brain_mut().erase_memory(&mem::CANT_REACH_WALK_TARGET_SINCE);
        }
        false
    }
    fn start(&mut self, c: &mut GoalCtx, _now: i64) {
        let Some(p) = &self.path else { return };
        c.brain_mut().set_memory(&mem::PATH, p.clone());
        c.move_along(p, self.speed_modifier);
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _now: i64) -> bool {
        if self.path.is_none() || self.last_target_pos.is_none() || c.navigation_done() {
            return false;
        }
        // 旁观的玩家在 tracker_block 里查不到，和 isWalkTargetSpectator 一样停
        c.brain().memory(&mem::WALK_TARGET).copied().is_some_and(|t| Self::reached(c, &t) == Some(false))
    }
    fn tick(&mut self, c: &mut GoalCtx, now: i64) {
        // 路上的方块变了，重新找过
        let p = c.nav_path();
        if p != self.path.as_ref() {
            self.path = p.cloned();
            c.brain_mut().set_memory_opt(&mem::PATH, self.path.clone());
        }
        let (Some(last), Some(t)) = (self.last_target_pos, c.brain().memory(&mem::WALK_TARGET).copied()) else { return };
        let Some(to) = c.tracker_block(&t.target) else { return };
        if to.distance_squared(last) > 4 && c.can_path() && self.try_compute_path(c, &t) {
            self.last_target_pos = Some(to);
            self.start(c, now);
        }
    }
    fn stop(&mut self, c: &mut GoalCtx, _now: i64) {
        if c.is_stuck() && c.brain().memory(&mem::WALK_TARGET).copied().is_some_and(|t| Self::reached(c, &t) == Some(false)) {
            self.remaining_cooldown = c.random_int(40);
        }
        c.stop_navigation();
        c.brain_mut().erase_memory(&mem::WALK_TARGET);
        c.brain_mut().erase_memory(&mem::PATH);
        self.path = None;
    }
}

/// 看向 `look_target`（`LookAtTargetSink`）。
pub struct LookAtTargetSink {
    pub min: i32,
    pub max: i32,
}

impl Behavior for LookAtTargetSink {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::LOOK_TARGET.key(), ValuePresent)]
    }
    fn duration(&self) -> (i32, i32) {
        (self.min, self.max)
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _now: i64) -> bool {
        c.brain().memory(&mem::LOOK_TARGET).is_some_and(|t| c.tracker_visible(t))
    }
    fn tick(&mut self, c: &mut GoalCtx, _now: i64) {
        if let Some(p) = c.brain().memory(&mem::LOOK_TARGET).and_then(|t| c.tracker_position(t)) {
            c.look_at(p);
        }
    }
    fn stop(&mut self, c: &mut GoalCtx, _now: i64) {
        c.brain_mut().erase_memory(&mem::LOOK_TARGET);
    }
}

/// 路过门时打开，过去以后关上（`InteractWithDoor`）。
pub fn interact_with_door() -> OneShot {
    let (mut last_checked, mut cooldown) = (None, 0);
    let conditions = vec![(mem::PATH.key(), ValuePresent), (mem::DOORS_TO_CLOSE.key(), Registered), (mem::NEAREST_LIVING_ENTITIES.key(), Registered)];
    OneShot::new(conditions, move |c, _| {
        let Some((from, to)) = c.path_step() else { return false };
        if last_checked == Some(to) {
            cooldown = 20;
        } else {
            cooldown -= 1;
            if cooldown > 0 {
                return false;
            }
        }
        last_checked = Some(to);
        // 脚下的门开着也记，前面的门只有自己打开的才记
        if let Some(open) = c.mob_door(from) {
            if !open {
                c.set_door(from, true);
            }
            remember_door(c, from);
        }
        if c.mob_door(to) == Some(false) {
            c.set_door(to, true);
            remember_door(c, to);
        }
        close_doors(c, Some((from, to)));
        true
    })
}

fn remember_door(c: &mut GoalCtx, p: IVec3) {
    let b = c.brain_mut();
    let mut l = b.memory(&mem::DOORS_TO_CLOSE).cloned().unwrap_or_default();
    if !l.contains(&GlobalPos::of(p)) {
        l.push(GlobalPos::of(p));
        b.set_memory(&mem::DOORS_TO_CLOSE, l);
    }
}

/// `closeDoorsThatIHaveOpenedOrPassedThrough`：记着的门除了正在过的 `step` 两头，都处理掉。
pub fn close_doors(c: &mut GoalCtx, step: Option<(IVec3, IVec3)>) {
    let Some(doors) = c.brain().memory(&mem::DOORS_TO_CLOSE).cloned() else { return };
    let (here, gone): (Vec<_>, Vec<_>) = doors.into_iter().partition(|d| step.is_some_and(|s| s.0 == d.pos() || s.1 == d.pos()));
    c.brain_mut().set_memory(&mem::DOORS_TO_CLOSE, here);
    for d in gone {
        let p = d.pos();
        let near = |o: DVec3, r: f64| (p.as_dvec3() + 0.5).distance_squared(o) < r * r;
        if near(c.position(), 3.0) && c.mob_door(p) == Some(true) && !others_coming(c, p, |o| near(o, 2.0)) {
            c.set_door(p, false);
        }
    }
}

/// `areOtherMobsComingThroughDoor`
fn others_coming(c: &GoalCtx, door: IVec3, near: impl Fn(DVec3) -> bool) -> bool {
    let me = c.mob().kind;
    let Some(l) = c.brain().memory(&mem::NEAREST_LIVING_ENTITIES) else { return false };
    l.iter().any(|&e: &EntityRef| {
        c.kind_of(e) == Some(me) && c.entity(e).is_some_and(|v| near(v.pos)) && c.path_step_of(e).is_some_and(|(a, b)| a == door || b == door)
    })
}
