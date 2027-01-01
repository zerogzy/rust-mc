// 照抄原版 26.3 net/minecraft/world/entity/ai/behavior/ 下的 VillagerGoalPackages.java（getPlayPackage、getMeetPackage、getIdlePackage）、
// InteractWith.java、VillageBoundRandomStroll.java、SetWalkTargetFromLookTarget.java、StrollAroundPoi.java、SocializeAtBell.java、
// TradeWithVillager.java、VillagerMakeLove.java、JumpOnBed.java、PlayTagWithOtherKids.java、SetLookAndInteract.java、ShowTradesToPlayer.java，
// 和 net/minecraft/world/entity/npc/villager/Villager.java 的 gossip、getBreedOffspring
// 改动：给村庄英雄送礼等袭击那个变更

//! 闲逛、聚会、聊天、生孩子、小孩玩。

use super::core::{
    Package, Registered, ValueAbsent, ValuePresent, Want, Who, at, bottom_center, cell, dist2, full_look, near_center, update_activity, valid_villager, validate_nearby_poi, villager, walk_to_each_other,
    walk_to_memory, walk_to_point,
};
use super::{FARMER, GOSSIP_COOLDOWN, MAX_GOSSIP_TOPICS, NONE, Villager, can_breed, me, nutrition, requested, type_at};
use modapi::brain::memory::{self as mem, GlobalPos, MemoryModuleType, PositionTracker, WalkTarget};
use modapi::brain::{Behavior, BoxedBehavior, Conditions, DoNothing, GateBehavior, MoveToTargetSink, OneShot, OrderPolicy, RunningPolicy, boxed, trigger_one_shuffled};
use modapi::{EntityRef, EquipmentSlot, GoalCtx, IVec3, Stack, reg};

// ---------------- 走 ----------------

/// `VillageBoundRandomStroll.create`：在村里随便走，在村外往村里走。
pub fn village_bound_stroll(speed: f32, xz: i32, y: i32) -> OneShot {
    OneShot::new(vec![(mem::WALK_TARGET.key(), ValueAbsent)], move |c, _| {
        let here = cell(c);
        let to = if c.poi().is_village(here) { None } else { closest_section(c, here) };
        let p = match to {
            Some(s) => c.random_pos_towards(xz, y, bottom_center(s * 16 + 8)),
            None => c.land_random_pos(xz, y),
        };
        if let Some(p) = p {
            walk_to_point(c, p, speed, 0);
        }
        true
    })
}

/// `BehaviorUtils.findSectionClosestToVillage(level, section, 2)`；没有更近的是 None。
pub fn closest_section(c: &GoalCtx, here: IVec3) -> Option<IVec3> {
    let s = here.div_euclid(IVec3::splat(16));
    let from = c.poi().section_level(s);
    let near = (-2..=2).flat_map(|z| (-2..=2).flat_map(move |y| (-2..=2).map(move |x| s + IVec3::new(x, y, z))));
    near.map(|q| (c.poi().section_level(q), q)).filter(|q| q.0 < from).min_by_key(|q| q.0).map(|q| q.1)
}

/// `SetWalkTargetFromLookTarget.create(speed, close)`
fn walk_to_look_target(speed_modifier: f32, close_enough_dist: i32) -> BoxedBehavior {
    OneShot::new(vec![(mem::WALK_TARGET.key(), ValueAbsent), (mem::LOOK_TARGET.key(), ValuePresent)], move |c, _| {
        let Some(target) = c.brain().memory(&mem::LOOK_TARGET).copied() else { return false };
        c.brain_mut().set_memory(&mem::WALK_TARGET, WalkTarget { target, speed_modifier, close_enough_dist });
        true
    })
    .boxed()
}

/// `StrollAroundPoi.create`
pub fn stroll_around(slot: super::core::Slot, speed: f32, max: f64) -> OneShot {
    let mut next = 0;
    OneShot::new(vec![(mem::WALK_TARGET.key(), Registered), (slot.key(), ValuePresent)], move |c, now| {
        if !at(c, slot).is_some_and(|p| near_center(c, p, max)) {
            return false;
        }
        if now > next {
            let to = c.land_random_pos(8, 6).map(|p| WalkTarget { target: PositionTracker::point(p), speed_modifier: speed, close_enough_dist: 1 });
            c.brain_mut().set_memory_opt(&mem::WALK_TARGET, to);
            next = now + 180;
        }
        true
    })
}

