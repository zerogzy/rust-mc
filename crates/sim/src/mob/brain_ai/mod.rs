//! 原版的 `Brain`（openspec 变更 vanilla-extra-villagers，design.md D6、D7）：记忆、感应器、按活动分的行为、作息。
//! 实体类登记了 [`BrainProvider`] 的用它，和两个 `GoalSelector` 可以同时有。原有动物的 `brain.rs` 是另一回事。
//!
//! 照 26.3 `net/minecraft/world/entity/ai/Brain.java`、`ActivityData.java`、`world/entity/schedule/Activity.java`。改动：
//! - 同一优先级里各活动的先后照登记的次序，原版是哈希表的顺序；
//! - 记着的生物只存编号，不在世界里了就清掉（`memory.rs`）。

pub mod behavior;
pub mod memory;
pub mod nav;
pub mod schedule;
pub mod sensing;
pub mod sinks;

pub use behavior::{Behavior, BehaviorControl, BoxedBehavior, Conditions, DoNothing, GateBehavior, OneShot, OrderPolicy, RunningPolicy, boxed, trigger_gate, trigger_one_shuffled};
pub use memory::{GlobalPos, Memories, MemoryKey, MemoryModuleType, MemoryStatus, MemoryValue, PositionTracker, SavedMemory, WalkTarget};
pub use nav::NavPath;
pub use schedule::{BABY_VILLAGER_ACTIVITY, Schedule, VILLAGER_ACTIVITY};
pub use sensing::{HurtBySensor, NearestItemSensor, NearestLivingEntitySensor, PlayerSensor, Sensor, VisibleEntities};
pub use sinks::{LookAtTargetSink, MoveToTargetSink, close_doors, interact_with_door};

use super::Mob;
use super::ai::{EntityRef, GoalCtx};
use serde_json::Value;
use std::sync::OnceLock;

/// 一种活动（`Activity`），按全名比。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Activity(pub &'static str);

impl Activity {
    pub const CORE: Self = Self("minecraft:core");
    pub const IDLE: Self = Self("minecraft:idle");
    pub const WORK: Self = Self("minecraft:work");
    pub const PLAY: Self = Self("minecraft:play");
    pub const REST: Self = Self("minecraft:rest");
    pub const MEET: Self = Self("minecraft:meet");
    pub const PANIC: Self = Self("minecraft:panic");
    pub const RAID: Self = Self("minecraft:raid");
    pub const PRE_RAID: Self = Self("minecraft:pre_raid");
    pub const HIDE: Self = Self("minecraft:hide");
    pub const FIGHT: Self = Self("minecraft:fight");
}

/// 一种活动里有什么（`ActivityData`）。
pub struct ActivityData {
    pub activity: Activity,
    /// 优先级和行为，数字小的先。
    pub behaviors: Vec<(i32, BoxedBehavior)>,
    /// 换到这种活动要满足的记忆。
    pub conditions: Conditions,
    /// 离开这种活动时清掉的记忆。
    pub memories_to_erase_when_stopped: Vec<MemoryKey>,
}

impl ActivityData {
    pub fn new(activity: Activity, behaviors: Vec<(i32, BoxedBehavior)>) -> Self {
        Self { activity, behaviors, conditions: Vec::new(), memories_to_erase_when_stopped: Vec::new() }
    }

    pub fn requires(mut self, key: MemoryKey, status: MemoryStatus) -> Self {
        self.conditions.push((key, status));
        self
    }

    pub fn erases(mut self, key: MemoryKey) -> Self {
        self.memories_to_erase_when_stopped.push(key);
        self
    }
}

/// 实体类怎么建自己的 `Brain`（`Brain.Provider`），登记用 `EntityClass::brain`。
#[derive(Clone, Copy, Debug)]
pub struct BrainProvider {
    /// `getNavigation().setCanOpenDoors`
    pub opens_doors: bool,
    /// `getNavigation().setRequiredPathLength`，原版不设是 16；路最长是它和跟随范围里大的那个。
    pub required_path_length: f32,
    pub sensors: fn() -> Vec<Box<dyn Sensor>>,
    /// 看着这只生物现在的样子建（村民的职业、大小）。
    pub activities: fn(&Mob) -> Vec<ActivityData>,
    /// 建好、放回存档里的记忆以后调：设作息、默认活动。
    pub init: fn(&mut Brain, &Mob),
}

