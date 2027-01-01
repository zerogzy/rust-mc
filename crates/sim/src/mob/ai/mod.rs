//! 模组生物的 Goal 系统（openspec 变更 mod-entity-ai，design.md D1～D4）。原有 11 种生物和登记了 `Wild` 的模组类型不走这里，走 `brain.rs`。
//!
//! 照原版 26.3 `world/entity/ai/goal/Goal.java`、`GoalSelector.java` 和 `Mob.serverAiStep`：
//!
//! - [`GoalBehaviour`]：一条 Goal（模组自己写的实现它，登记用 `Goal::Custom`）；
//! - [`GoalCtx`]：Goal 看得见、动得了的东西；
//! - [`GoalSelector`]：按优先级和标志挑 Goal；
//! - `goals.rs`：内置的那些 Goal。

mod act;
pub(super) mod ctx;
mod goals;
mod hunt;
mod living;
mod moves;
pub(super) mod swim;
mod selector;

pub use act::{pack_difference, unpack_difference};
pub use ctx::{EntityRef, EntityView, GoalCtx, TargetType, WalkTarget};
/// 照登记的一条建一份跑起来的（包着内置 Goal 的自定义 Goal 用，compat-bridge-4 design.md D4）。
pub use goals::build as build_goal;
pub use goals::{HurtByTargetGoal, MeleeAttackGoal, NearestAttackableTargetGoal};
pub use living::GroundItem;
pub use hunt::{RangedBowAttackGoal, bow_power_for_time};
pub use selector::{GoalSelector, RunningGoal};

use super::types::{self, EntityClass};
use super::{Act, Env, Land, Mob, Mobs, flag};
use crate::level::View;
use ctx::Dyn;

/// Goal 占用的标志（`Goal.Flag` 的集合）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags(u8);

impl Flags {
    pub const NONE: Flags = Flags(0);
    pub const MOVE: Flags = Flags(1);
    pub const LOOK: Flags = Flags(2);
    pub const JUMP: Flags = Flags(4);
    pub const TARGET: Flags = Flags(8);
    const EACH: [Flags; 4] = [Flags::MOVE, Flags::LOOK, Flags::JUMP, Flags::TARGET];

    pub fn intersects(self, o: Flags) -> bool {
        self.0 & o.0 != 0
    }

    fn with(self, o: Flags, on: bool) -> Flags {
        Flags(if on { self.0 | o.0 } else { self.0 & !o.0 })
    }
}

impl std::ops::BitOr for Flags {
    type Output = Flags;
    fn bitor(self, o: Flags) -> Flags {
        Flags(self.0 | o.0)
    }
}

/// `Goal.reducedTickDelay`：隔一刻才走一次的 Goal 里，`ticks` 刻是几次。
pub fn reduced_tick_delay(ticks: i32) -> i32 {
    ticks.div_euclid(2) + ticks.rem_euclid(2)
}

/// 一条 Goal（`net.minecraft.world.entity.ai.goal.Goal`）。每只生物一份，运行状态放在自己的字段里；不进存档，
/// 读档、搬走再放下以后重新建一份。
pub trait GoalBehaviour: Send + Sync {
    /// `getFlags`：占用哪些标志。
    fn flags(&self) -> Flags {
        Flags::NONE
    }
    /// 能不能开始。没在跑的时候问，隔一刻一次。
    fn can_use(&mut self, ctx: &mut GoalCtx) -> bool;
    /// 正在跑的能不能接着跑；不写时等于 [`Self::can_use`]。
    fn can_continue_to_use(&mut self, ctx: &mut GoalCtx) -> bool {
        self.can_use(ctx)
    }
    /// 能不能被优先级更高的换下来。
    fn is_interruptable(&self) -> bool {
        true
    }
    fn start(&mut self, _ctx: &mut GoalCtx) {}
    fn stop(&mut self, _ctx: &mut GoalCtx) {}
    fn tick(&mut self, _ctx: &mut GoalCtx) {}
    /// 每刻都 `tick`；不写时隔一刻一次。
    fn requires_update_every_tick(&self) -> bool {
        false
    }
    /// `adjustedTickDelay`：`ticks` 刻对这条 Goal 是几次 `tick`。
    fn adjusted_tick_delay(&self, ticks: i32) -> i32 {
        if self.requires_update_every_tick() { ticks } else { reduced_tick_delay(ticks) }
    }
    /// 跑着的时候算在做什么（`Mob::doing`，原版没有）；`Idle` 是说不上来。
    fn act(&self) -> Act {
        Act::Idle
    }
}