// ---------------- 和谁打交道 ----------------

/// `InteractWith.of(type, 8, self, target, memory, speed, 2)`
fn interact_with(who: Who, only_breeding: bool, slot: &'static MemoryModuleType<EntityRef>, speed: f32) -> BoxedBehavior {
    let conditions = vec![
        (slot.key(), Registered),
        (mem::LOOK_TARGET.key(), Registered),
        (mem::WALK_TARGET.key(), ValueAbsent),
        (mem::NEAREST_VISIBLE_LIVING_ENTITIES.key(), ValuePresent),
    ];
    OneShot::new(conditions, move |c, _| {
        let fits = |c: &GoalCtx, e: EntityRef| who.is(c, e) && (!only_breeding || matches!(e, EntityRef::Mob(id) if c.other(id).is_some_and(can_breed)));
        let seen = c.visible_entities();
        if only_breeding && !can_breed(c.mob()) || seen.find_closest(c, |e| fits(c, e)).is_none() {
            return false;
        }
        if let Some(e) = seen.find_closest(c, |e| dist2(c, e) <= 64.0 && fits(c, e)) {
            let b = c.brain_mut();
            b.set_memory(slot, e);
            b.set_memory(&mem::LOOK_TARGET, PositionTracker::entity(e, true));
            b.set_memory(&mem::WALK_TARGET, WalkTarget::entity(e, speed, 2));
        }
        true
    })
    .boxed()
}

/// `SocializeAtBell`
fn socialize_at_bell() -> OneShot {
    let conditions = vec![
        (mem::WALK_TARGET.key(), Registered),
        (mem::LOOK_TARGET.key(), Registered),
        (mem::MEETING_POINT.key(), ValuePresent),
        (mem::NEAREST_VISIBLE_LIVING_ENTITIES.key(), ValuePresent),
        (mem::INTERACTION_TARGET.key(), ValueAbsent),
    ];
    OneShot::new(conditions, |c, _| {
        if c.random_int(100) != 0 || !at(c, &mem::MEETING_POINT).is_some_and(|p| near_center(c, p, 4.0)) {
            return false;
        }
        let seen = c.visible_entities();
        if seen.find_closest(c, |e| Who::Villager.is(c, e)).is_none() {
            return false;
        }
        if let Some(e) = seen.find_closest(c, |e| Who::Villager.is(c, e) && dist2(c, e) <= 32.0) {
            let b = c.brain_mut();
            b.set_memory(&mem::INTERACTION_TARGET, e);
            b.set_memory(&mem::LOOK_TARGET, PositionTracker::entity(e, true));
            b.set_memory(&mem::WALK_TARGET, WalkTarget::entity(e, 0.3, 1));
        }
        true
    })
}

/// `SetLookAndInteract.create(PLAYER, 4)`
pub fn look_and_interact() -> BoxedBehavior {
    let conditions = vec![(mem::LOOK_TARGET.key(), Registered), (mem::INTERACTION_TARGET.key(), ValueAbsent), (mem::NEAREST_VISIBLE_LIVING_ENTITIES.key(), ValuePresent)];
    OneShot::new(conditions, |c, _| {
        let Some(e) = c.visible_entities().find_closest(c, |e| e.is_player() && dist2(c, e) <= 16.0) else { return false };
        c.brain_mut().set_memory(&mem::INTERACTION_TARGET, e);
        c.brain_mut().set_memory(&mem::LOOK_TARGET, PositionTracker::entity(e, true));
        true
    })
    .boxed()
}

/// `ShowTradesToPlayer`：玩家拿着能换东西的，把能换到的举起来给他看。
#[derive(Default)]
struct ShowTrades {
    /// 上次看到玩家拿着什么；None 是还没看过。
    held: Option<Option<&'static str>>,
    items: Vec<Stack>,
    cycle: i32,
    index: usize,
    look_time: i32,
}

pub fn show_trades() -> BoxedBehavior {
    boxed(ShowTrades::default())
}

impl ShowTrades {
    fn look(c: &mut GoalCtx) -> Option<EntityRef> {
        let e = *c.brain().memory(&mem::INTERACTION_TARGET)?;
        c.brain_mut().set_memory(&mem::LOOK_TARGET, PositionTracker::entity(e, true));
        Some(e)
    }

