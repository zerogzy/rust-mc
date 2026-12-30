//! 行为（`net/minecraft/world/entity/ai/behavior/`）。
//!
//! 照 26.3 `BehaviorControl.java`、`Behavior.java`、`OneShot.java`、`GateBehavior.java`、`RunOne.java`、`ShufflingList.java`、
//! `TriggerGate.java`、`DoNothing.java`。改动：`BehaviorBuilder` 的函数式写法换成 [`OneShot`]（记忆条件加一个闭包）；打乱用
//! 生物的随机数，原版每个列表自己带一个。

use super::super::ai::GoalCtx;
use super::memory::{MemoryKey, MemoryStatus};

/// 开始之前记忆要满足的条件。
pub type Conditions = Vec<(MemoryKey, MemoryStatus)>;

fn met(c: &GoalCtx, conditions: &[(MemoryKey, MemoryStatus)]) -> bool {
    conditions.iter().all(|&(k, s)| c.brain().check_memory(k, s))
}

fn keys(conditions: &[(MemoryKey, MemoryStatus)]) -> Vec<MemoryKey> {
    conditions.iter().map(|c| c.0).collect()
}

/// `min` 到 `max`（含）里随机一个。
fn duration(c: &mut GoalCtx, (min, max): (i32, i32)) -> i64 {
    (min + c.random_int(max + 1 - min)) as i64
}

/// 活动里排着的一项（`BehaviorControl`）。时间都是世界的游戏刻。
pub trait BehaviorControl: Send + Sync {
    fn running(&self) -> bool;
    /// 用到的记忆，`Brain` 照它登记。
    fn required_memories(&self) -> Vec<MemoryKey>;
    fn try_start(&mut self, c: &mut GoalCtx, now: i64) -> bool;
    fn tick_or_stop(&mut self, c: &mut GoalCtx, now: i64);
    fn do_stop(&mut self, c: &mut GoalCtx, now: i64);
}

pub type BoxedBehavior = Box<dyn BehaviorControl>;

/// 有时长、能一刻一刻走的行为（`Behavior`）。装进活动时用 [`boxed`]。
pub trait Behavior: Send + Sync + 'static {
    /// `entryCondition`，装起来时问一次。
    fn entry_condition(&self) -> Conditions;
    /// 最短、最长跑几刻。
    fn duration(&self) -> (i32, i32) {
        (60, 60)
    }
    /// 重写的 `timedOut`：返回 false 的不会到时间。
    fn can_time_out(&self) -> bool {
        true
    }
    fn check_extra_start_conditions(&mut self, _c: &mut GoalCtx) -> bool {
        true
    }
    fn start(&mut self, _c: &mut GoalCtx, _now: i64) {}
    fn can_still_use(&mut self, _c: &mut GoalCtx, _now: i64) -> bool {
        false
    }
    fn tick(&mut self, _c: &mut GoalCtx, _now: i64) {}
    fn stop(&mut self, _c: &mut GoalCtx, _now: i64) {}
}

struct Timed<B> {
    b: B,
    /// `entryCondition`，建的时候问一次：没在跑的每刻都要看。
    conditions: Conditions,
    running: bool,
    end: i64,
}

/// 把一个 [`Behavior`] 装起来。
pub fn boxed(b: impl Behavior) -> BoxedBehavior {
    Box::new(Timed { conditions: b.entry_condition(), b, running: false, end: 0 })
}

impl<B: Behavior> BehaviorControl for Timed<B> {
    fn running(&self) -> bool {
        self.running
    }
    fn required_memories(&self) -> Vec<MemoryKey> {
        keys(&self.conditions)
    }
    fn try_start(&mut self, c: &mut GoalCtx, now: i64) -> bool {
        if !met(c, &self.conditions) || !self.b.check_extra_start_conditions(c) {
            return false;
        }
        self.running = true;
        self.end = now + duration(c, self.b.duration());
        self.b.start(c, now);
        true
    }
    fn tick_or_stop(&mut self, c: &mut GoalCtx, now: i64) {
        if !(self.b.can_time_out() && now > self.end) && self.b.can_still_use(c, now) {
            self.b.tick(c, now);
        } else {
            self.do_stop(c, now);
        }
    }
    fn do_stop(&mut self, c: &mut GoalCtx, now: i64) {
        self.running = false;
        self.b.stop(c, now);
    }
}

