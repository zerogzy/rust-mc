//! 感应器（`net/minecraft/world/entity/ai/sensing/`）。
//!
//! 照 26.3 `Sensor.java`、`NearestLivingEntitySensor.java`、`PlayerSensor.java`、`HurtBySensor.java`，和
//! `ai/memory/NearestVisibleLivingEntities.java`。

use super::super::ai::{EntityRef, GoalCtx};
use super::super::types::Attribute;
use super::memory::{self as mem, MemoryKey};
use glam::DVec3;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// 隔一阵看一次周围、更新记忆（`Sensor`）。
pub trait Sensor: Send + Sync {
    /// 几刻一次。
    fn scan_rate(&self) -> i32 {
        20
    }
    /// 用到的记忆，`Brain` 照它登记。
    fn requires(&self) -> Vec<MemoryKey>;
    fn do_tick(&mut self, c: &mut GoalCtx);
}

pub(super) struct Timer {
    s: Box<dyn Sensor>,
    left: i32,
}

impl Timer {
    pub(super) fn new(s: Box<dyn Sensor>, delay: i32) -> Self {
        Self { s, left: delay }
    }

    pub(super) fn tick(&mut self, c: &mut GoalCtx) {
        self.left -= 1;
        if self.left <= 0 {
            self.left = self.s.scan_rate();
            self.s.do_tick(c);
        }
    }
}

/// 附近活着的，由近到远；看不看得见用到时才算，算过的记着（`NearestVisibleLivingEntities`）。
#[derive(Clone, Debug, Default)]
pub struct VisibleEntities(Arc<Vec<(EntityRef, AtomicU8)>>);

const UNKNOWN: u8 = 0;
const SEEN: u8 = 1;
const HIDDEN: u8 = 2;

impl VisibleEntities {
    pub fn new(list: &[EntityRef]) -> Self {
        Self(Arc::new(list.iter().map(|e| (*e, AtomicU8::new(UNKNOWN))).collect()))
    }

    fn sees(c: &GoalCtx, e: &(EntityRef, AtomicU8)) -> bool {
        match e.1.load(Ordering::Relaxed) {
            UNKNOWN => {
                let seen = c.is_entity_targetable(e.0);
                e.1.store(if seen { SEEN } else { HIDDEN }, Ordering::Relaxed);
                seen
            }
            s => s == SEEN,
        }
    }

    /// 看得见的里面最近的、`pick` 点头的。
    pub fn find_closest(&self, c: &GoalCtx, pick: impl Fn(EntityRef) -> bool) -> Option<EntityRef> {
        self.0.iter().find(|e| pick(e.0) && Self::sees(c, e)).map(|e| e.0)
    }

    /// 看得见的里面 `pick` 点头的，由近到远。
    pub fn find_all(&self, c: &GoalCtx, pick: impl Fn(EntityRef) -> bool) -> Vec<EntityRef> {
        self.0.iter().filter(|e| pick(e.0) && Self::sees(c, e)).map(|e| e.0).collect()
    }

    pub fn contains(&self, c: &GoalCtx, e: EntityRef) -> bool {
        self.find_closest(c, |o| o == e).is_some()
    }
}

impl GoalCtx<'_> {
    /// 记忆 `visible_mobs` 里的；还没有这条记忆时是空的。
    pub fn visible_entities(&self) -> VisibleEntities {
        self.brain().memory(&mem::NEAREST_VISIBLE_LIVING_ENTITIES).cloned().unwrap_or_default()
    }

    /// `Sensor.isEntityTargetable`：跟随范围以内、看得见；正在打的那个不管潜行、隐身。
    pub fn is_entity_targetable(&self, e: EntityRef) -> bool {
        let range = self.attribute_value(Attribute::FollowRange);
        let Some(v) = self.entity(e) else { return false };
        if self.brain().memory(&mem::ATTACK_TARGET) == Some(&e) {
            return v.pos.distance_squared(self.position()) <= range.max(2.0).powi(2) && self.has_line_of_sight(e);
        }
        self.targeting(&v, range, true)
    }

    /// `Sensor.isEntityAttackable`
    pub fn is_entity_attackable(&self, e: EntityRef) -> bool {
        self.hostile_to(e) && self.is_entity_targetable(e)
    }
}

