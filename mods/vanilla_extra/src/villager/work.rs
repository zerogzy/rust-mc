// 照抄原版 26.3 net/minecraft/world/entity/ai/behavior/ 下的 VillagerGoalPackages.java（getWorkPackage）、WorkAtPoi.java、
// WorkAtComposter.java、StrollToPoi.java、StrollToPoiList.java、HarvestFarmland.java、UseBonemeal.java
// 改动：方块的改动这一刻走完才写进世界，堆肥桶几层自己先算好再一次写；给村庄英雄送礼等袭击那个变更

//! 白天干活。

use super::core::{Package, Registered, Slot, ValueAbsent, ValuePresent, at, cell, minimal_look, near_center, update_activity, walk_to_memory};
use super::social::{look_and_interact, show_trades, stroll_around};
use super::{FARMER, me, plantable};
use modapi::brain::memory::{self as mem, PositionTracker, WalkTarget};
use modapi::brain::{Behavior, BoxedBehavior, Conditions, GateBehavior, OneShot, boxed};
use modapi::{AIR, BlockId, EquipmentSlot, GoalCtx, IVec3, Stack, id_of, reg};

/// 离工作方块多近才算在干活。
const REACH: f64 = 1.73;

/// `WorkAtPoi`、`WorkAtComposter`
struct WorkAtPoi {
    farmer: bool,
    last_check: i64,
}

impl Behavior for WorkAtPoi {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::JOB_SITE.key(), ValuePresent), (mem::LOOK_TARGET.key(), Registered)]
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        if c.game_time() - self.last_check < 300 || c.random_int(2) != 0 {
            return false;
        }
        self.last_check = c.game_time();
        self.can_still_use(c, 0)
    }
    fn start(&mut self, c: &mut GoalCtx, now: i64) {
        c.brain_mut().set_memory(&mem::LAST_WORKED_AT_POI, now);
        let site = at(c, &mem::JOB_SITE);
        if let Some(p) = site {
            c.brain_mut().set_memory(&mem::LOOK_TARGET, PositionTracker::block(p));
        }
        let profession = me(c).profession;
        c.make_sound(work_sound(profession));
        if let Some(p) = site.filter(|p| self.farmer && reg().block(c.block(*p)).name == "composter") {
            make_bread(c);
            compost_items(c, p);
        }
        let day = c.clock().div_euclid(24000);
        let d = me(c);
        if d.should_restock(now, day) {
            d.restock(now);
        }
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _: i64) -> bool {
        at(c, &mem::JOB_SITE).is_some_and(|p| near_center(c, p, REACH))
    }
}

/// `VillagerProfession.workSound`
fn work_sound(profession: u8) -> &'static str {
    match profession {
        1 => "minecraft:entity.villager.work_armorer",
        2 => "minecraft:entity.villager.work_butcher",
        3 => "minecraft:entity.villager.work_cartographer",
        4 => "minecraft:entity.villager.work_cleric",
        5 => "minecraft:entity.villager.work_farmer",
        6 => "minecraft:entity.villager.work_fisherman",
        7 => "minecraft:entity.villager.work_fletcher",
        8 => "minecraft:entity.villager.work_leatherworker",
        9 => "minecraft:entity.villager.work_librarian",
        10 => "minecraft:entity.villager.work_mason",
        12 => "minecraft:entity.villager.work_shepherd",
        13 => "minecraft:entity.villager.work_toolsmith",
        14 => "minecraft:entity.villager.work_weaponsmith",
        // 没职业的、傻子没有
        _ => "",
    }
}

/// `makeBread`：面包不多于 36 个时，三份小麦做一个，一次最多三个。
fn make_bread(c: &mut GoalCtx) {
    let inventory = &mut me(c).inventory;
    if inventory.count("bread") > 36 {
        return;
    }
    let n = (inventory.count("wheat") / 3).min(3) as u8;
    let Some(bread) = Stack::named("bread", n).filter(|_| n > 0) else { return };
    let mut left = n * 3;
    // removeItemType：从最后一格往前拿
    for i in (0..8).rev() {
        if let Some(s) = inventory.0[i].as_ref().filter(|s| s.name() == "wheat") {
            let take = left.min(s.count);
            inventory.remove(i, take);
            left -= take;
        }
    }
    let put = inventory.add(bread.clone());
    if let Some(rest) = bread.with(n - put) {
        c.spawn_at_location(rest);
    }
}