/// 一只生物的两个选择器。
pub(super) struct Brain {
    pub(super) goals: GoalSelector,
    pub(super) targets: GoalSelector,
    disabled: Flags,
}

impl Brain {
    fn new(class: &EntityClass) -> Self {
        let build = |list: &[(i32, types::Goal)]| GoalSelector::new(list.iter().filter_map(|&(p, g)| Some((p, g.name(), goals::build(g)?))).collect());
        Self { goals: build(&class.goals), targets: build(&class.target_goals), disabled: Flags::NONE }
    }
}

impl Mob {
    /// 行为选择器里的 Goal，按登记的先后（`goalSelector.getAvailableGoals`）；还没想过一次、原有种类是空的。
    pub fn goal_selector(&self) -> Vec<RunningGoal> {
        self.ext.as_ref().and_then(|e| e.brain.as_ref()).map_or(Vec::new(), |b| b.goals.available())
    }

    /// 目标选择器里的 Goal（`targetSelector.getAvailableGoals`）。
    pub fn target_selector(&self) -> Vec<RunningGoal> {
        self.ext.as_ref().and_then(|e| e.brain.as_ref()).map_or(Vec::new(), |b| b.targets.available())
    }

    /// 现在的目标（`getTarget`）；没有是 None。
    pub fn target_ref(&self) -> Option<EntityRef> {
        EntityRef::from_id(self.target)
    }

    /// 走路走完了没有（`getNavigation().isDone()`）。
    pub fn navigation_done(&self) -> bool {
        self.goal.is_none()
    }
}

