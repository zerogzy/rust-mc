//! 测试模组 `rmc_test_ai` 里有原版那种 `Brain` 的生物（openspec 变更 vanilla-extra-villagers，规格 mod-entity-brain、mod-entity-ai）。
//! 只用 `modapi` 的接口写。都是血 20、速度 0.25、跟随范围 16、0.6 × 1.8 的动物，自己不闲逛。
//!
//! | 类型 | 核心活动里有什么 |
//! |---|---|
//! | `thinker` | `MoveToTargetSink`、`LookAtTargetSink`、`interact_with_door`；会开门，路最长 48 |
//! | `plodder` | 同上，不会开门、没有 `interact_with_door`，路最长照默认（16） |
//! | `actor` | 下面这些行为，每个等一条开关记忆，做了什么记在 [`ActorData::log`] |
//!
//! `actor` 的行为（括号里是优先级）：
//!
//! - `cond`（0）：要 [`A`] 有、[`B`] 没有；时长 60，一直能继续。
//! - `timed`（0）：要 [`GO_TIMED`]；时长固定 60，一直能继续；每刻也记（`timed.tick`）。
//! - `first`（0）、`second`（1）：都要 [`GO_ORDER`] 有、[`MARK`] 没有，`first` 另外要 [`GO_FIRST`]；`first` 开始时写 [`MARK`]，两个都是一刻就停。
//! - 一组"按次序、只跑一个"（2），要 [`GO_GROUP`]：`g1` 自己的条件不满足，`g2`、`g3` 能开始；`g2`、`g3` 时长 60，一直能继续。
//! - 一组"打乱、只跑一个"（2），要 [`GO_DICE`]：`nine` 权重 9、`one` 权重 1，都是一刻做完的，所以每刻正好记一条。
//! - 一组"按次序、全部试一遍"（2），要 [`GO_ALL`]：`a1`、`a3` 能开始，`a2` 自己的条件不满足；时长 60，一直能继续。
//! - 一组停下时清掉 [`A`] 的（2），要 [`GO_GATE`]：里面一个 `inner`，时长 5，一直能继续。
//!
//! - `refresh`（1），要 [`GO_REFRESH`]：清掉它，把整个 `Brain` 重新建一遍。
//!
//! `actor` 挨打时（`hurtServer`）往 [`B`] 写 [`HURT_B`]。它另外有活动 `work`（要 `JOB_SITE`，里面 `work`，做一刻就停）、`idle`（里面 `idle`，同样），作息是成年村民的；
//! 每刻自己调 `update_activity_from_schedule`。感应器 `pulse` 间隔 20 刻，只记 `pulse`。

use modapi::brain::{
    Activity, ActivityData, Behavior, Brain, BrainProvider, BoxedBehavior, Conditions, GateBehavior, LookAtTargetSink, MemoryKey, MemoryModuleType, MemoryStatus::*, MoveToTargetSink, OneShot, OrderPolicy, RunningPolicy, Sensor,
    VILLAGER_ACTIVITY, boxed, interact_with_door, memory, sensing,
};
use modapi::{Attribute, AttributeSupplier, EntityClass, EntityFields, EntityTypeBuilder, GoalCtx, Mob, MobCategory, Registrar};

pub const THINKER: &str = "rmc_test_ai:thinker";
pub const PLODDER: &str = "rmc_test_ai:plodder";
pub const ACTOR: &str = "rmc_test_ai:actor";

