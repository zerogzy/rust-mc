//! 记忆（`net/minecraft/world/entity/ai/memory/`）。
//!
//! 照 26.3 `MemoryModuleType.java`、`MemorySlot.java`、`MemoryStatus.java`、`WalkTarget.java`、`ExpirableValue.java`。

use super::super::ai::EntityRef;
use super::nav::NavPath;
use super::sensing::VisibleEntities;
use crate::vitals::Cause;
use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use std::any::Any;
use std::marker::PhantomData;

/// 能放进记忆的东西。
pub trait MemoryValue: Clone + Send + Sync + 'static {
    /// 空的列表等于没有（`Brain.isEmptyCollection`）。
    fn is_empty(&self) -> bool {
        false
    }
    /// 记着的是单独一只生物时是哪只：它不在世界里了，这条记忆就清掉。
    fn entity(&self) -> Option<EntityRef> {
        None
    }
}

/// 能随生物存档的（登记时给了 `Codec` 的）。读不出来的返回 None。
pub trait SavedMemory: MemoryValue {
    fn save(&self) -> Value;
    fn load(v: &Value) -> Option<Self>;
}

type Load = fn(&Value) -> Option<Box<dyn Any + Send + Sync>>;
type Save = fn(&(dyn Any + Send + Sync)) -> Option<Value>;

/// 去掉了类型的 [`MemoryModuleType`]。
#[derive(Clone, Copy)]
pub struct MemoryKey {
    pub id: &'static str,
    codec: Option<(Load, Save)>,
    entity: fn(&(dyn Any + Send + Sync)) -> Option<EntityRef>,
}

impl PartialEq for MemoryKey {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}

impl std::fmt::Debug for MemoryKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id)
    }
}

fn load_any<T: SavedMemory>(v: &Value) -> Option<Box<dyn Any + Send + Sync>> {
    T::load(v).map(|t| Box::new(t) as Box<dyn Any + Send + Sync>)
}

fn save_any<T: SavedMemory>(v: &(dyn Any + Send + Sync)) -> Option<Value> {
    v.downcast_ref::<T>().map(T::save)
}

fn entity_any<T: MemoryValue>(v: &(dyn Any + Send + Sync)) -> Option<EntityRef> {
    v.downcast_ref::<T>().and_then(T::entity)
}

/// 一种记忆（`MemoryModuleType<T>`）。写成 `static`，全名带命名空间；同一个全名在哪都得是同一个 `T`。
pub struct MemoryModuleType<T> {
    key: MemoryKey,
    _t: PhantomData<fn() -> T>,
}

impl<T: MemoryValue> MemoryModuleType<T> {
    /// 不进存档的。
    pub const fn new(id: &'static str) -> Self {
        Self { key: MemoryKey { id, codec: None, entity: entity_any::<T> }, _t: PhantomData }
    }

    pub const fn key(&self) -> MemoryKey {
        self.key
    }
}

impl<T: SavedMemory> MemoryModuleType<T> {
    /// 随生物存档的。
    pub const fn saved(id: &'static str) -> Self {
        Self { key: MemoryKey { id, codec: Some((load_any::<T>, save_any::<T>)), entity: entity_any::<T> }, _t: PhantomData }
    }
}

/// 开始一个行为、一个活动要这条记忆怎样（`MemoryStatus`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryStatus {
    ValuePresent,
    ValueAbsent,
    /// 有没有都行，只是要用到。
    Registered,
}

/// 一条记忆现在的值（`MemorySlot`）。
pub(super) struct Slot {
    pub(super) key: MemoryKey,
    value: Option<Box<dyn Any + Send + Sync>>,
    /// 剩余刻数；None 是不会忘。
    ttl: Option<i64>,
}

impl Slot {
    fn clear(&mut self) {
        (self.value, self.ttl) = (None, None);
    }
}

/// 一只生物的全部记忆。只有登记过的类型存得进去。
#[derive(Default)]
pub struct Memories {
    slots: Vec<Slot>,
}

