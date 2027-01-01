// 照抄原版 26.3 net/minecraft/world/entity/ai/behavior/ 下的 VillagerGoalPackages.java（getCorePackage、两种 LookBehavior）、AcquirePoi.java、
// AssignProfessionFromJobSite.java、ResetProfession.java、YieldJobSite.java、ValidateNearbyPoi.java、PoiCompetitorScan.java、
// GoToPotentialJobSite.java、WakeUp.java、ReactToBell.java、LookAndFollowTradingPlayerSink.java、GoToWantedItem.java、
// SetEntityLookTarget.java、SetWalkTargetFromBlockMemory.java、UpdateActivityFromSchedule.java、BehaviorUtils.java，
// 和 net/minecraft/world/entity/npc/villager/Villager.java 的 releasePoi
// 改动：`Swim` 不登记（往上浮是引擎走路时固定做的）；`SetRaidStatus` 等袭击做了再加；这一刻找路的份额用完时等下一刻

//! 不管在干什么都有的行为，和别的活动共用的几个。

use super::{NONE, Villager, me};
use crate::zombie_villager::PROFESSIONS;
use modapi::brain::memory::{self as mem, GlobalPos, MemoryModuleType, PositionTracker, WalkTarget};
use modapi::brain::{Activity, Behavior, BoxedBehavior, Conditions, DoNothing, GateBehavior, LookAtTargetSink, MemoryStatus, MoveToTargetSink, NavPath, OneShot, boxed, interact_with_door};
use modapi::{DVec3, EntityRef, GoalCtx, IVec3, Kind, MobCategory, Occupancy, PoiKey, TargetType, reg};
use std::collections::HashMap;
use std::sync::OnceLock;

pub type Package = Vec<(i32, BoxedBehavior)>;
pub type Slot = &'static MemoryModuleType<GlobalPos>;

pub use MemoryStatus::{Registered, ValueAbsent, ValuePresent};

// ---------------- 小工具 ----------------

/// `blockPosition()`
pub fn cell(c: &GoalCtx) -> IVec3 {
    c.position().floor().as_ivec3()
}

/// `pos.closerToCenterThan(body.position(), d)`
pub fn near_center(c: &GoalCtx, p: IVec3, d: f64) -> bool {
    (p.as_dvec3() + 0.5).distance_squared(c.position()) < d * d
}

/// `Vec3.atBottomCenterOf`
pub fn bottom_center(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

/// `distManhattan`
pub fn manhattan(a: IVec3, b: IVec3) -> i32 {
    (a - b).abs().element_sum()
}

/// `body.distanceToSqr(entity)`；不在世界里的算无限远。
pub fn dist2(c: &GoalCtx, e: EntityRef) -> f64 {
    c.entity(e).map_or(f64::INFINITY, |v| v.pos.distance_squared(c.position()))
}

/// 村民的种类就是自己的种类。
pub fn is_villager(c: &GoalCtx, e: EntityRef) -> bool {
    c.kind_of(e) == Some(c.mob().kind)
}

pub fn villager<'a>(c: &'a GoalCtx, e: EntityRef) -> Option<&'a Villager> {
    match e {
        EntityRef::Mob(id) => c.other(id)?.data::<Villager>(),
        EntityRef::Human(_) => None,
    }
}

/// 从存着的位置取格子。
pub fn at(c: &GoalCtx, slot: Slot) -> Option<IVec3> {
    c.brain().memory(slot).map(|p| p.pos())
}

/// 床上有没有人（`BedBlock.OCCUPIED`）；不是村民能睡的床是 None。
pub fn bed_occupied(c: &GoalCtx, p: IVec3) -> Option<bool> {
    let id = c.block(p);
    reg().tag(id, "villagers_can_sleep_on_bed").then(|| reg().get(id, "occupied") == Some("true"))
}

/// `BehaviorUtils.setWalkAndLookTargetMemories`，走向的和看的是同一个。
pub fn walk_and_look(c: &mut GoalCtx, target: PositionTracker, speed_modifier: f32, close_enough_dist: i32) {
    let b = c.brain_mut();
    b.set_memory(&mem::LOOK_TARGET, target);
    b.set_memory(&mem::WALK_TARGET, WalkTarget { target, speed_modifier, close_enough_dist });
}