/// 一只生物的 `Brain`。
#[derive(Default)]
pub struct Brain {
    memories: Memories,
    sensors: Vec<sensing::Timer>,
    /// 按优先级排好。
    behaviors: Vec<(i32, Activity, BoxedBehavior)>,
    requirements: Vec<(Activity, Conditions)>,
    erase_when_stopped: Vec<(Activity, Vec<MemoryKey>)>,
    active: Vec<Activity>,
    default_activity: Option<Activity>,
    schedule: Option<&'static str>,
    last_schedule_update: Option<i64>,
    /// 这只生物的第几个（[`GoalCtx::refresh_brain`] 每换一次加一）。
    serial: u32,
    /// 正在走一刻：感应器和行为被取下来了。
    ticking: bool,
    /// 走到一半有行为要求全部停下，由 [`GoalCtx::tick_brain`] 去停。
    stop_all: bool,
}

impl Brain {
    /// `rand(n)` 是 `random.nextInt(n)`：感应器第一次更新错开用。
    fn new(p: &BrainProvider, m: &Mob, packed: Option<&Value>, mut rand: impl FnMut(i32) -> i32) -> Self {
        let mut b = Self::default();
        for s in (p.sensors)() {
            s.requires().into_iter().for_each(|k| b.memories.register(k));
            let delay = rand(s.scan_rate());
            b.sensors.push(sensing::Timer::new(s, delay));
        }
        for a in (p.activities)(m) {
            b.add_activity(a);
        }
        if let Some(v) = packed {
            b.memories.unpack(v);
        }
        b.use_default_activity();
        (p.init)(&mut b, m);
        b
    }

    fn add_activity(&mut self, a: ActivityData) {
        // 条件里的记忆不替它登记（原版也没有）
        self.requirements.push((a.activity, a.conditions));
        if !a.memories_to_erase_when_stopped.is_empty() {
            self.erase_when_stopped.push((a.activity, a.memories_to_erase_when_stopped));
        }
        for (priority, b) in a.behaviors {
            b.required_memories().into_iter().for_each(|k| self.memories.register(k));
            self.behaviors.push((priority, a.activity, b));
        }
        self.behaviors.sort_by_key(|b| b.0);
    }

    // ---------------- 记忆 ----------------

    pub fn memory<T: MemoryValue>(&self, ty: &MemoryModuleType<T>) -> Option<&T> {
        self.memories.get(ty)
    }

    pub fn memory_mut<T: MemoryValue>(&mut self, ty: &MemoryModuleType<T>) -> Option<&mut T> {
        self.memories.get_mut(ty)
    }

    pub fn has_memory<T: MemoryValue>(&self, ty: &MemoryModuleType<T>) -> bool {
        self.memories.get(ty).is_some()
    }

    /// `checkMemory`
    pub fn check_memory(&self, key: MemoryKey, status: MemoryStatus) -> bool {
        self.memories.check(key, status)
    }

    /// 记下；没登记过的类型没有效果，空的列表等于忘掉。
    pub fn set_memory<T: MemoryValue>(&mut self, ty: &MemoryModuleType<T>, value: T) {
        self.memories.set(ty, Some(value), None);
    }

    /// 有就记下，没有就忘掉（`setMemory(type, Optional)`）。
    pub fn set_memory_opt<T: MemoryValue>(&mut self, ty: &MemoryModuleType<T>, value: Option<T>) {
        self.memories.set(ty, value, None);
    }

    /// `setMemoryWithExpiry`
    pub fn set_memory_with_expiry<T: MemoryValue>(&mut self, ty: &MemoryModuleType<T>, value: T, ticks: i64) {
        self.memories.set(ty, Some(value), Some(ticks));
    }

    /// `getTimeUntilExpiry`；不会忘的是 None。
    pub fn time_until_expiry<T: MemoryValue>(&self, ty: &MemoryModuleType<T>) -> Option<i64> {
        self.memories.time_to_live(ty)
    }

    pub fn erase_memory<T: MemoryValue>(&mut self, ty: &MemoryModuleType<T>) {
        self.memories.erase(ty.key());
    }

    pub fn erase_key(&mut self, key: MemoryKey) {
        self.memories.erase(key);
    }

    pub fn clear_memories(&mut self) {
        self.memories.clear();
    }

    /// 存档用（`Brain.pack`）。
    pub(super) fn pack(&self) -> Option<Value> {
        self.memories.pack()
    }

    // ---------------- 活动 ----------------

    pub fn is_active(&self, a: Activity) -> bool {
        self.active.contains(&a)
    }

    /// 核心活动以外激活着的那个（`getActiveNonCoreActivity`）。
    pub fn active_non_core_activity(&self) -> Option<Activity> {
        self.active.iter().copied().find(|a| *a != Activity::CORE)
    }

    pub fn set_default_activity(&mut self, a: Activity) {
        self.default_activity = Some(a);
    }

    pub fn use_default_activity(&mut self) {
        self.set_active_activity(self.default_activity.unwrap_or(Activity::IDLE));
    }