impl Memories {
    pub(super) fn register(&mut self, key: MemoryKey) {
        if self.find(key.id).is_none() {
            self.slots.push(Slot { key, value: None, ttl: None });
        }
    }

    fn find(&self, id: &'static str) -> Option<usize> {
        // 同一个 static 的名字地址一样，先比地址
        self.slots.iter().position(|s| std::ptr::eq(s.key.id, id)).or_else(|| self.slots.iter().position(|s| s.key.id == id))
    }

    pub fn get<T: MemoryValue>(&self, ty: &MemoryModuleType<T>) -> Option<&T> {
        self.slots[self.find(ty.key.id)?].value.as_ref()?.downcast_ref()
    }

    pub fn get_mut<T: MemoryValue>(&mut self, ty: &MemoryModuleType<T>) -> Option<&mut T> {
        let i = self.find(ty.key.id)?;
        self.slots[i].value.as_mut()?.downcast_mut()
    }

    /// 剩余刻数（`getTimeUntilExpiry`）；没有这条记忆、不会忘的是 None。
    pub fn time_to_live<T: MemoryValue>(&self, ty: &MemoryModuleType<T>) -> Option<i64> {
        self.slots[self.find(ty.key.id)?].ttl
    }

    pub(super) fn set<T: MemoryValue>(&mut self, ty: &MemoryModuleType<T>, value: Option<T>, ttl: Option<i64>) {
        let Some(i) = self.find(ty.key.id) else { return };
        match value.filter(|v| !v.is_empty()) {
            Some(v) => (self.slots[i].value, self.slots[i].ttl) = (Some(Box::new(v) as Box<dyn Any + Send + Sync>), ttl),
            None => self.slots[i].clear(),
        }
    }

    pub(super) fn erase(&mut self, key: MemoryKey) {
        if let Some(i) = self.find(key.id) {
            self.slots[i].clear();
        }
    }

    pub(super) fn clear(&mut self) {
        self.slots.iter_mut().for_each(Slot::clear);
    }

    /// `Brain.checkMemory`：没登记过的怎么问都是 false。
    pub fn check(&self, key: MemoryKey, status: MemoryStatus) -> bool {
        self.find(key.id).is_some_and(|i| match status {
            MemoryStatus::Registered => true,
            MemoryStatus::ValuePresent => self.slots[i].value.is_some(),
            MemoryStatus::ValueAbsent => self.slots[i].value.is_none(),
        })
    }

    /// `MemorySlot.tick`；`gone` 说哪些生物不在世界里了。
    pub(super) fn tick(&mut self, gone: impl Fn(EntityRef) -> bool) {
        for s in &mut self.slots {
            let Some(v) = &s.value else { continue };
            if (s.key.entity)(&**v).is_some_and(&gone) || s.ttl.is_some_and(|t| t <= 0) {
                s.clear();
            } else if let Some(t) = &mut s.ttl {
                *t -= 1;
            }
        }
    }

    /// 记着这个生物的都忘掉。
    pub(super) fn forget(&mut self, who: EntityRef) {
        for s in &mut self.slots {
            if s.value.as_ref().is_some_and(|v| (s.key.entity)(&**v) == Some(who)) {
                s.clear();
            }
        }
    }

    /// `Brain.pack`：能存的那些，`{"memories": {全名: {"value": …, "ttl": …}}}`；一条也没有是 None。
    pub(super) fn pack(&self) -> Option<Value> {
        let mut out = serde_json::Map::new();
        for s in &self.slots {
            let (Some(v), Some((_, save))) = (&s.value, s.key.codec) else { continue };
            let Some(v) = save(&**v) else { continue };
            let mut e = json!({ "value": v });
            if let Some(t) = s.ttl {
                e["ttl"] = json!(t);
            }
            out.insert(s.key.id.into(), e);
        }
        (!out.is_empty()).then(|| json!({ "memories": out }))
    }