/// `BehaviorUtils.lockGazeAndWalkToEachOther`
pub fn walk_to_each_other(c: &mut GoalCtx, other: EntityRef, speed: f32, close: i32) {
    walk_and_look(c, PositionTracker::entity(other, true), speed, close);
    let me = PositionTracker::entity(EntityRef::Mob(c.mob().id), true);
    if let Some(b) = c.brain_of_mut(other) {
        b.set_memory(&mem::LOOK_TARGET, me);
        b.set_memory(&mem::WALK_TARGET, WalkTarget { target: me, speed_modifier: speed, close_enough_dist: close });
    }
}

/// `BehaviorUtils.targetIsValid(brain, memory, EntityTypes.VILLAGER)`
pub fn valid_villager(c: &GoalCtx, slot: &MemoryModuleType<EntityRef>) -> Option<EntityRef> {
    let e = *c.brain().memory(slot)?;
    (is_villager(c, e) && c.entity(e).is_some() && c.visible_entities().contains(c, e)).then_some(e)
}

// ---------------- 兴趣点 ----------------

/// 要哪些兴趣点。
#[derive(Clone, Copy, Debug)]
pub enum Want {
    Home,
    Meeting,
    /// `VillagerProfession.heldJobSite`
    Held(u8),
    /// `VillagerProfession.acquirableJobSite`：没职业的什么活都愿意干。
    Acquirable(u8),
}

impl Want {
    pub fn keys(self, c: &GoalCtx) -> Vec<PoiKey> {
        let Some(types) = c.poi().types() else { return Vec::new() };
        let named = |n: &str| types.named(&format!("minecraft:{n}")).into_iter().collect();
        match self {
            Want::Home => named("home"),
            Want::Meeting => named("meeting"),
            Want::Acquirable(NONE) => types.tagged("minecraft:acquirable_job_site"),
            Want::Held(NONE) => Vec::new(),
            // 傻子查不到
            Want::Held(p) | Want::Acquirable(p) => named(PROFESSIONS[p as usize]),
        }
    }
}

/// `Villager.releasePoi`：放开占着的位子，记忆不清。
pub fn release_poi(c: &mut GoalCtx, slot: Slot) {
    let Some(p) = at(c, slot) else { return };
    let want = if slot.key() == mem::HOME.key() {
        Want::Home
    } else if slot.key() == mem::MEETING_POINT.key() {
        Want::Meeting
    } else if slot.key() == mem::JOB_SITE.key() {
        Want::Held(me(c).profession)
    } else {
        Want::Acquirable(NONE)
    };
    let keys = want.keys(c);
    if c.poi().exists(p, |k| keys.contains(&k)) {
        c.poi_mut().release(p);
    }
}

/// `releaseAllPois`
pub fn release_all_pois(c: &mut GoalCtx) {
    // 读档以后一刻都还没走的，记忆还没放回去
    c.brain_mut();
    for slot in [&mem::HOME, &mem::JOB_SITE, &mem::POTENTIAL_JOB_SITE, &mem::MEETING_POINT] {
        release_poi(c, slot);
    }
}

/// `AcquirePoi.findPathToPois`
pub fn path_to_pois(c: &mut GoalCtx, pois: &[(PoiKey, IVec3)]) -> Option<NavPath> {
    let range = pois.iter().filter_map(|p| Some(c.poi().types()?.get(p.0)?.valid_range)).fold(1, u32::max);
    let targets: Vec<IVec3> = pois.iter().map(|p| p.1).collect();
    c.create_path_any(&targets, range as i32)
}

/// 走不到的隔越来越久再试（`JitteredLinearRetry`）。
struct Retry {
    previous: i64,
    next: i64,
    delay: i32,
}

impl Retry {
    fn new(c: &mut GoalCtx, now: i64) -> Self {
        let mut r = Self { previous: now, next: now, delay: 0 };
        r.mark(c, now);
        r
    }