    /// 要的记忆都满足就换过去，不满足就换成默认的。
    pub fn set_active_activity_if_possible(&mut self, a: Activity) {
        if self.requirements_met(a) { self.set_active_activity(a) } else { self.use_default_activity() }
    }

    /// 换成第一个满足的，都不满足就不动。
    pub fn set_active_activity_to_first_valid(&mut self, list: &[Activity]) {
        if let Some(a) = list.iter().copied().find(|a| self.requirements_met(*a)) {
            self.set_active_activity(a);
        }
    }

    fn requirements_met(&self, a: Activity) -> bool {
        self.requirements.iter().rev().find(|r| r.0 == a).is_some_and(|r| r.1.iter().all(|&(k, s)| self.check_memory(k, s)))
    }

    fn set_active_activity(&mut self, a: Activity) {
        if self.is_active(a) {
            return;
        }
        let gone: Vec<MemoryKey> = self.erase_when_stopped.iter().filter(|e| e.0 != a && self.active.contains(&e.0)).flat_map(|e| e.1.iter().copied()).collect();
        gone.into_iter().for_each(|k| self.memories.erase(k));
        self.active.clear();
        self.active.push(Activity::CORE);
        if a != Activity::CORE {
            self.active.push(a);
        }
    }

    /// 作息的名字（`setSchedule`），见 [`Schedule::named`]。
    pub fn set_schedule(&mut self, name: &'static str) {
        self.schedule = Some(name);
    }

    /// `updateActivityFromSchedule`：隔 20 刻以上才看一次。`day_time` 是一天里的时刻，可以不取余。
    pub fn update_activity_from_schedule(&mut self, day_time: i64, now: i64) {
        if self.last_schedule_update.is_some_and(|t| now - t <= 20) {
            return;
        }
        self.last_schedule_update = Some(now);
        let a = self.schedule.and_then(Schedule::named).map_or(Activity::IDLE, |s| s.at(day_time));
        if !self.is_active(a) {
            self.set_active_activity_if_possible(a);
        }
    }

    /// 正在跑几个行为（`getRunningBehaviors`）；一刻走到一半时是 0。
    pub fn running_behaviors(&self) -> usize {
        self.behaviors.iter().filter(|b| b.2.running()).count()
    }
}

// ---------------- 走一刻 ----------------

fn empty() -> &'static Brain {
    static EMPTY: OnceLock<Brain> = OnceLock::new();
    EMPTY.get_or_init(Brain::default)
}

impl Mob {
    /// 这个玩家走了，编号会给下一个进来的人：记着他的都忘掉（原版记的是实体本身，不会认错人）。
    /// 看得见谁（`VisibleEntities`）那几条不管，感应器一秒重看一次。
    pub(super) fn forget_player(&mut self, who: u32) {
        let fighting = self.target == who;
        if fighting {
            self.target = 0;
        }
        if self.attacker == who {
            self.attacker = 0;
        }
        if self.local_credit.is_some_and(|c| c.0 == who) {
            self.local_credit = None;
        }
        let who = EntityRef::Human(who);
        let Some(e) = self.ext.as_mut() else { return };
        e.foe_left |= fighting;
        e.last_damage_by = e.last_damage_by.filter(|&by| by != who);
        e.last_hurt_by = e.last_hurt_by.filter(|h| h.0 != who);
        if let Some(b) = &mut e.mind {
            b.memories.forget(who);
        }
    }

    /// 这只生物的 `Brain`；还没想过一次的、没登记的是 None。
    pub fn brain(&self) -> Option<&Brain> {
        self.ext.as_ref()?.mind.as_deref()
    }

    pub fn brain_mut(&mut self) -> Option<&mut Brain> {
        self.ext.as_mut()?.mind.as_deref_mut()
    }
}