    fn clear(c: &mut GoalCtx) {
        c.mob_mut().set_item_slot(EquipmentSlot::MainHand, None);
        c.mob_mut().set_drop_chance(EquipmentSlot::MainHand, 0.085);
    }

    fn show(c: &mut GoalCtx, s: Stack) {
        c.mob_mut().set_item_slot(EquipmentSlot::MainHand, Some(s));
        c.mob_mut().set_drop_chance(EquipmentSlot::MainHand, 0.0);
    }

    fn find_items(&mut self, c: &mut GoalCtx, player: EntityRef) {
        let held = c.player_held(player);
        if self.held == Some(held) {
            return;
        }
        self.held = Some(held);
        self.items.clear();
        let Some(held) = held else { return };
        let offers = c.data::<Villager>().and_then(|d| d.offers.as_ref());
        let costs = |o: &modapi::trading::MerchantOffer| o.cost_a().name() == held || o.cost_b.as_ref().is_some_and(|b| b.stack.name() == held);
        self.items = offers.into_iter().flat_map(|o| &o.0).filter(|o| !o.is_out_of_stock() && costs(o)).map(|o| o.result.clone()).collect();
        if let Some(s) = self.items.first() {
            self.look_time = 900;
            Self::show(c, s.clone());
        }
    }
}

impl Behavior for ShowTrades {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::INTERACTION_TARGET.key(), ValuePresent)]
    }
    fn duration(&self) -> (i32, i32) {
        (400, 1600)
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        c.brain().memory(&mem::INTERACTION_TARGET).is_some_and(|e| e.is_player() && dist2(c, *e) <= 17.0) && c.mob().alive() && !c.mob().baby()
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _: i64) -> bool {
        self.check_extra_start_conditions(c) && self.look_time > 0
    }
    fn start(&mut self, c: &mut GoalCtx, _: i64) {
        Self::look(c);
        (self.cycle, self.index, self.look_time) = (0, 0, 40);
    }
    fn tick(&mut self, c: &mut GoalCtx, _: i64) {
        let Some(player) = Self::look(c) else { return };
        self.find_items(c, player);
        if self.items.is_empty() {
            Self::clear(c);
            self.look_time = self.look_time.min(40);
        } else if self.items.len() >= 2 {
            self.cycle += 1;
            if self.cycle >= 40 {
                self.cycle = 0;
                self.index = (self.index + 1) % self.items.len();
                Self::show(c, self.items[self.index].clone());
            }
        }
        self.look_time -= 1;
    }
    fn stop(&mut self, c: &mut GoalCtx, _: i64) {
        c.brain_mut().erase_memory(&mem::INTERACTION_TARGET);
        Self::clear(c);
        self.held = None;
    }
}

// ---------------- 聊天、分东西 ----------------

/// `Villager.gossip`：两边都有一分钟没聊过才聊。
fn gossip(c: &mut GoalCtx, other: u32, now: i64) {
    let idle = |d: &Villager| now < d.last_gossip || now >= d.last_gossip + GOSSIP_COOLDOWN;
    let Some(theirs) = c.other(other).and_then(|o| o.data::<Villager>()).filter(|d| idle(d)).map(|d| d.gossips.clone()) else { return };
    if !idle(me(c)) {
        return;
    }
    let mut mine = std::mem::take(&mut me(c).gossips);
    let heard = mine.transfer_from(&theirs, MAX_GOSSIP_TOPICS, &mut |n| c.random_int(n));
    let d = me(c);
    (d.gossips, d.last_gossip) = (mine, now);
    if heard > 0 {
        d.update_prices_for_trader();
    }
    if let Some(d) = c.other_mut(other).and_then(|o| o.data_mut::<Villager>()) {
        d.last_gossip = now;
    }
    crate::iron_golem::spawn_golem_if_needed(c, now, 5);
}

/// `TradeWithVillager`
struct TradeWithVillager;

fn throw_half_stack(c: &mut GoalCtx, to: EntityRef, pick: impl Fn(&Stack) -> bool) {
    let Some(to) = c.entity(to).map(|v| v.pos) else { return };
    let inventory = &mut me(c).inventory;
    let half = |s: &Stack| match s.count {
        n if n > s.max() / 2 => n / 2,
        n if n > 24 => n - 24,
        _ => 0,
    };
    let Some((i, s, n)) = inventory.0.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s, half(s)))).find(|(_, s, n)| *n > 0 && pick(s)) else { return };
    let thrown = s.with(n);
    inventory.remove(i, n);
    if let Some(s) = thrown {
        c.throw_item_to(s, to);
    }
}