/// `compostItems`：每种种子留 10 个，一次最多放 20 个，到 7 层就停。
fn compost_items(c: &mut GoalCtx, p: IVec3) {
    const COMPOSTABLE: [&str; 2] = ["wheat_seeds", "beetroot_seeds"];
    let was: i32 = reg().get(c.block(p), "level").and_then(|l| l.parse().ok()).unwrap_or(0);
    let extract = was == 8;
    let mut level = if extract { 0 } else { was };
    let mut left = 20;
    let mut seen = [0i32; 2];
    'slots: for i in (0..8).rev() {
        if left <= 0 {
            break;
        }
        let Some(s) = me(c).inventory.0[i].as_ref() else { continue };
        let Some(k) = COMPOSTABLE.iter().position(|n| *n == s.name()) else { continue };
        seen[k] += s.count as i32;
        let n = (seen[k] - 10).min(left).min(s.count as i32);
        let item = s.id;
        left -= n.max(0);
        for _ in 0..n {
            if let Some(l) = c.compost(level, item) {
                level = l;
                me(c).inventory.remove(i, 1);
            }
            if level == 7 {
                break 'slots;
            }
        }
    }
    // spawnComposterFillEffects：没放东西也响一声
    c.set_composter(p, extract, level, true);
}

/// `StrollToPoi.create`
fn stroll_to(slot: Slot, speed: f32, close_enough: i32, max: f64) -> BoxedBehavior {
    let mut next = 0;
    OneShot::new(vec![(mem::WALK_TARGET.key(), Registered), (slot.key(), ValuePresent)], move |c, now| {
        let Some(p) = at(c, slot).filter(|p| near_center(c, *p, max)) else { return false };
        if now > next {
            c.brain_mut().set_memory(&mem::WALK_TARGET, WalkTarget::block(p, speed, close_enough));
            next = now + 80;
        }
        true
    })
    .boxed()
}

/// `StrollToPoiList.create(SECONDARY_JOB_SITE, speed, close, max, JOB_SITE)`
fn stroll_to_farmland(speed: f32, close_enough: i32, max: f64) -> BoxedBehavior {
    let mut next = 0;
    let conditions = vec![(mem::WALK_TARGET.key(), Registered), (mem::SECONDARY_JOB_SITE.key(), ValuePresent), (mem::JOB_SITE.key(), ValuePresent)];
    OneShot::new(conditions, move |c, now| {
        let sites = c.brain().memory(&mem::SECONDARY_JOB_SITE).cloned().unwrap_or_default();
        if sites.is_empty() {
            return false;
        }
        let p = sites[c.random_int(sites.len() as i32) as usize].pos();
        if !at(c, &mem::JOB_SITE).is_some_and(|p| near_center(c, p, max)) {
            return false;
        }
        if now > next {
            c.brain_mut().set_memory(&mem::WALK_TARGET, WalkTarget::block(p, speed, close_enough));
            next = now + 100;
        }
        true
    })
    .boxed()
}

fn walk_and_look_at(c: &mut GoalCtx, p: IVec3) {
    super::core::walk_and_look(c, PositionTracker::block(p), 0.5, 1);
}

fn around() -> impl Iterator<Item = IVec3> {
    (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| IVec3::new(x, y, z))))
}

/// `HarvestFarmland`
#[derive(Default)]
struct HarvestFarmland {
    target: Option<IVec3>,
    next_start: i64,
    worked: i32,
    valid: Vec<IVec3>,
}

impl HarvestFarmland {
    fn on_farmland(c: &GoalCtx, p: IVec3) -> bool {
        reg().block(c.block(p - IVec3::Y)).name == "farmland"
    }

    fn pick(&self, c: &mut GoalCtx) -> Option<IVec3> {
        (!self.valid.is_empty()).then(|| self.valid[c.random_int(self.valid.len() as i32) as usize])
    }
}

/// 种子种下去是什么。
fn crop_of(s: &Stack) -> Option<BlockId> {
    let name = match s.name() {
        "wheat_seeds" => "wheat",
        "potato" => "potatoes",
        "carrot" => "carrots",
        "beetroot_seeds" => "beetroots",
        "torchflower_seeds" => "torchflower_crop",
        "pitcher_pod" => "pitcher_crop",
        n => n,
    };
    id_of(name).filter(|id| *id < modapi::ITEM_BASE)
}