    fn mark(&mut self, c: &mut GoalCtx, now: i64) {
        self.previous = now;
        self.delay = (self.delay + c.random_int(40) + 40).min(400);
        self.next = now + self.delay as i64;
    }
}

/// `AcquirePoi.create`：`validate` 没有时占一个走得到的，记进 `acquire`。
fn acquire_poi(want: Want, validate: Slot, acquire: Slot, only_if_adult: bool, happy: bool, valid: fn(&GoalCtx, IVec3) -> bool) -> OneShot {
    let mut next_start = 0i64;
    let mut cache: HashMap<IVec3, Retry> = HashMap::new();
    // 两条记忆不是同一条时原版套了一层，外面那层先登记 `validate`
    OneShot::new(vec![(validate.key(), ValueAbsent), (acquire.key(), ValueAbsent)], move |c, now| {
        if only_if_adult && c.mob().baby() {
            return false;
        }
        if next_start == 0 {
            next_start = now + c.random_int(20) as i64;
            return false;
        }
        if now < next_start || !c.can_path() {
            return false;
        }
        next_start = now + 20 + c.random_int(20) as i64;
        cache.retain(|_, r| now - r.previous < 400);
        let keys = want.keys(c);
        let mut retried = Vec::new();
        let fits = |p: IVec3| match cache.get(&p) {
            None => true,
            Some(r) if now < r.next => false,
            Some(_) => {
                retried.push(p);
                true
            }
        };
        let mut found = c.poi().find_all_closest_first(|k| keys.contains(&k), fits, cell(c), 48, Occupancy::HasSpace);
        for p in retried {
            if let Some(r) = cache.get_mut(&p) {
                r.mark(c, now);
            }
        }
        found.truncate(5);
        found.retain(|p| valid(c, p.1));
        if let Some(target) = path_to_pois(c, &found).filter(|p| p.can_reach()).map(|p| p.target()) {
            if c.poi().type_at(target).is_some() {
                c.poi_mut().take(|k| keys.contains(&k), |_, p| p == target, target, 1);
                c.brain_mut().set_memory(acquire, GlobalPos::of(target));
                if happy {
                    c.particles_around("minecraft:happy_villager");
                }
                cache.clear();
            }
        } else {
            for (_, p) in found {
                if !cache.contains_key(&p) {
                    let r = Retry::new(c, now);
                    cache.insert(p, r);
                }
            }
        }
        true
    })
}

/// `ValidateNearbyPoi.create`：走到 16 格以内，那里没有了、床被别人睡了就忘掉。
pub fn validate_nearby_poi(want: Want, slot: Slot) -> OneShot {
    // 每刻都查，种类只认一次
    let known = OnceLock::new();
    OneShot::new(vec![(slot.key(), ValuePresent)], move |c, _| {
        let Some(p) = at(c, slot).filter(|p| near_center(c, *p, 16.0)) else { return false };
        let keys = known.get_or_init(|| want.keys(c));
        if !c.poi().exists(p, |k| keys.contains(&k)) {
            c.brain_mut().erase_memory(slot);
        } else if bed_occupied(c, p) == Some(true) && !c.mob().is_sleeping() {
            c.brain_mut().erase_memory(slot);
            let (lo, hi) = (p.as_dvec3(), p.as_dvec3() + DVec3::ONE);
            let on_it = |m: &modapi::Mob| {
                let b = m.bbox();
                m.is_sleeping() && b.min.cmplt(hi).all() && b.max.cmpgt(lo).all()
            };
            let kind = c.mob().kind;
            if !c.any_nearby(kind, DVec3::splat(20.0), on_it) {
                c.poi_mut().release(p);
            }
        }
        true
    })
}

fn free_bed(c: &GoalCtx, p: IVec3) -> bool {
    bed_occupied(c, p) == Some(false)
}

// ---------------- 工作 ----------------