impl Behavior for TradeWithVillager {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::INTERACTION_TARGET.key(), ValuePresent), (mem::NEAREST_VISIBLE_LIVING_ENTITIES.key(), ValuePresent)]
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        valid_villager(c, &mem::INTERACTION_TARGET).is_some()
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _: i64) -> bool {
        self.check_extra_start_conditions(c)
    }
    fn start(&mut self, c: &mut GoalCtx, _: i64) {
        if let Some(e) = valid_villager(c, &mem::INTERACTION_TARGET) {
            walk_to_each_other(c, e, 0.5, 2);
        }
    }
    fn tick(&mut self, c: &mut GoalCtx, now: i64) {
        let Some(e) = valid_villager(c, &mem::INTERACTION_TARGET).filter(|e| dist2(c, *e) <= 5.0) else { return };
        let EntityRef::Mob(id) = e else { return };
        walk_to_each_other(c, e, 0.5, 2);
        gossip(c, id, now);
        let Some((hungry, theirs)) = villager(c, e).map(|d| (d.wants_more_food(), d.profession)) else { return };
        let mine = me(c).profession;
        if me(c).has_excess_food() && (mine == FARMER || hungry) {
            throw_half_stack(c, e, |s| nutrition(s) > 0);
        }
        if mine == FARMER && me(c).inventory.count("wheat") > 32 {
            throw_half_stack(c, e, |s| s.name() == "wheat");
        }
        // figureOutWhatIAmWillingToTrade：对方要、自己不要的
        throw_half_stack(c, e, |s| requested(theirs, s) && !requested(mine, s));
    }
    fn stop(&mut self, c: &mut GoalCtx, _: i64) {
        c.brain_mut().erase_memory(&mem::INTERACTION_TARGET);
    }
}

// ---------------- 生孩子 ----------------

/// `VillagerMakeLove`
#[derive(Default)]
struct MakeLove {
    birth: i64,
}

impl MakeLove {
    fn partner(c: &GoalCtx) -> Option<u32> {
        let EntityRef::Mob(id) = valid_villager(c, &mem::BREED_TARGET)? else { return None };
        (can_breed(c.mob()) && c.other(id).is_some_and(can_breed)).then_some(id)
    }

    fn both(c: &mut GoalCtx, other: u32, particle: &'static str) {
        c.as_other(other, |o| o.particles_around(particle));
        c.particles_around(particle);
    }

    fn give_birth(c: &mut GoalCtx, other: u32) {
        // takeVacantBed
        let keys = Want::Home.keys(c);
        let here = cell(c);
        let free = c.poi().in_range(|k| keys.contains(&k), here, 48, modapi::Occupancy::HasSpace).map(|r| (r.ty, r.pos)).collect::<Vec<_>>();
        let mut reachable = |b: &(modapi::PoiKey, IVec3)| {
            let range = c.poi().types().and_then(|t| t.get(b.0)).map_or(1, |t| t.valid_range);
            c.create_path(b.1, range as i32).is_some_and(|p| p.can_reach())
        };
        let bed = free.into_iter().find(|b| reachable(b)).map(|b| b.1);
        let Some(bed) = bed.and_then(|bed| c.poi_mut().take(|k| keys.contains(&k), |_, p| p == bed, bed, 1)) else {
            Self::both(c, other, "minecraft:angry_villager");
            return;
        };
        let ty = match c.random_int(4) {
            0 | 1 => type_at(c, here),
            2 => me(c).ty,
            _ => match villager(c, EntityRef::Mob(other)).map(|d| d.ty) {
                Some(ty) => ty,
                None => me(c).ty,
            },
        };
        c.set_age(BREEDING_AGE);
        if let Some(o) = c.other_mut(other) {
            o.age = BREEDING_AGE;
        }
        let child = c.spawn_offspring(|m| {
            m.yaw = 0.0;
            if let Some(d) = m.data_mut::<Villager>() {
                (d.ty, d.profession, d.finalized) = (ty, NONE, true);
            }
        });
        c.as_other(child, |o| {
            o.brain_mut().set_memory(&mem::HOME, GlobalPos::of(bed));
            o.particles_around("minecraft:heart");
        });
    }
}