impl Mobs {
    /// 模组类型的一刻（`Mob.serverAiStep`）：目标选择器、行为选择器、转头。`m` 是拿出来单独算的那只，活着才调。
    pub(super) fn ai_step(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, d2: f64) {
        // 怪物的小的不会长大（`Monster` 不是 `AgeableMob`）
        let age = m.age;
        self.mature(m, 1);
        if super::goes_away(m.kind) {
            m.age = age;
            self.monster_step(w, m);
        }
        self.ambient(m, 1, d2);
        let Some(class) = types::get(m.kind).map(|t| &t.builder.class) else { return };
        let (id, near) = (m.id, self.players.iter().any(|p| p.seen && p.pos.distance_squared(m.pos) < 32.0 * 32.0));
        let e = m.ext_mut();
        e.tick_count += 1;
        e.using += 1;
        // Mob.checkDespawn、serverAiStep
        e.no_action = if near { 0 } else { e.no_action.saturating_add(1) };
        let now = e.tick_count;
        if let Some((by, at)) = e.last_hurt_by
            && (now - at > 100 || matches!(by, EntityRef::Mob(o) if !self.get(o).is_some_and(Mob::alive)))
        {
            e.last_hurt_by = None;
        }
        let mut brain = e.brain.take().unwrap_or_else(|| Box::new(Brain::new(class)));
        self.check_bed(w.0, m);
        let view = Dyn(w.0);
        if let Some(f) = class.tick {
            f(&mut GoalCtx { mobs: self, w: Land(&view), env, m, disabled: Flags::NONE });
            if m.death != 0 {
                return;
            }
        }
        if m.has(flag::NO_AI) {
            m.ext_mut().brain = Some(brain); // 不跑 serverAiStep，去掉 NoAI 以后接着来
            // 捡东西在 aiStep 里，没有 AI 的也捡
            self.pick_up_loot(&Land(&view), env, m);
            return;
        }
        let mut c = GoalCtx { mobs: self, w: Land(&view), env, m, disabled: brain.disabled };
        if std::mem::take(&mut c.m.ext_mut().foe_left) {
            brain.targets.stop_all(&mut c);
            brain.goals.stop_all(&mut c);
        }
        if now <= 1 || (now as u64 + id as u64) % 2 == 0 {
            brain.targets.tick(&mut c);
            brain.goals.tick(&mut c);
        } else {
            brain.targets.tick_running_goals(&mut c, false);
            brain.goals.tick_running_goals(&mut c, false);
        }
        brain.disabled = c.disabled;
        m.act = match brain.goals.act() {
            // 自己写的 Goal 没说在做什么：在走就算闲逛
            Act::Idle if m.goal.is_some() => Act::Stroll,
            a => a,
        };
        m.set(flag::RUN, m.goal.is_some() && matches!(m.act, Act::Flee | Act::Fight));
        let e = m.ext_mut();
        e.brain = Some(brain);
        if class.brain.is_some() {
            GoalCtx { mobs: self, w: Land(&view), env, m, disabled: Flags::NONE }.tick_brain();
        } else if m.following().is_some() {
            // 没有 `Brain` 的，Goal 用 `move_along` 走着的路也要看走没走动、方块变没变
            GoalCtx { mobs: self, w: Land(&view), env, m, disabled: Flags::NONE }.tick_navigation();
        }
        self.class_custom_step(w, env, m);
        self.pick_up_loot(&Land(&view), env, m);
        let e = m.ext_mut();
        // LookControl.tick：有要看的点就转过去，没有就转回身子的方向
        let look = e.look.take();
        e.look = look.filter(|l| l.1 > 1).map(|(p, n)| (p, n - 1));
        let (yaw, pitch) = look.map_or((m.yaw, 0.0), |(p, _)| super::brain::facing(p - ctx::eye_of(m)));
        self.face(m, yaw, pitch, 1);
    }

    /// 实体类重写的 `hurtServer`（vanilla-extra-mobs design.md D13）：第 `i` 只刚受了伤。
    pub(super) fn class_hurt(&mut self, v: &dyn View, i: usize, cause: crate::vitals::Cause, by: u32) {
        if types::get(self.list[i].kind).is_none_or(|t| t.builder.class.hurt_server.is_none()) {
            return;
        }
        let mut m = self.take_shell(i);
        self.class_hurt_taken(v, &mut m, cause, by);
        self.list[i] = m;
    }

    /// 同上，`m` 已经从 `list` 里拿出来了。
    pub(super) fn class_hurt_taken(&mut self, v: &dyn View, m: &mut Mob, cause: crate::vitals::Cause, by: u32) {
        let Some(f) = types::get(m.kind).and_then(|t| t.builder.class.hurt_server) else { return };
        // 没人在场时（专用服务器的控制台）照样要办：占着的位子要放开
        let env = self.players.first().copied().unwrap_or_else(|| Env::nobody(&self.hs.world, m.pos));
        let view = Dyn(v);
        f(&mut GoalCtx { mobs: self, w: Land(&view), env: &env, m, disabled: Flags::NONE }, cause, hunt::attacker(by));
    }

    /// 实体类重写的 `aiStep`，这一刻走完以后调（design.md D6）。
    pub(super) fn class_ai_step(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob) {
        if let Some(f) = types::get(m.kind).and_then(|t| t.builder.class.ai_step) {
            let view = Dyn(w.0);
            f(&mut GoalCtx { mobs: self, w: Land(&view), env, m, disabled: Flags::NONE });
        }
    }
}