/// 随存档的。
pub static A: MemoryModuleType<i32> = MemoryModuleType::saved("rmc_test_ai:a");
/// 不随存档的。
pub static B: MemoryModuleType<i32> = MemoryModuleType::new("rmc_test_ai:b");
pub static MARK: MemoryModuleType<bool> = MemoryModuleType::new("rmc_test_ai:mark");
pub static GO_TIMED: MemoryModuleType<bool> = MemoryModuleType::new("rmc_test_ai:go_timed");
pub static GO_ORDER: MemoryModuleType<bool> = MemoryModuleType::new("rmc_test_ai:go_order");
pub static GO_FIRST: MemoryModuleType<bool> = MemoryModuleType::new("rmc_test_ai:go_first");
pub static GO_ALL: MemoryModuleType<bool> = MemoryModuleType::new("rmc_test_ai:go_all");
pub static GO_REFRESH: MemoryModuleType<bool> = MemoryModuleType::new("rmc_test_ai:go_refresh");
/// `actor` 挨打时往 [`B`] 里写的。
pub const HURT_B: i32 = 99;
pub static GO_GROUP: MemoryModuleType<bool> = MemoryModuleType::new("rmc_test_ai:go_group");
pub static GO_DICE: MemoryModuleType<bool> = MemoryModuleType::new("rmc_test_ai:go_dice");
pub static GO_GATE: MemoryModuleType<bool> = MemoryModuleType::new("rmc_test_ai:go_gate");
/// 哪只生物都没用到的。
pub static UNUSED: MemoryModuleType<i32> = MemoryModuleType::new("rmc_test_ai:unused");

/// `actor` 的字段，不随存档。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActorData {
    /// (世界的游戏刻, 什么事)：`名字.start`、`名字.stop`，`timed` 还有 `timed.tick`；一刻做完的行为和感应器只有名字。
    pub log: Vec<(i64, String)>,
}

fn note(c: &mut GoalCtx, what: String) {
    let now = c.game_time();
    if let Some(d) = c.data_mut::<ActorData>() {
        d.log.push((now, what));
    }
}

/// 一直能继续、跑够 `ticks` 刻的行为。
struct Act {
    name: &'static str,
    when: Conditions,
    ticks: i32,
    can_start: bool,
    note_ticks: bool,
}

impl Act {
    fn of(name: &'static str, when: Conditions, ticks: i32) -> Self {
        Self { name, when, ticks, can_start: true, note_ticks: false }
    }
}

impl Behavior for Act {
    fn entry_condition(&self) -> Conditions {
        self.when.clone()
    }
    fn duration(&self) -> (i32, i32) {
        (self.ticks, self.ticks)
    }
    fn check_extra_start_conditions(&mut self, _c: &mut GoalCtx) -> bool {
        self.can_start
    }
    fn start(&mut self, c: &mut GoalCtx, _now: i64) {
        note(c, format!("{}.start", self.name));
    }
    fn can_still_use(&mut self, _c: &mut GoalCtx, _now: i64) -> bool {
        true
    }
    fn tick(&mut self, c: &mut GoalCtx, _now: i64) {
        if self.note_ticks {
            note(c, format!("{}.tick", self.name));
        }
    }
    fn stop(&mut self, c: &mut GoalCtx, _now: i64) {
        note(c, format!("{}.stop", self.name));
    }
}

/// 一刻做完、只记名字的。
fn once(name: &'static str, when: Conditions, mark: bool) -> BoxedBehavior {
    OneShot::new(when, move |c, _| {
        note(c, name.into());
        if mark {
            c.brain_mut().set_memory(&MARK, true);
        }
        true
    })
    .boxed()
}

struct Pulse;

impl Sensor for Pulse {
    fn requires(&self) -> Vec<MemoryKey> {
        Vec::new()
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        note(c, "pulse".into());
    }
}

fn walker_sensors() -> Vec<Box<dyn Sensor>> {
    vec![Box::new(sensing::NearestLivingEntitySensor), Box::new(sensing::PlayerSensor), Box::new(sensing::HurtBySensor)]
}

fn sinks() -> Vec<(i32, BoxedBehavior)> {
    vec![(0, boxed(LookAtTargetSink { min: 45, max: 90 })), (1, boxed(MoveToTargetSink::new()))]
}

fn thinker_activities(_m: &Mob) -> Vec<ActivityData> {
    let mut l = sinks();
    l.push((0, interact_with_door().boxed()));
    vec![ActivityData::new(Activity::CORE, l)]
}

fn plodder_activities(_m: &Mob) -> Vec<ActivityData> {
    vec![ActivityData::new(Activity::CORE, sinks())]
}