impl GoalCtx<'_> {
    /// 自己的 `Brain`；没登记的、第一刻还没走到 `Brain` 的是一个空的，查什么都没有。
    pub fn brain(&self) -> &Brain {
        self.m.brain().unwrap_or_else(|| empty())
    }

    /// 同上，要改的；登记了还没建的当场建好（实体类的 `tick`、`hurtServer` 可能在 `Brain` 的第一刻之前就写记忆）。
    pub fn brain_mut(&mut self) -> &mut Brain {
        self.ensure_brain();
        self.m.ext_mut().mind.get_or_insert_default()
    }

    /// 还没有的话照实体类登记的建一个，读档读来的记忆放回去。
    fn ensure_brain(&mut self) {
        if self.m.brain().is_none() {
            let packed = self.m.ext_mut().packed_mind.take();
            self.make_brain(packed.as_ref(), 0);
        }
    }

    /// 别的生物的 `Brain`（自己用 [`Self::brain`]）。
    pub fn brain_of(&self, e: EntityRef) -> Option<&Brain> {
        let EntityRef::Mob(id) = e else { return None };
        self.mobs.get(id)?.brain()
    }

    pub fn brain_of_mut(&mut self, e: EntityRef) -> Option<&mut Brain> {
        let EntityRef::Mob(id) = e else { return None };
        let i = self.mobs.find(id)?;
        self.mobs.list[i].brain_mut()
    }

    /// 世界的游戏刻（`level.getGameTime()`），随存档。
    pub fn game_time(&self) -> i64 {
        self.mobs.game_time
    }

    /// 停下正在跑的行为，照现在的样子重新建一个，记忆能存的留着（`Villager.refreshBrain`）。
    pub fn refresh_brain(&mut self) {
        self.stop_brain();
        let (packed, serial) = (self.brain().pack(), self.brain().serial + 1);
        self.make_brain(packed.as_ref(), serial);
    }

    /// `Brain.stopAll`。在感应器、行为里面调时，正在走的这一批已经取下来了，等调它的那个返回就停。
    pub fn stop_brain(&mut self) {
        let now = self.game_time();
        let b = self.brain_mut();
        if b.ticking {
            b.stop_all = true;
            return;
        }
        let mut list = std::mem::take(&mut b.behaviors);
        self.stop_running(&mut list, now);
        self.brain_mut().behaviors = list;
    }

    fn stop_running(&mut self, list: &mut [(i32, Activity, BoxedBehavior)], now: i64) {
        for b in list.iter_mut().filter(|b| b.2.running()) {
            b.2.do_stop(self, now);
        }
    }

    fn make_brain(&mut self, packed: Option<&Value>, serial: u32) {
        let Some(p) = super::types::get(self.m.kind).and_then(|t| t.builder.class.brain) else { return };
        let mut b = Brain::new(&p, self.m, packed, |n| self.mobs.n(n.max(1) as u32) as i32);
        b.serial = serial;
        // 原版设了作息的（村民）建好就看一次：半夜读档的接着睡
        if b.schedule.is_some() {
            b.update_activity_from_schedule(self.clock(), self.game_time());
        }
        self.m.ext_mut().mind = Some(Box::new(b));
    }

    /// 刚走完的那个感应器或行为要求过全部停下、或者换了新的 `Brain`（第 `serial` 个换掉了）：停下取下来的这些。
    /// 返回 true 是换过了，旧的这些到此为止（原版旧的还会把这一刻走完，做的事都落在新的 `Brain` 上）。
    fn interrupted(&mut self, list: &mut [(i32, Activity, BoxedBehavior)], serial: u32, now: i64) -> bool {
        let b = self.brain_mut();
        let replaced = b.serial != serial;
        if replaced || std::mem::take(&mut b.stop_all) {
            self.stop_running(list, now);
        }
        replaced
    }

    /// 走一刻（`Brain.tick`）；没登记 `Brain` 的什么也不做。
    pub(super) fn tick_brain(&mut self) {
        if super::types::get(self.m.kind).is_none_or(|t| t.builder.class.brain.is_none()) {
            return;
        }
        self.ensure_brain();
        self.tick_navigation();
        let now = self.game_time();
        let mut b = self.m.ext_mut().mind.take().expect("上面刚建好");
        b.memories.tick(|e| match e {
            EntityRef::Human(id) => self.mobs.player(id).is_none(),
            EntityRef::Mob(id) => id != self.m.id && self.mobs.get(id).is_none(),
        });
        let (mut sensors, mut behaviors) = (std::mem::take(&mut b.sensors), std::mem::take(&mut b.behaviors));
        let serial = b.serial;
        b.ticking = true;
        self.m.ext_mut().mind = Some(b);
        for s in &mut sensors {
            s.tick(self);
        }
        if self.interrupted(&mut behaviors, serial, now) {
            return;
        }
        for i in 0..behaviors.len() {
            if self.brain().is_active(behaviors[i].1) && !behaviors[i].2.running() {
                behaviors[i].2.try_start(self, now);
                if self.interrupted(&mut behaviors, serial, now) {
                    return;
                }
            }
        }
        // 原版先记下哪些在跑，再逐个走
        let running: Vec<usize> = (0..behaviors.len()).filter(|&i| behaviors[i].2.running()).collect();
        for i in running {
            behaviors[i].2.tick_or_stop(self, now);
            if self.interrupted(&mut behaviors, serial, now) {
                return;
            }
        }
        let b = self.brain_mut();
        (b.sensors, b.behaviors, b.ticking) = (sensors, behaviors, false);
    }
}