/// `AssignProfessionFromJobSite`
fn assign_profession() -> OneShot {
    OneShot::new(vec![(mem::POTENTIAL_JOB_SITE.key(), ValuePresent), (mem::JOB_SITE.key(), Registered)], |c, _| {
        let Some(p) = at(c, &mem::POTENTIAL_JOB_SITE).filter(|p| near_center(c, *p, 2.0)) else { return false };
        c.brain_mut().erase_memory(&mem::POTENTIAL_JOB_SITE);
        c.brain_mut().set_memory(&mem::JOB_SITE, GlobalPos::of(p));
        c.particles_around("minecraft:happy_villager");
        if me(c).profession != NONE {
            return true;
        }
        let ty = c.poi().type_at(p);
        let fits = |i: &u8| ty.is_some_and(|k| Want::Held(*i).keys(c).contains(&k));
        if let Some(profession) = (0..PROFESSIONS.len() as u8).find(fits) {
            me(c).set_profession(profession);
            c.refresh_brain();
        }
        true
    })
}

/// `ResetProfession`
fn reset_profession() -> OneShot {
    OneShot::new(vec![(mem::JOB_SITE.key(), ValueAbsent)], |c, _| {
        let d = me(c);
        let fired = d.has_trades() && d.xp == 0 && d.level <= 1;
        if fired {
            d.set_profession(NONE);
            c.refresh_brain();
        }
        fired
    })
}

/// 附近活着的别的村民。
fn nearby_villagers(c: &GoalCtx) -> Vec<EntityRef> {
    let near = c.brain().memory(&mem::NEAREST_LIVING_ENTITIES).cloned().unwrap_or_default();
    near.into_iter().filter(|e| is_villager(c, *e) && c.entity(*e).is_some()).collect()
}

/// 每种职业认哪些工作方块，用到才查、查一次记着。
fn held_jobs() -> impl Fn(&GoalCtx, u8) -> Vec<PoiKey> {
    let known: [OnceLock<Vec<PoiKey>>; PROFESSIONS.len()] = std::array::from_fn(|_| OnceLock::new());
    move |c, p| known[p as usize].get_or_init(|| Want::Held(p).keys(c)).clone()
}

/// `YieldJobSite`：正要去的工作方块，旁边有人本来就是干这个的就让给他。
fn yield_job_site(speed: f32) -> OneShot {
    let conditions = vec![
        (mem::POTENTIAL_JOB_SITE.key(), ValuePresent),
        (mem::JOB_SITE.key(), ValueAbsent),
        (mem::NEAREST_LIVING_ENTITIES.key(), ValuePresent),
        (mem::WALK_TARGET.key(), Registered),
        (mem::LOOK_TARGET.key(), Registered),
    ];
    let held = held_jobs();
    OneShot::new(conditions, move |c, _| {
        if c.mob().baby() || me(c).profession != NONE {
            return false;
        }
        let Some(p) = at(c, &mem::POTENTIAL_JOB_SITE) else { return false };
        let Some(ty) = c.poi().type_at(p) else { return true };
        let range = c.poi().types().and_then(|t| t.get(ty)).map_or(1, |t| t.valid_range as i32);
        for e in nearby_villagers(c) {
            let (Some(d), Some(b), EntityRef::Mob(id)) = (villager(c, e), c.brain_of(e), e) else { continue };
            if b.has_memory(&mem::POTENTIAL_JOB_SITE) || !held(c, d.profession).contains(&ty) {
                continue;
            }
            let site = b.memory(&mem::JOB_SITE).map(|s| s.pos());
            let wants = match site {
                Some(s) => s == p,
                // 这一刻找路的份额用完了，下一刻再看
                None => c.can_path() && c.as_other(id, |o| o.create_path(p, range).is_some_and(|path| path.can_reach())) == Some(true),
            };
            if !wants {
                continue;
            }
            let b = c.brain_mut();
            b.erase_memory(&mem::WALK_TARGET);
            b.erase_memory(&mem::LOOK_TARGET);
            b.erase_memory(&mem::POTENTIAL_JOB_SITE);
            if site.is_none() {
                c.as_other(id, |o| {
                    walk_and_look(o, PositionTracker::block(p), speed, 1);
                    o.brain_mut().set_memory(&mem::POTENTIAL_JOB_SITE, GlobalPos::of(p));
                });
            }
            break;
        }
        true
    })
}