type Trigger = Box<dyn FnMut(&mut GoalCtx, i64) -> bool + Send + Sync>;

/// 一刻就做完的行为（`OneShot`、`BehaviorBuilder.create`）：记忆条件满足就调闭包，返回做了没有。
pub struct OneShot {
    conditions: Conditions,
    f: Trigger,
    running: bool,
}

impl OneShot {
    pub fn new(conditions: Conditions, f: impl FnMut(&mut GoalCtx, i64) -> bool + Send + Sync + 'static) -> Self {
        Self { conditions, f: Box::new(f), running: false }
    }

    /// `BehaviorBuilder.triggerIf(predicate, behavior)`：`pick` 点头才做。
    pub fn only_if(mut self, mut pick: impl FnMut(&mut GoalCtx) -> bool + Send + Sync + 'static) -> Self {
        // `BehaviorBuilder.sequence`：先问 `pick`，再看里面那个的记忆；里面用到的记忆照样登记
        let conditions = self.conditions.clone();
        let mut inner = std::mem::replace(&mut self.f, Box::new(|_, _| false));
        self.conditions.iter_mut().for_each(|c| c.1 = MemoryStatus::Registered);
        self.f = Box::new(move |c, now| pick(c) && met(c, &conditions) && inner(c, now));
        self
    }

    /// `Trigger.trigger`
    pub fn trigger(&mut self, c: &mut GoalCtx, now: i64) -> bool {
        met(c, &self.conditions) && (self.f)(c, now)
    }

    pub fn boxed(self) -> BoxedBehavior {
        Box::new(self)
    }
}

impl BehaviorControl for OneShot {
    fn running(&self) -> bool {
        self.running
    }
    fn required_memories(&self) -> Vec<MemoryKey> {
        keys(&self.conditions)
    }
    fn try_start(&mut self, c: &mut GoalCtx, now: i64) -> bool {
        let did = self.trigger(c, now);
        self.running |= did;
        did
    }
    fn tick_or_stop(&mut self, c: &mut GoalCtx, now: i64) {
        self.do_stop(c, now);
    }
    fn do_stop(&mut self, _c: &mut GoalCtx, _now: i64) {
        self.running = false;
    }
}

/// 什么也不做，等一阵（`DoNothing`）。
pub struct DoNothing {
    duration: (i32, i32),
    running: bool,
    end: i64,
}

impl DoNothing {
    pub fn boxed(min: i32, max: i32) -> BoxedBehavior {
        Box::new(Self { duration: (min, max), running: false, end: 0 })
    }
}

impl BehaviorControl for DoNothing {
    fn running(&self) -> bool {
        self.running
    }
    fn required_memories(&self) -> Vec<MemoryKey> {
        Vec::new()
    }
    fn try_start(&mut self, c: &mut GoalCtx, now: i64) -> bool {
        (self.running, self.end) = (true, now + duration(c, self.duration));
        true
    }
    fn tick_or_stop(&mut self, c: &mut GoalCtx, now: i64) {
        if now > self.end {
            self.do_stop(c, now);
        }
    }
    fn do_stop(&mut self, _c: &mut GoalCtx, _now: i64) {
        self.running = false;
    }
}

// ---------------- 一组行为 ----------------

/// 按什么次序试（`GateBehavior.OrderPolicy`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderPolicy {
    Ordered,
    Shuffled,
}

/// 开始几个（`GateBehavior.RunningPolicy`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunningPolicy {
    RunOne,
    TryAll,
}

/// 带权重的列表（`ShufflingList`）。
struct Weighted<T>(Vec<(T, i32, f64)>);

impl<T> Weighted<T> {
    fn new(list: Vec<(T, i32)>) -> Self {
        Self(list.into_iter().map(|(t, w)| (t, w, 0.0)).collect())
    }