/// `NearestLivingEntitySensor`
pub struct NearestLivingEntitySensor;

impl Sensor for NearestLivingEntitySensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![mem::NEAREST_LIVING_ENTITIES.key(), mem::NEAREST_VISIBLE_LIVING_ENTITIES.key()]
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        let range = c.attribute_value(Attribute::FollowRange);
        let l = c.living_entities(DVec3::splat(range));
        let b = c.brain_mut();
        b.set_memory(&mem::NEAREST_VISIBLE_LIVING_ENTITIES, VisibleEntities::new(&l));
        b.set_memory(&mem::NEAREST_LIVING_ENTITIES, l);
    }
}

/// `PlayerSensor`
pub struct PlayerSensor;

impl Sensor for PlayerSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![
            mem::NEAREST_PLAYERS.key(),
            mem::NEAREST_VISIBLE_PLAYER.key(),
            mem::NEAREST_VISIBLE_ATTACKABLE_PLAYER.key(),
            mem::NEAREST_VISIBLE_ATTACKABLE_PLAYERS.key(),
        ]
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        let players = c.players_within(c.attribute_value(Attribute::FollowRange));
        let visible: Vec<EntityRef> = players.iter().copied().filter(|p| c.is_entity_targetable(*p)).collect();
        let attackable: Vec<EntityRef> = visible.iter().copied().filter(|p| c.is_entity_attackable(*p)).collect();
        let b = c.brain_mut();
        b.set_memory(&mem::NEAREST_PLAYERS, players);
        b.set_memory_opt(&mem::NEAREST_VISIBLE_PLAYER, visible.first().copied());
        b.set_memory_opt(&mem::NEAREST_VISIBLE_ATTACKABLE_PLAYER, attackable.first().copied());
        b.set_memory(&mem::NEAREST_VISIBLE_ATTACKABLE_PLAYERS, attackable);
    }
}

/// `HurtBySensor`
pub struct HurtBySensor;

impl Sensor for HurtBySensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![mem::HURT_BY.key(), mem::HURT_BY_ENTITY.key()]
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        let cause = c.last_damage_source();
        // 只看这一次是谁打的：先被打、后来又摔伤的，这一次谁也不是
        let by = cause.and_then(|_| c.last_damage_attacker());
        let b = c.brain_mut();
        b.set_memory_opt(&mem::HURT_BY, cause);
        if let Some(by) = by {
            b.set_memory(&mem::HURT_BY_ENTITY, by);
        }
        if let Some(&by) = c.brain().memory(&mem::HURT_BY_ENTITY)
            && c.entity(by).is_none()
        {
            c.brain_mut().erase_memory(&mem::HURT_BY_ENTITY);
        }
    }
}

/// `NearestItemSensor`：地上最近的、想要的（`wantsToPickUp`）、看得见的。
pub struct NearestItemSensor;

impl Sensor for NearestItemSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![mem::NEAREST_VISIBLE_WANTED_ITEM.key()]
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        let me = c.position();
        let near = c.ground_items(32.0, 16.0).into_iter().filter(|i| c.wants_to_pick_up(&i.stack)).filter(|i| i.pos.distance_squared(me) < 32.0 * 32.0);
        // 眼睛的高度：碰箱 0.25 高的 0.85
        let found = near.into_iter().find(|i| c.sees_point(i.pos + DVec3::Y * 0.2125)).map(|i| i.id);
        c.brain_mut().set_memory_opt(&mem::NEAREST_VISIBLE_WANTED_ITEM, found);
    }
}