    /// 读回 [`Self::pack`] 写的。这只生物没登记的、读不出来的跳过，每种写一条警告。
    pub(super) fn unpack(&mut self, packed: &Value) {
        for (id, e) in packed.get("memories").and_then(Value::as_object).into_iter().flatten() {
            let slot = self.slots.iter_mut().find(|s| s.key.id == id);
            let Some((v, s)) = slot.and_then(|s| Some((load_value(s, e)?, s))) else {
                warn_skipped(id);
                continue;
            };
            (s.value, s.ttl) = (Some(v), e.get("ttl").and_then(Value::as_i64));
        }
    }
}

fn load_value(s: &Slot, e: &Value) -> Option<Box<dyn Any + Send + Sync>> {
    s.key.codec?.0(e.get("value")?)
}

/// 一个存档里同一种可能有几百只生物记着，只说一次。
fn warn_skipped(id: &str) {
    world::log::warn_once(format!("存档里生物的记忆 {id} 认不得或读不出来，跳过"));
}

// ---------------- 记忆里放的东西 ----------------

/// 哪个维度的哪一格（`GlobalPos`）。引擎只有主世界，维度只在存档里写。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GlobalPos(pub [i32; 3]);

const OVERWORLD: &str = "minecraft:overworld";

impl GlobalPos {
    pub fn of(p: IVec3) -> Self {
        Self(p.to_array())
    }

    pub fn pos(self) -> IVec3 {
        self.0.into()
    }
}

impl MemoryValue for GlobalPos {}
impl SavedMemory for GlobalPos {
    fn save(&self) -> Value {
        json!({ "dimension": OVERWORLD, "pos": self.0 })
    }
    fn load(v: &Value) -> Option<Self> {
        if v.get("dimension")?.as_str()? != OVERWORLD {
            return None;
        }
        serde_json::from_value(v.get("pos")?.clone()).ok().map(Self).filter(|p| crate::mob::poi::sane(p.pos()))
    }
}

macro_rules! plain_memory {
    ($($t:ty),*) => {$(
        impl MemoryValue for $t {}
        impl SavedMemory for $t {
            fn save(&self) -> Value {
                json!(self)
            }
            fn load(v: &Value) -> Option<Self> {
                serde_json::from_value(v.clone()).ok()
            }
        }
    )*};
}
plain_memory!(bool, i32, u32, i64);

impl MemoryValue for IVec3 {}
impl MemoryValue for Cause {}
impl MemoryValue for NavPath {}
impl MemoryValue for VisibleEntities {}
impl MemoryValue for EntityRef {
    fn entity(&self) -> Option<EntityRef> {
        Some(*self)
    }
}
impl<T: Clone + Send + Sync + 'static> MemoryValue for Vec<T> {
    fn is_empty(&self) -> bool {
        Vec::is_empty(self)
    }
}

/// 看着、走向的是什么（`PositionTracker`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PositionTracker {
    /// `BlockPosTracker(BlockPos)`、`BlockPosTracker(Vec3)`：一格和里面的一个点。
    Block(IVec3, DVec3),
    /// `EntityTracker(entity, trackEyeHeight, targetEyeHeight)`。
    Entity { entity: EntityRef, track_eye_height: bool, target_eye_height: bool },
}

impl PositionTracker {
    /// 看这一格的正中间。
    pub fn block(p: IVec3) -> Self {
        Self::Block(p, p.as_dvec3() + 0.5)
    }

    pub fn point(p: DVec3) -> Self {
        Self::Block(p.floor().as_ivec3(), p)
    }

    pub fn entity(entity: EntityRef, track_eye_height: bool) -> Self {
        Self::Entity { entity, track_eye_height, target_eye_height: false }
    }
}

impl MemoryValue for PositionTracker {
    fn entity(&self) -> Option<EntityRef> {
        match self {
            Self::Block(..) => None,
            Self::Entity { entity, .. } => Some(*entity),
        }
    }
}