/// 生完多久不能再生。
const BREEDING_AGE: i32 = 6000;

impl Behavior for MakeLove {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::BREED_TARGET.key(), ValuePresent), (mem::NEAREST_VISIBLE_LIVING_ENTITIES.key(), ValuePresent)]
    }
    fn duration(&self) -> (i32, i32) {
        (350, 350)
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        Self::partner(c).is_some()
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, now: i64) -> bool {
        now <= self.birth && Self::partner(c).is_some()
    }
    fn start(&mut self, c: &mut GoalCtx, now: i64) {
        if let Some(id) = Self::partner(c) {
            walk_to_each_other(c, EntityRef::Mob(id), 0.5, 2);
        }
        self.birth = now + 275 + c.random_int(50) as i64;
    }
    fn tick(&mut self, c: &mut GoalCtx, now: i64) {
        let Some(id) = Self::partner(c).filter(|id| dist2(c, EntityRef::Mob(*id)) <= 5.0) else { return };
        walk_to_each_other(c, EntityRef::Mob(id), 0.5, 2);
        if now >= self.birth {
            me(c).eat_and_digest();
            if let Some(d) = c.other_mut(id).and_then(|o| o.data_mut::<Villager>()) {
                d.eat_and_digest();
            }
            Self::give_birth(c, id);
        } else if c.random_int(35) == 0 {
            Self::both(c, id, "minecraft:heart");
        }
    }
    fn stop(&mut self, c: &mut GoalCtx, _: i64) {
        c.brain_mut().erase_memory(&mem::BREED_TARGET);
    }
}

// ---------------- 小孩 ----------------

/// `JumpOnBed`
struct JumpOnBed {
    speed: f32,
    bed: Option<IVec3>,
    time_left: i32,
    jumps_left: i32,
    cooldown: i32,
}

impl JumpOnBed {
    fn boxed(speed: f32) -> BoxedBehavior {
        boxed(Self { speed, bed: None, time_left: 0, jumps_left: 0, cooldown: 0 })
    }

    fn jumpable(c: &GoalCtx, p: IVec3) -> bool {
        reg().tag(c.block(p), "villager_babies_can_jump_on_bed")
    }

    fn on_or_over(c: &GoalCtx) -> bool {
        let here = cell(c);
        Self::jumpable(c, here) || Self::jumpable(c, here - IVec3::Y)
    }
}

impl Behavior for JumpOnBed {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::NEAREST_BED.key(), ValuePresent), (mem::WALK_TARGET.key(), ValueAbsent)]
    }
    fn can_time_out(&self) -> bool {
        false
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        c.mob().baby()
    }
    fn start(&mut self, c: &mut GoalCtx, _: i64) {
        self.bed = c.brain().memory(&mem::NEAREST_BED).copied();
        let Some(bed) = self.bed else { return };
        (self.time_left, self.jumps_left, self.cooldown) = (100, 3 + c.random_int(4), 0);
        c.brain_mut().set_memory(&mem::WALK_TARGET, WalkTarget::block(bed, self.speed, 0));
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _: i64) -> bool {
        let on = Self::on_or_over(c);
        c.mob().baby() && self.bed.is_some_and(|b| Self::jumpable(c, b)) && if on { self.jumps_left > 0 } else { self.time_left > 0 }
    }
    fn tick(&mut self, c: &mut GoalCtx, _: i64) {
        if !Self::on_or_over(c) {
            self.time_left -= 1;
        } else if self.cooldown > 0 {
            self.cooldown -= 1;
        } else if Self::jumpable(c, cell(c)) {
            c.jump();
            self.jumps_left -= 1;
            self.cooldown = 5;
        }
    }
    fn stop(&mut self, _: &mut GoalCtx, _: i64) {
        (self.bed, self.time_left, self.jumps_left, self.cooldown) = (None, 0, 0, 0);
    }
}