/// `PoiCompetitorScan`：占着同一个工作方块的，经验少的让出来。
fn poi_competitor_scan() -> OneShot {
    let held = held_jobs();
    OneShot::new(vec![(mem::JOB_SITE.key(), ValuePresent), (mem::NEAREST_LIVING_ENTITIES.key(), ValuePresent)], move |c, _| {
        let Some(site) = c.brain().memory(&mem::JOB_SITE).copied() else { return false };
        let Some(ty) = c.poi().type_at(site.pos()) else { return true };
        let mut winner = (EntityRef::Mob(c.mob().id), me(c).xp);
        let near = c.brain().memory(&mem::NEAREST_LIVING_ENTITIES).cloned().unwrap_or_default();
        for e in near {
            // 先看是不是同一个地方：绝大多数不是
            if c.brain_of(e).and_then(|b| b.memory(&mem::JOB_SITE)) != Some(&site) {
                continue;
            }
            let Some(d) = villager(c, e).filter(|_| c.entity(e).is_some()) else { continue };
            if !held(c, d.profession).contains(&ty) {
                continue;
            }
            // 一样多时后来的赢
            let loser = if winner.1 > d.xp { e } else { std::mem::replace(&mut winner, (e, d.xp)).0 };
            if loser == EntityRef::Mob(c.mob().id) {
                c.brain_mut().erase_memory(&mem::JOB_SITE);
            } else if let Some(b) = c.brain_of_mut(loser) {
                b.erase_memory(&mem::JOB_SITE);
            }
        }
        true
    })
}

/// `GoToPotentialJobSite`
struct GoToPotentialJobSite(f32);

impl Behavior for GoToPotentialJobSite {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::POTENTIAL_JOB_SITE.key(), ValuePresent)]
    }
    fn duration(&self) -> (i32, i32) {
        (1200, 1200)
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        c.brain().active_non_core_activity().is_none_or(|a| [Activity::IDLE, Activity::WORK, Activity::PLAY].contains(&a))
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _: i64) -> bool {
        c.brain().has_memory(&mem::POTENTIAL_JOB_SITE)
    }
    fn tick(&mut self, c: &mut GoalCtx, _: i64) {
        if let Some(p) = at(c, &mem::POTENTIAL_JOB_SITE) {
            walk_and_look(c, PositionTracker::block(p), self.0, 1);
        }
    }
    fn stop(&mut self, c: &mut GoalCtx, _: i64) {
        if let Some(p) = at(c, &mem::POTENTIAL_JOB_SITE).filter(|p| c.poi().type_at(*p).is_some()) {
            c.poi_mut().release(p);
        }
        c.brain_mut().erase_memory(&mem::POTENTIAL_JOB_SITE);
    }
}

/// `SetWalkTargetFromBlockMemory`：太远的先往那边挪一段，走不到太久的放弃。
pub fn walk_to_memory(slot: Slot, speed: f32, close_enough: i32, too_far: i32, too_long: i64) -> OneShot {
    OneShot::new(vec![(mem::CANT_REACH_WALK_TARGET_SINCE.key(), Registered), (mem::WALK_TARGET.key(), ValueAbsent), (slot.key(), ValuePresent)], move |c, now| {
        let Some(p) = at(c, slot) else { return false };
        let give_up = |c: &mut GoalCtx| {
            release_poi(c, slot);
            c.brain_mut().erase_memory(slot);
            c.brain_mut().set_memory(&mem::CANT_REACH_WALK_TARGET_SINCE, now);
        };
        if c.brain().memory(&mem::CANT_REACH_WALK_TARGET_SINCE).is_some_and(|t| now.saturating_sub(*t) > too_long) {
            give_up(c);
            return true;
        }
        let here = cell(c);
        if manhattan(p, here) > too_far {
            for _ in 0..999 {
                if let Some(q) = c.random_pos_towards(15, 7, bottom_center(p))
                    && manhattan(q.floor().as_ivec3(), here) <= too_far
                {
                    walk_to_point(c, q, speed, close_enough);
                    return true;
                }
            }
            give_up(c);
        } else if manhattan(p, here) > close_enough {
            c.brain_mut().set_memory(&mem::WALK_TARGET, WalkTarget::block(p, speed, close_enough));
        }
        true
    })
}