/// 要走去哪、多快、走到多近算到（`WalkTarget`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkTarget {
    pub target: PositionTracker,
    pub speed_modifier: f32,
    pub close_enough_dist: i32,
}

impl WalkTarget {
    pub fn block(p: IVec3, speed_modifier: f32, close_enough_dist: i32) -> Self {
        Self { target: PositionTracker::block(p), speed_modifier, close_enough_dist }
    }

    pub fn entity(e: EntityRef, speed_modifier: f32, close_enough_dist: i32) -> Self {
        Self { target: PositionTracker::entity(e, false), speed_modifier, close_enough_dist }
    }
}

impl MemoryValue for WalkTarget {
    fn entity(&self) -> Option<EntityRef> {
        self.target.entity()
    }
}

// ---------------- 原版自带的，这里的感应器和行为用得到的 ----------------

macro_rules! memories {
    ($($(#[$m:meta])* $name:ident: $t:ty = $how:ident($id:literal);)*) => {$(
        $(#[$m])*
        pub static $name: MemoryModuleType<$t> = MemoryModuleType::$how(concat!("minecraft:", $id));
    )*};
}

memories! {
    HOME: GlobalPos = saved("home");
    JOB_SITE: GlobalPos = saved("job_site");
    POTENTIAL_JOB_SITE: GlobalPos = saved("potential_job_site");
    MEETING_POINT: GlobalPos = saved("meeting_point");
    SECONDARY_JOB_SITE: Vec<GlobalPos> = new("secondary_job_site");
    NEAREST_LIVING_ENTITIES: Vec<EntityRef> = new("mobs");
    NEAREST_VISIBLE_LIVING_ENTITIES: VisibleEntities = new("visible_mobs");
    VISIBLE_VILLAGER_BABIES: Vec<EntityRef> = new("visible_villager_babies");
    NEAREST_PLAYERS: Vec<EntityRef> = new("nearest_players");
    NEAREST_VISIBLE_PLAYER: EntityRef = new("nearest_visible_player");
    NEAREST_VISIBLE_ATTACKABLE_PLAYER: EntityRef = new("nearest_visible_targetable_player");
    NEAREST_VISIBLE_ATTACKABLE_PLAYERS: Vec<EntityRef> = new("nearest_visible_targetable_players");
    WALK_TARGET: WalkTarget = new("walk_target");
    LOOK_TARGET: PositionTracker = new("look_target");
    ATTACK_TARGET: EntityRef = new("attack_target");
    INTERACTION_TARGET: EntityRef = new("interaction_target");
    BREED_TARGET: EntityRef = new("breed_target");
    PATH: NavPath = new("path");
    DOORS_TO_CLOSE: Vec<GlobalPos> = new("doors_to_close");
    NEAREST_BED: IVec3 = new("nearest_bed");
    HURT_BY: Cause = new("hurt_by");
    HURT_BY_ENTITY: EntityRef = new("hurt_by_entity");
    NEAREST_HOSTILE: EntityRef = new("nearest_hostile");
    HIDING_PLACE: GlobalPos = new("hiding_place");
    HEARD_BELL_TIME: i64 = new("heard_bell_time");
    CANT_REACH_WALK_TARGET_SINCE: i64 = new("cant_reach_walk_target_since");
    GOLEM_DETECTED_RECENTLY: bool = saved("golem_detected_recently");
    LAST_SLEPT: i64 = saved("last_slept");
    LAST_WOKEN: i64 = saved("last_woken");
    LAST_WORKED_AT_POI: i64 = saved("last_worked_at_poi");
    /// 地上的哪一件（编号）。
    NEAREST_VISIBLE_WANTED_ITEM: u32 = new("nearest_visible_wanted_item");
    ITEM_PICKUP_COOLDOWN_TICKS: i32 = new("item_pickup_cooldown_ticks");
}