/// `PlayTagWithOtherKids`：有人追就跑，没人追就去追别人。
fn play_tag() -> OneShot {
    let conditions = vec![
        (mem::VISIBLE_VILLAGER_BABIES.key(), ValuePresent),
        (mem::WALK_TARGET.key(), ValueAbsent),
        (mem::LOOK_TARGET.key(), Registered),
        (mem::INTERACTION_TARGET.key(), Registered),
    ];
    OneShot::new(conditions, |c, _| {
        if c.random_int(10) != 0 {
            return false;
        }
        let friends = c.brain().memory(&mem::VISIBLE_VILLAGER_BABIES).cloned().unwrap_or_default();
        let chasing: Vec<EntityRef> = friends.iter().filter_map(|f| c.brain_of(*f)?.memory(&mem::INTERACTION_TARGET).copied()).collect();
        if chasing.contains(&EntityRef::Mob(c.mob().id)) {
            for _ in 0..10 {
                if let Some(p) = c.land_random_pos(20, 8)
                    && c.poi().is_village(p.floor().as_ivec3())
                {
                    walk_to_point(c, p, 0.6, 0);
                    break;
                }
            }
            return true;
        }
        // 追的人最少的、不超过 5 个人追的
        let chasers = |e: &EntityRef| chasing.iter().filter(|x| *x == e).count();
        let chased = chasing.iter().filter(|e| chasers(e) <= 5).min_by_key(|e| chasers(e)).or(friends.first()).copied();
        if let Some(e) = chased {
            let b = c.brain_mut();
            b.set_memory(&mem::INTERACTION_TARGET, e);
            b.set_memory(&mem::LOOK_TARGET, PositionTracker::entity(e, true));
            b.set_memory(&mem::WALK_TARGET, WalkTarget::entity(e, 0.6, 1));
        }
        true
    })
}

// ---------------- 三种活动 ----------------

/// 里面只有一个行为的 `GateBehavior`，停下时清掉 `slot`。
fn gate(slot: &'static MemoryModuleType<EntityRef>, b: BoxedBehavior) -> BoxedBehavior {
    GateBehavior::boxed(Vec::new(), vec![slot.key()], OrderPolicy::Ordered, RunningPolicy::RunOne, vec![(b, 1)])
}

/// `getPlayPackage`
pub fn play_package(speed: f32) -> Package {
    let alone = vec![
        (interact_with(Who::Villager, false, &mem::INTERACTION_TARGET, speed), 2),
        (interact_with(Who::Cat, false, &mem::INTERACTION_TARGET, speed), 1),
        (village_bound_stroll(speed, 10, 7).boxed(), 1),
        (walk_to_look_target(speed, 2), 1),
        (JumpOnBed::boxed(speed), 2),
        (DoNothing::boxed(20, 40), 2),
    ];
    vec![
        (0, boxed(MoveToTargetSink::with_timeout(80, 120))),
        full_look(),
        (5, play_tag().boxed()),
        (5, GateBehavior::run_one(vec![(mem::VISIBLE_VILLAGER_BABIES.key(), ValueAbsent)], alone)),
        (99, update_activity()),
    ]
}

/// `getMeetPackage`
pub fn meet_package(speed: f32) -> Package {
    vec![
        (2, trigger_one_shuffled(vec![(stroll_around(&mem::MEETING_POINT, 0.4, 40.0), 2), (socialize_at_bell(), 2)]).boxed()),
        (10, show_trades()),
        (10, look_and_interact()),
        (2, walk_to_memory(&mem::MEETING_POINT, speed, 6, 100, 200).boxed()),
        (3, validate_nearby_poi(Want::Meeting, &mem::MEETING_POINT).boxed()),
        (3, gate(&mem::INTERACTION_TARGET, boxed(TradeWithVillager))),
        full_look(),
        (99, update_activity()),
    ]
}

/// `getIdlePackage`
pub fn idle_package(speed: f32) -> Package {
    let idle = vec![
        (interact_with(Who::Villager, false, &mem::INTERACTION_TARGET, speed), 2),
        (interact_with(Who::Villager, true, &mem::BREED_TARGET, speed), 1),
        (interact_with(Who::Cat, false, &mem::INTERACTION_TARGET, speed), 1),
        (village_bound_stroll(speed, 10, 7).boxed(), 1),
        (walk_to_look_target(speed, 2), 1),
        (JumpOnBed::boxed(speed), 1),
        (DoNothing::boxed(30, 60), 1),
    ];
    vec![
        (2, GateBehavior::run_one(Vec::new(), idle)),
        (3, look_and_interact()),
        (3, show_trades()),
        (3, gate(&mem::INTERACTION_TARGET, boxed(TradeWithVillager))),
        (3, gate(&mem::BREED_TARGET, boxed(MakeLove::default()))),
        full_look(),
        (99, update_activity()),
    ]
}