fn actor_activities(_m: &Mob) -> Vec<ActivityData> {
    let go = |k: &'static MemoryModuleType<bool>| vec![(k.key(), ValuePresent)];
    let second = vec![(GO_ORDER.key(), ValuePresent), (MARK.key(), ValueAbsent)];
    let first = [second.clone(), go(&GO_FIRST)].concat();
    let core = vec![
        (0, boxed(Act::of("cond", vec![(A.key(), ValuePresent), (B.key(), ValueAbsent)], 60))),
        (0, boxed(Act { note_ticks: true, ..Act::of("timed", go(&GO_TIMED), 60) })),
        (0, once("first", first, true)),
        (1, once("second", second, false)),
        (
            1,
            OneShot::new(go(&GO_REFRESH), |c, _| {
                c.brain_mut().erase_memory(&GO_REFRESH);
                note(c, "refresh".into());
                c.refresh_brain();
                true
            })
            .boxed(),
        ),
        (
            2,
            GateBehavior::boxed(go(&GO_ALL), Vec::new(), OrderPolicy::Ordered, RunningPolicy::TryAll, vec![
                (boxed(Act::of("a1", Vec::new(), 60)), 1),
                (boxed(Act { can_start: false, ..Act::of("a2", Vec::new(), 60) }), 1),
                (boxed(Act::of("a3", Vec::new(), 60)), 1),
            ]),
        ),
        (
            2,
            GateBehavior::boxed(go(&GO_GROUP), Vec::new(), OrderPolicy::Ordered, RunningPolicy::RunOne, vec![
                (boxed(Act { can_start: false, ..Act::of("g1", Vec::new(), 60) }), 1),
                (boxed(Act::of("g2", Vec::new(), 60)), 1),
                (boxed(Act::of("g3", Vec::new(), 60)), 1),
            ]),
        ),
        (2, GateBehavior::run_one(go(&GO_DICE), vec![(once("nine", Vec::new(), false), 9), (once("one", Vec::new(), false), 1)])),
        (2, GateBehavior::boxed(go(&GO_GATE), vec![A.key()], OrderPolicy::Ordered, RunningPolicy::TryAll, vec![(boxed(Act::of("inner", Vec::new(), 5)), 1)])),
        (
            99,
            OneShot::new(Vec::new(), |c, now| {
                let t = c.clock();
                c.brain_mut().update_activity_from_schedule(t, now);
                true
            })
            .boxed(),
        ),
    ];
    // JOB_SITE 要有行为用到才登记得上：活动的条件不登记
    let job = vec![(memory::JOB_SITE.key(), Registered)];
    vec![
        ActivityData::new(Activity::CORE, core),
        ActivityData::new(Activity::WORK, vec![(0, once("work", job, false))]).requires(memory::JOB_SITE.key(), ValuePresent),
        ActivityData::new(Activity::IDLE, vec![(0, once("idle", Vec::new(), false))]),
    ]
}

fn no_init(_b: &mut Brain, _m: &Mob) {}

pub(crate) fn register(r: &mut Registrar) {
    let walker = BrainProvider { opens_doors: true, required_path_length: 48.0, sensors: walker_sensors, activities: thinker_activities, init: no_init };
    let kinds = [
        ("thinker", walker),
        ("plodder", BrainProvider { opens_doors: false, required_path_length: 16.0, activities: plodder_activities, ..walker }),
        ("actor", BrainProvider { sensors: || vec![Box::new(Pulse)], activities: actor_activities, init: |b, _| b.set_schedule(VILLAGER_ACTIVITY), ..walker }),
    ];
    for (path, brain) in kinds {
        let mut class = EntityClass::animal().should_drop_loot(false).fields(EntityFields::of(ActorData::default));
        class.brain = Some(brain);
        if path == "actor" {
            class = class.hurt_server(|c, _, _| c.brain_mut().set_memory(&B, HURT_B));
        }
        let key = r.entity_type(path, EntityTypeBuilder::of(class, MobCategory::Creature).sized(0.6, 1.8));
        r.entity_attributes(key, AttributeSupplier::animal().add(Attribute::MaxHealth, 20.0).add(Attribute::MovementSpeed, 0.25).add(Attribute::FollowRange, 16.0));
    }
}