/// `new WalkTarget(Vec3, …)`
pub fn walk_to_point(c: &mut GoalCtx, p: DVec3, speed_modifier: f32, close_enough_dist: i32) {
    c.brain_mut().set_memory(&mem::WALK_TARGET, WalkTarget { target: PositionTracker::point(p), speed_modifier, close_enough_dist });
}

// ---------------- 别的 ----------------

/// `WakeUp`
fn wake_up() -> OneShot {
    OneShot::new(Vec::new(), |c, _| {
        let up = !c.brain().is_active(Activity::REST) && c.mob().is_sleeping();
        if up {
            c.stop_sleeping();
        }
        up
    })
}

/// `ReactToBell`：听到钟响就躲起来（袭击里不躲，袭击还没有）。
fn react_to_bell() -> OneShot {
    OneShot::new(vec![(mem::HEARD_BELL_TIME.key(), ValuePresent)], |c, _| {
        c.brain_mut().set_active_activity_if_possible(Activity::HIDE);
        true
    })
}

/// `LookAndFollowTradingPlayerSink`
struct FollowTradingPlayer(f32);

impl FollowTradingPlayer {
    fn player(c: &GoalCtx) -> Option<EntityRef> {
        c.data::<Villager>()?.trading.map(|t| EntityRef::Human(t.0))
    }

    fn follow(&self, c: &mut GoalCtx) {
        let Some(e) = Self::player(c) else { return };
        let b = c.brain_mut();
        b.set_memory(&mem::WALK_TARGET, WalkTarget::entity(e, self.0, 2));
        b.set_memory(&mem::LOOK_TARGET, PositionTracker::entity(e, true));
    }
}

impl Behavior for FollowTradingPlayer {
    fn entry_condition(&self) -> Conditions {
        vec![(mem::WALK_TARGET.key(), Registered), (mem::LOOK_TARGET.key(), Registered)]
    }
    fn can_time_out(&self) -> bool {
        false
    }
    fn check_extra_start_conditions(&mut self, c: &mut GoalCtx) -> bool {
        Self::player(c).is_some_and(|e| dist2(c, e) <= 16.0) && c.mob().alive() && !c.in_water() && !c.was_hurt_recently()
    }
    fn can_still_use(&mut self, c: &mut GoalCtx, _: i64) -> bool {
        self.check_extra_start_conditions(c)
    }
    fn start(&mut self, c: &mut GoalCtx, _: i64) {
        self.follow(c);
    }
    fn tick(&mut self, c: &mut GoalCtx, _: i64) {
        self.follow(c);
    }
    fn stop(&mut self, c: &mut GoalCtx, _: i64) {
        c.brain_mut().erase_memory(&mem::WALK_TARGET);
        c.brain_mut().erase_memory(&mem::LOOK_TARGET);
    }
}

/// `GoToWantedItem.create(speed, false, max)`：地上的东西不是生物，走去它现在躺着的地方。
fn go_to_wanted_item(speed: f32, max: f64) -> OneShot {
    let conditions = vec![
        (mem::LOOK_TARGET.key(), Registered),
        (mem::WALK_TARGET.key(), ValueAbsent),
        (mem::NEAREST_VISIBLE_WANTED_ITEM.key(), ValuePresent),
        (mem::ITEM_PICKUP_COOLDOWN_TICKS.key(), Registered),
    ];
    OneShot::new(conditions, move |c, _| {
        let item = c.brain().memory(&mem::NEAREST_VISIBLE_WANTED_ITEM).and_then(|id| c.ground_item(*id));
        let Some(item) = item.filter(|i| i.pos.distance_squared(c.position()) < max * max) else { return false };
        if c.brain().has_memory(&mem::ITEM_PICKUP_COOLDOWN_TICKS) {
            return false;
        }
        c.brain_mut().set_memory(&mem::LOOK_TARGET, PositionTracker::point(item.pos));
        walk_to_point(c, item.pos, speed, 0);
        true
    })
}

