// 照抄原版 26.3 net/minecraft/world/entity/ai/sensing/ 下的 VillagerHostilesSensor.java、SecondaryPoiSensor.java、GolemSensor.java、
// NearestBedSensor.java、VillagerBabiesSensor.java，和 Villager.java 的 SENSOR_TYPES
// 改动：怪物、铁傀儡按种类的名字认，还没做的种类做了以后自己就认得

//! 村民的感应器。

use super::core::{Want, cell, dist2, is_villager, path_to_pois};
use super::{FARMER, Villager};
use modapi::brain::memory::{self as mem, GlobalPos, MemoryKey};
use modapi::brain::{HurtBySensor, NearestItemSensor, NearestLivingEntitySensor, PlayerSensor, Sensor};
use modapi::{EntityRef, GoalCtx, IVec3, Kind, Occupancy, PoiKey, TargetType, reg};
use std::collections::HashMap;

pub fn all() -> Vec<Box<dyn Sensor>> {
    vec![
        Box::new(NearestLivingEntitySensor),
        Box::new(PlayerSensor),
        Box::new(NearestItemSensor),
        Box::new(BedSensor::default()),
        Box::new(HurtBySensor),
        Box::new(HostilesSensor(HOSTILES.iter().filter_map(|(n, d)| Some((kind(n)?, *d))).collect())),
        Box::new(BabiesSensor),
        Box::new(SecondaryPoiSensor),
        Box::new(GolemSensor(kind("iron_golem"))),
    ]
}

fn kind(name: &str) -> Option<Kind> {
    match TargetType::named(&format!("minecraft:{name}")) {
        TargetType::Mob(k) => Some(k),
        _ => None,
    }
}

/// `ACCEPTABLE_DISTANCE_FROM_HOSTILES`
const HOSTILES: [(&str, f64); 11] = [
    ("drowned", 8.0),
    ("evoker", 12.0),
    ("husk", 8.0),
    ("illusioner", 12.0),
    ("pillager", 15.0),
    ("ravager", 12.0),
    ("vex", 8.0),
    ("vindicator", 10.0),
    ("zoglin", 10.0),
    ("zombie", 8.0),
    ("zombie_villager", 8.0),
];

struct HostilesSensor(Vec<(Kind, f64)>);

impl Sensor for HostilesSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![mem::NEAREST_HOSTILE.key(), mem::NEAREST_VISIBLE_LIVING_ENTITIES.key()]
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        let close = |e: EntityRef| c.kind_of(e).and_then(|k| self.0.iter().find(|h| h.0 == k)).is_some_and(|h| dist2(c, e) <= h.1 * h.1);
        let found = c.visible_entities().find_closest(c, close);
        c.brain_mut().set_memory_opt(&mem::NEAREST_HOSTILE, found);
    }
}

struct BabiesSensor;

impl Sensor for BabiesSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![mem::VISIBLE_VILLAGER_BABIES.key()]
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        let baby = |e: EntityRef| is_villager(c, e) && matches!(e, EntityRef::Mob(id) if c.other(id).is_some_and(|m| m.baby()));
        let found = c.visible_entities().find_all(c, baby);
        c.brain_mut().set_memory(&mem::VISIBLE_VILLAGER_BABIES, found);
    }
}

/// 农民的第二工作点是耕地；别的职业都没有。
struct SecondaryPoiSensor;

impl Sensor for SecondaryPoiSensor {
    fn scan_rate(&self) -> i32 {
        40
    }
    fn requires(&self) -> Vec<MemoryKey> {
        vec![mem::SECONDARY_JOB_SITE.key()]
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        let mut sites = Vec::new();
        if c.data::<Villager>().is_some_and(|d| d.profession == FARMER) {
            let center = cell(c);
            for x in -4..=4 {
                for y in -2..=2 {
                    for z in -4..=4 {
                        let p = center + IVec3::new(x, y, z);
                        if reg().block(c.block(p)).name == "farmland" {
                            sites.push(GlobalPos::of(p));
                        }
                    }
                }
            }
        }
        let b = c.brain_mut();
        if sites.is_empty() {
            b.erase_memory(&mem::SECONDARY_JOB_SITE);
        } else {
            b.set_memory(&mem::SECONDARY_JOB_SITE, sites);
        }
    }
}

struct GolemSensor(Option<Kind>);

impl Sensor for GolemSensor {
    fn scan_rate(&self) -> i32 {
        200
    }
    fn requires(&self) -> Vec<MemoryKey> {
        vec![mem::NEAREST_LIVING_ENTITIES.key(), mem::GOLEM_DETECTED_RECENTLY.key()]
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        let near = c.brain().memory(&mem::NEAREST_LIVING_ENTITIES);
        if self.0.is_some() && near.is_some_and(|l| l.iter().any(|e| c.kind_of(*e) == self.0)) {
            c.brain_mut().set_memory_with_expiry(&mem::GOLEM_DETECTED_RECENTLY, true, 599);
        }
    }
}

/// 一批只试几张床，试过的 40 刻以后再试（`batchCache`）。
#[derive(Default)]
pub struct BedBatch {
    tried_until: HashMap<IVec3, i64>,
    pub updated: i64,
}

impl BedBatch {
    /// 48 格里没试过的床，最多 4 张；第二个是数了几张没试过的。
    pub fn next(&mut self, c: &GoalCtx) -> (Vec<(PoiKey, IVec3)>, usize) {
        let keys = Want::Home.keys(c);
        let mut tried = 0;
        let mut l = Vec::new();
        for r in c.poi().in_range(|k| keys.contains(&k), cell(c), 48, Occupancy::Any) {
            if self.tried_until.contains_key(&r.pos) {
                continue;
            }
            tried += 1;
            if tried < 5 {
                self.tried_until.insert(r.pos, self.updated + 40);
                l.push((r.ty, r.pos));
            }
        }
        (l, tried)
    }

    pub fn forget_old(&mut self) {
        self.tried_until.retain(|_, t| *t >= self.updated);
    }
}

#[derive(Default)]
struct BedSensor(BedBatch);

impl Sensor for BedSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![mem::NEAREST_BED.key()]
    }
    fn do_tick(&mut self, c: &mut GoalCtx) {
        if !c.mob().baby() || !c.can_path() {
            return;
        }
        self.0.updated = c.game_time() + c.random_int(20) as i64;
        let (beds, tried) = self.0.next(c);
        if let Some(p) = path_to_pois(c, &beds).filter(|p| p.can_reach()).map(|p| p.target()) {
            if c.poi().type_at(p).is_some() {
                c.brain_mut().set_memory(&mem::NEAREST_BED, p);
            }
        } else if tried < 5 {
            self.0.forget_old();
        }
    }
}