impl Behavior for HarvestFarmland {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::LOOK_TARGET.key(), ValueAbsent), (mem::WALK_TARGET.key(), ValueAbsent), (mem::SECONDARY_JOB_SITE.key(), ValuePresent)]
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        if !c.mob_griefing() || me(c).profession != FARMER {
            return false;
        }
        let here = cell(c);
        let valid = |p: &IVec3| c.crop_ripe(*p) == Some(true) || c.block(*p) == AIR && Self::on_farmland(c, *p);
        self.valid = around().map(|d| here + d).filter(valid).collect();
        self.target = self.pick(c);
        self.target.is_some()
    }
    fn can_still_use(&mut self, _: &mut GoalCtx, _: i64) -> bool {
        self.worked < 200
    }
    fn start(&mut self, c: &mut GoalCtx, now: i64) {
        if let Some(p) = self.target.filter(|_| now > self.next_start) {
            walk_and_look_at(c, p);
        }
    }
    fn tick(&mut self, c: &mut GoalCtx, now: i64) {
        if self.target.is_some_and(|p| !near_center(c, p, 1.0)) {
            return;
        }
        if let Some(p) = self.target.filter(|_| now > self.next_start) {
            let ripe = c.crop_ripe(p);
            if ripe == Some(true) {
                c.break_block(p);
            }
            if c.block(p) == AIR && Self::on_farmland(c, p) {
                let inventory = &me(c).inventory.0;
                let seed = inventory.iter().enumerate().find_map(|(i, s)| Some((i, crop_of(s.as_ref().filter(|s| plantable(s))?)?)));
                if let Some((i, crop)) = seed {
                    c.set_block(p, crop);
                    c.play_sound_at(p.as_dvec3(), "minecraft:item.crop.plant", 1.0, 1.0);
                    me(c).inventory.remove(i, 1);
                }
            }
            if ripe == Some(false) {
                self.valid.retain(|q| *q != p);
                self.target = self.pick(c);
                if let Some(q) = self.target {
                    self.next_start = now + 20;
                    walk_and_look_at(c, q);
                }
            }
        }
        self.worked += 1;
    }
    fn stop(&mut self, c: &mut GoalCtx, now: i64) {
        c.brain_mut().erase_memory(&mem::LOOK_TARGET);
        c.brain_mut().erase_memory(&mem::WALK_TARGET);
        self.worked = 0;
        self.next_start = now + 40;
    }
}

/// `UseBonemeal`
#[derive(Default)]
struct UseBonemeal {
    next_cycle: i64,
    last_session: i64,
    worked: i32,
    crop: Option<IVec3>,
    /// 上一刻催过一棵。
    grown: bool,
}

impl UseBonemeal {
    fn pick(c: &mut GoalCtx) -> Option<IVec3> {
        let here = cell(c);
        let (mut found, mut n) = (None, 0);
        for d in around() {
            if c.crop_ripe(here + d) == Some(false) {
                n += 1;
                if c.random_int(n) == 0 {
                    found = Some(here + d);
                }
            }
        }
        found
    }

    fn aim(&self, c: &mut GoalCtx) {
        if let Some(p) = self.crop {
            walk_and_look_at(c, p);
        }
    }
}

impl Behavior for UseBonemeal {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::LOOK_TARGET.key(), ValueAbsent), (mem::WALK_TARGET.key(), ValueAbsent)]
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        let age = c.tick_count() as i64;
        if age % 10 != 0 || self.last_session != 0 && self.last_session + 160 > age || me(c).inventory.count("bone_meal") <= 0 {
            return false;
        }
        self.crop = Self::pick(c);
        self.crop.is_some()
    }
    fn can_still_use(&mut self, _: &mut GoalCtx, _: i64) -> bool {
        self.worked < 80 && self.crop.is_some()
    }
    fn start(&mut self, c: &mut GoalCtx, now: i64) {
        self.aim(c);
        c.mob_mut().set_item_slot(EquipmentSlot::MainHand, Stack::named("bone_meal", 1));
        (self.next_cycle, self.worked) = (now, 0);
    }
    fn tick(&mut self, c: &mut GoalCtx, now: i64) {
        // 催的那一下这一刻走完才写进世界，下一刻再挑
        if std::mem::take(&mut self.grown) {
            self.crop = Self::pick(c);
            self.aim(c);
        }
        let Some(p) = self.crop.filter(|p| now >= self.next_cycle && near_center(c, *p, 1.0)) else { return };
        let slot = me(c).inventory.0.iter().position(|s| s.as_ref().is_some_and(|s| s.name() == "bone_meal"));
        if let Some(i) = slot.filter(|_| c.crop_ripe(p) == Some(false)) {
            me(c).inventory.remove(i, 1);
            c.grow_crop(p);
            (self.next_cycle, self.grown) = (now + 40, true);
        }
        self.worked += 1;
    }
    fn stop(&mut self, c: &mut GoalCtx, _: i64) {
        c.mob_mut().set_item_slot(EquipmentSlot::MainHand, None);
        self.last_session = c.tick_count() as i64;
    }
}

/// `getWorkPackage`
pub fn work_package(profession: u8, speed: f32) -> Package {
    let farmer = profession == FARMER;
    let work = vec![
        (boxed(WorkAtPoi { farmer, last_check: 0 }), 7),
        (stroll_around(&mem::JOB_SITE, 0.4, 4.0).boxed(), 2),
        (stroll_to(&mem::JOB_SITE, 0.4, 1, 10.0), 5),
        (stroll_to_farmland(speed, 1, 6.0), 5),
        (boxed(HarvestFarmland::default()), if farmer { 2 } else { 5 }),
        (boxed(UseBonemeal::default()), if farmer { 4 } else { 7 }),
    ];
    vec![
        minimal_look(),
        (5, GateBehavior::run_one(Vec::new(), work)),
        (10, show_trades()),
        (10, look_and_interact()),
        (2, walk_to_memory(&mem::JOB_SITE, speed, 9, 100, 1200).boxed()),
        (99, update_activity()),
    ]
}