    /// 权重大的更可能排在前面。打乱以后的次序留到下一次接着打乱。
    fn shuffle(&mut self, c: &mut GoalCtx) {
        for e in &mut self.0 {
            e.2 = -(c.random_float() as f64).powf((1.0 / e.1 as f32) as f64);
        }
        self.0.sort_by(|a, b| a.2.total_cmp(&b.2));
    }
}

/// 一组行为（`GateBehavior`）。
pub struct GateBehavior {
    entry_condition: Conditions,
    exit_erased_memories: Vec<MemoryKey>,
    order: OrderPolicy,
    policy: RunningPolicy,
    behaviors: Weighted<BoxedBehavior>,
    running: bool,
}

impl GateBehavior {
    pub fn boxed(
        entry_condition: Conditions,
        exit_erased_memories: Vec<MemoryKey>,
        order: OrderPolicy,
        policy: RunningPolicy,
        behaviors: Vec<(BoxedBehavior, i32)>,
    ) -> BoxedBehavior {
        Box::new(Self { entry_condition, exit_erased_memories, order, policy, behaviors: Weighted::new(behaviors), running: false })
    }

    /// `RunOne`：打乱，只跑一个。
    pub fn run_one(entry_condition: Conditions, behaviors: Vec<(BoxedBehavior, i32)>) -> BoxedBehavior {
        Self::boxed(entry_condition, Vec::new(), OrderPolicy::Shuffled, RunningPolicy::RunOne, behaviors)
    }
}

impl BehaviorControl for GateBehavior {
    fn running(&self) -> bool {
        self.running
    }
    fn required_memories(&self) -> Vec<MemoryKey> {
        let mut l = keys(&self.entry_condition);
        l.extend(self.behaviors.0.iter().flat_map(|b| b.0.required_memories()));
        l
    }
    fn try_start(&mut self, c: &mut GoalCtx, now: i64) -> bool {
        if !met(c, &self.entry_condition) {
            return false;
        }
        self.running = true;
        if self.order == OrderPolicy::Shuffled {
            self.behaviors.shuffle(c);
        }
        for (b, ..) in self.behaviors.0.iter_mut().filter(|b| !b.0.running()) {
            if b.try_start(c, now) && self.policy == RunningPolicy::RunOne {
                break;
            }
        }
        true
    }
    fn tick_or_stop(&mut self, c: &mut GoalCtx, now: i64) {
        for (b, ..) in self.behaviors.0.iter_mut().filter(|b| b.0.running()) {
            b.tick_or_stop(c, now);
        }
        if self.behaviors.0.iter().all(|b| !b.0.running()) {
            self.do_stop(c, now);
        }
    }
    fn do_stop(&mut self, c: &mut GoalCtx, now: i64) {
        self.running = false;
        for (b, ..) in self.behaviors.0.iter_mut().filter(|b| b.0.running()) {
            b.do_stop(c, now);
        }
        for k in &self.exit_erased_memories {
            c.brain_mut().erase_key(*k);
        }
    }
}

/// `TriggerGate.triggerGate`：一刻里试一组 [`OneShot`]，总算做了。里面那些用到的记忆不替它们登记（原版也没有）。
pub fn trigger_gate(triggers: Vec<(OneShot, i32)>, order: OrderPolicy, policy: RunningPolicy) -> OneShot {
    let mut list = Weighted::new(triggers);
    OneShot::new(Vec::new(), move |c, now| {
        if order == OrderPolicy::Shuffled {
            list.shuffle(c);
        }
        for (t, ..) in &mut list.0 {
            if t.trigger(c, now) && policy == RunningPolicy::RunOne {
                break;
            }
        }
        true
    })
}

/// `TriggerGate.triggerOneShuffled`
pub fn trigger_one_shuffled(triggers: Vec<(OneShot, i32)>) -> OneShot {
    trigger_gate(triggers, OrderPolicy::Shuffled, RunningPolicy::RunOne)
}