/// `UpdateActivityFromSchedule`
pub fn update_activity() -> BoxedBehavior {
    OneShot::new(Vec::new(), |c, _| {
        follow_schedule(c);
        true
    })
    .boxed()
}

pub fn follow_schedule(c: &mut GoalCtx) {
    let (clock, now) = (c.clock(), c.game_time());
    c.brain_mut().update_activity_from_schedule(clock, now);
}

/// 看谁。
#[derive(Clone, Copy, Debug)]
pub enum Who {
    Villager,
    Player,
    Cat,
    Of(MobCategory),
}

impl Who {
    pub fn is(self, c: &GoalCtx, e: EntityRef) -> bool {
        match self {
            Who::Villager => is_villager(c, e),
            Who::Player => e.is_player(),
            Who::Cat => cat().is_some_and(|k| c.kind_of(e) == Some(k)),
            Who::Of(g) => c.category_of(e) == Some(g),
        }
    }
}

/// 猫还没做，做了以后自己就认得了。
fn cat() -> Option<Kind> {
    match TargetType::named("minecraft:cat") {
        TargetType::Mob(k) => Some(k),
        _ => None,
    }
}

/// `SetEntityLookTarget.create(who, 8)`
fn look_at(who: Who) -> BoxedBehavior {
    OneShot::new(vec![(mem::LOOK_TARGET.key(), ValueAbsent), (mem::NEAREST_VISIBLE_LIVING_ENTITIES.key(), ValuePresent)], move |c, _| {
        if matches!(who, Who::Cat) && cat().is_none() {
            return false;
        }
        let Some(e) = c.visible_entities().find_closest(c, |e| who.is(c, e) && dist2(c, e) <= 64.0) else { return false };
        c.brain_mut().set_memory(&mem::LOOK_TARGET, PositionTracker::entity(e, true));
        true
    })
    .boxed()
}

/// `getFullLookBehavior`
pub fn full_look() -> (i32, BoxedBehavior) {
    use MobCategory::*;
    let mut l = vec![(look_at(Who::Cat), 8), (look_at(Who::Villager), 2), (look_at(Who::Player), 2)];
    l.extend([Creature, WaterCreature, Axolotls, UndergroundWaterCreature, WaterAmbient, Monster].map(|g| (look_at(Who::Of(g)), 1)));
    l.push((DoNothing::boxed(30, 60), 2));
    (5, GateBehavior::run_one(Vec::new(), l))
}

/// `getMinimalLookBehavior`
pub fn minimal_look() -> (i32, BoxedBehavior) {
    (5, GateBehavior::run_one(Vec::new(), vec![(look_at(Who::Villager), 2), (look_at(Who::Player), 2), (DoNothing::boxed(30, 60), 8)]))
}

/// `getCorePackage`
pub fn core_package(profession: u8, speed: f32) -> Package {
    vec![
        (0, interact_with_door().boxed()),
        (0, boxed(LookAtTargetSink { min: 45, max: 90 })),
        (0, super::panic::panic_trigger()),
        (0, wake_up().boxed()),
        (0, react_to_bell().boxed()),
        (0, validate_nearby_poi(Want::Held(profession), &mem::JOB_SITE).boxed()),
        (0, validate_nearby_poi(Want::Acquirable(profession), &mem::POTENTIAL_JOB_SITE).boxed()),
        (1, boxed(MoveToTargetSink::new())),
        (2, poi_competitor_scan().boxed()),
        (3, boxed(FollowTradingPlayer(speed))),
        (5, go_to_wanted_item(speed, 4.0).boxed()),
        (6, acquire_poi(Want::Acquirable(profession), &mem::JOB_SITE, &mem::POTENTIAL_JOB_SITE, true, false, |_, _| true).boxed()),
        (7, boxed(GoToPotentialJobSite(speed))),
        (8, yield_job_site(speed).boxed()),
        (10, acquire_poi(Want::Home, &mem::HOME, &mem::HOME, false, true, free_bed).boxed()),
        (10, acquire_poi(Want::Meeting, &mem::MEETING_POINT, &mem::MEETING_POINT, true, true, |_, _| true).boxed()),
        (10, assign_profession().boxed()),
        (10, reset_profession().boxed()),
    ]
}
