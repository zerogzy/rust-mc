//! 铁傀儡：打架、在村里走、递花、修补，南瓜堆出来的和村民叫出来的。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/animal/golem/IronGolem.java、world/entity/Crackiness.java、
//! world/entity/ai/goal/{MoveTowardsTargetGoal,MoveBackToVillageGoal,GolemRandomStrollInVillageGoal,OfferFlowerGoal}.java、
//! world/entity/ai/goal/target/DefendVillageTargetGoal.java、world/level/block/CarvedPumpkinBlock.java、
//! world/level/block/state/pattern/BlockPattern.java、util/SpawnUtil.java 的 LEGACY_IRON_GOLEM、
//! world/entity/npc/villager/Villager.java 的 spawnGolemIfNeeded、wantsToSpawnGolem
//! 改动：挥拳、递花还剩几刻由服务端数、一起同步；没做的见变更的 debt.md。

use crate::anger::{self, Anger, NeutralMob, ResetUniversalAnger};
use crate::villager::Villager;
use crate::villager::core::bottom_center;
use crate::villager::social::closest_section;
use modapi::brain::memory as mem;
use modapi::serde_json::Value;
use modapi::{
    AIR, Attribute, AttributeSupplier, BlockCtx, BlockId, BlockSource, Cmd, DVec3, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, EntityView, Flags, Goal, GoalBehaviour, GoalCtx, IVec3, Interaction, Kind, MeleeAttackGoal, Mob,
    MobCategory, NearestAttackableTargetGoal, Occupancy, Registrar, Slot, Sounds, Stack, TargetType, UPDATE_CLIENTS, Used, reduced_tick_delay, reg,
};
use std::sync::OnceLock;

const SOUNDS: Sounds = Sounds { ambient: "", baby_ambient: "", hurt: "minecraft:entity.iron_golem.hurt", death: "minecraft:entity.iron_golem.death" };

pub const NAME: &str = "minecraft:iron_golem";
const OFFER_TICKS: i32 = 400;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IronGolem {
    /// 玩家堆出来的：不打玩家（`isPlayerCreated`）。
    pub player_created: bool,
    /// 挥拳还剩几刻，从 10 往下数（`attackAnimationTick`）。
    pub attack_tick: i32,
    /// 递花还剩几刻（`offerFlowerTick`）。
    pub flower_tick: i32,
    /// 裂了几级，0 到 3（`Crackiness.Level`）。
    pub cracks: u8,
    pub anger: Anger,
}

impl NeutralMob for IronGolem {
    fn anger(&self) -> &Anger {
        &self.anger
    }
    fn anger_mut(&mut self) -> &mut Anger {
        &mut self.anger
    }
}

fn set(c: &mut GoalCtx, f: impl FnOnce(&mut IronGolem)) {
    if let Some(d) = c.data_mut::<IronGolem>() {
        f(d);
    }
}

/// `Crackiness.GOLEM.byFraction`
fn cracks(m: &Mob) -> u8 {
    match m.health / m.max_hp() {
        f if f < 0.25 => 3,
        f if f < 0.5 => 2,
        f if f < 0.75 => 1,
        _ => 0,
    }
}

/// 铁傀儡的种类。
fn kind() -> Option<Kind> {
    match TargetType::named(NAME) {
        TargetType::Mob(k) => Some(k),
        _ => None,
    }
}

/// `target instanceof Enemy && !(target instanceof Creeper)`。算怪物但不是 `Enemy` 的几种骑乘生物还没有。
fn is_enemy(c: &GoalCtx, e: EntityRef) -> bool {
    c.category_of(e) == Some(MobCategory::Monster) && !c.kind_of(e).is_some_and(is_creeper)
}

/// 挑目标时每只都要问，名字只查一次。
fn is_creeper(k: Kind) -> bool {
    static CREEPER: OnceLock<TargetType> = OnceLock::new();
    *CREEPER.get_or_init(|| TargetType::named("minecraft:creeper")) == TargetType::Mob(k)
}

/// `aiStep`、`doPush`
fn ai_step(c: &mut GoalCtx) {
    let now = cracks(c.mob());
    set(c, |d| {
        d.attack_tick = (d.attack_tick - 1).max(0);
        d.flower_tick = (d.flower_tick - 1).max(0);
        d.cracks = now;
    });
    // 挨着的怪物每刻有二十分之一的机会被盯上
    for e in c.living_entities(DVec3::ZERO) {
        if is_enemy(c, e) && c.random_int(20) == 0 {
            c.set_target(Some(e));
        }
    }
    anger::update::<IronGolem>(c);
}

/// `doHurtTarget`
fn do_hurt_target(c: &mut GoalCtx, target: EntityRef) -> bool {
    set(c, |d| d.attack_tick = 10);
    let attack = c.attribute_value(Attribute::AttackDamage) as f32;
    let damage = if attack as i32 > 0 { attack / 2.0 + c.random_int(attack as i32) as f32 } else { attack };
    let hurt = c.hurt_entity(target, damage);
    if hurt {
        c.throw_up(target, 0.4f32 as f64);
    }
    c.play_sound("minecraft:entity.iron_golem.attack", 1.0, 1.0);
    hurt
}

/// `mobInteract`：铁锭修 25 点，满血的不收。
fn repair(c: &mut Interaction) -> Used {
    if c.held != Some("iron_ingot") {
        return Used::Pass;
    }
    let m = c.mob_mut();
    let before = m.health;
    m.health = (before + 25.0).min(m.max_hp());
    if m.health == before {
        return Used::Pass;
    }
    let pitch = 1.0 + (c.random_float() - c.random_float()) * 0.2;
    c.play_sound("minecraft:entity.iron_golem.repair", 1.0, pitch);
    Used::Spend
}

// ---------------- Goal ----------------

/// `MoveTowardsTargetGoal(this, 0.9, 32)`
struct MoveTowardsTarget {
    target: Option<EntityRef>,
    wanted: DVec3,
}

const WITHIN: f64 = 32.0;

impl GoalBehaviour for MoveTowardsTarget {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        self.target = c.target();
        let Some(v) = self.target.and_then(|t| c.entity(t)) else { return false };
        if v.pos.distance_squared(c.position()) > WITHIN * WITHIN {
            return false;
        }
        let Some(p) = c.random_pos_towards(16, 7, v.pos) else { return false };
        self.wanted = p;
        true
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done() && self.target.and_then(|t| c.entity(t)).is_some_and(|v| v.pos.distance_squared(c.position()) < WITHIN * WITHIN)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.move_to(self.wanted, 0.9);
    }
    fn stop(&mut self, _: &mut GoalCtx) {
        self.target = None;
    }
}

/// `RandomStrollGoal` 的子类：隔多久想一次、去哪儿各写各的，没人在旁边也走。
struct Stroll {
    interval: i32,
    position: fn(&mut GoalCtx) -> Option<DVec3>,
    wanted: DVec3,
}

impl GoalBehaviour for Stroll {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if c.random_int(reduced_tick_delay(self.interval)) != 0 {
            return false;
        }
        let found = (self.position)(c);
        self.wanted = found.unwrap_or(self.wanted);
        found.is_some()
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.move_to(self.wanted, 0.6);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        c.stop_navigation();
    }
}

fn here(c: &GoalCtx) -> IVec3 {
    c.position().floor().as_ivec3()
}

/// `MoveBackToVillageGoal`：不在村里时往近一点的区段走。
fn back_to_village(c: &mut GoalCtx) -> Option<DVec3> {
    let here = here(c);
    if c.poi().is_village(here) {
        return None;
    }
    let s = closest_section(c, here)?;
    c.random_pos_towards(10, 7, bottom_center(s * 16 + 8))
}

/// `GolemRandomStrollInVillageGoal.getPosition`
fn stroll_in_village(c: &mut GoalCtx) -> Option<DVec3> {
    if c.random_float() >= 0.3 {
        let two: [fn(&mut GoalCtx) -> Option<DVec3>; 2] = if c.random_float() < 0.7 { [towards_villager, towards_poi] } else { [towards_poi, towards_villager] };
        if let Some(p) = two[0](c).or_else(|| two[1](c)) {
            return Some(p);
        }
    }
    c.land_random_pos(10, 7)
}

fn pick<T: Copy>(c: &mut GoalCtx, l: &[T]) -> Option<T> {
    if l.is_empty() { None } else { Some(l[c.random_int(l.len() as i32) as usize]) }
}

/// `LandRandomPos.getPosTowards(this, 10, 7, to)`：背着对面那一点走，就是朝着它走。
fn land_towards(c: &mut GoalCtx, to: DVec3) -> Option<DVec3> {
    let from = c.position() * 2.0 - to;
    c.land_random_pos_away(10, 7, from)
}

/// `getPositionTowardsVillagerWhoWantsGolem`
fn towards_villager(c: &mut GoalCtx) -> Option<DVec3> {
    let now = c.game_time();
    let mut l = c.living_entities(DVec3::splat(32.0));
    l.retain(|e| crate::villager::core::villager(c, *e).is_some() && wants_to_spawn_golem(c, *e, now));
    let e = pick(c, &l)?;
    let to = c.entity(e)?.pos;
    land_towards(c, to)
}

/// `getPositionTowardsPoi`：两个区段以内、村子里的一个区段，挑一个有人占着的兴趣点。
fn towards_poi(c: &mut GoalCtx) -> Option<DVec3> {
    let s = here(c).div_euclid(IVec3::splat(16));
    let mut l: Vec<IVec3> = (-2..=2).flat_map(|z| (-2..=2).flat_map(move |y| (-2..=2).map(move |x| s + IVec3::new(x, y, z)))).collect();
    l.retain(|q| c.poi().section_level(*q) == 0);
    let s = pick(c, &l)?;
    let pois: Vec<IVec3> = c.poi().in_range(|_| true, s * 16 + 8, 8, Occupancy::IsOccupied).map(|p| p.pos).collect();
    let p = pick(c, &pois)?;
    land_towards(c, bottom_center(p))
}

/// `OfferFlowerGoal`
#[derive(Default)]
struct OfferFlower {
    entity: Option<EntityRef>,
    tick: i32,
}

impl GoalBehaviour for OfferFlower {
    fn flags(&self) -> Flags {
        Flags::MOVE | Flags::LOOK
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if !c.is_bright_outside() || c.random_int(8000) != 0 {
            return false;
        }
        // 标签 candidate_for_iron_golem_gift：村民和铜傀儡，后一种还没有
        let l = c.living_entities(DVec3::new(6.0, 2.0, 6.0));
        let fits = |e: &EntityRef| !c.is_allied_to(*e) && c.entity(*e).is_some_and(|v| c.targeting(&v, 6.0, true));
        self.entity = l.into_iter().find(|e| crate::villager::core::villager(c, *e).is_some() && fits(e));
        self.entity.is_some()
    }
    fn can_continue_to_use(&mut self, _: &mut GoalCtx) -> bool {
        self.tick > 0
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.tick = reduced_tick_delay(OFFER_TICKS);
        set(c, |d| d.flower_tick = OFFER_TICKS);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        set(c, |d| d.flower_tick = 0);
        self.entity = None;
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        if let Some(v) = self.entity.and_then(|e| c.entity(e)) {
            c.look_at(v.eye);
        }
        self.tick -= 1;
    }
}

/// `DefendVillageTargetGoal`；放弃的条件照 `TargetGoal(mustSee = false)`。
/// 恨的那个玩家连 UUID 一起记：他退出以后，编号会给下一个进来的人。
struct DefendVillage(NearestAttackableTargetGoal, Option<(EntityRef, Option<[i32; 4]>)>);

impl GoalBehaviour for DefendVillage {
    fn flags(&self) -> Flags {
        Flags::TARGET
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        // 原版的 `potentialTarget` 从不清掉：恨过的玩家名声好了照样接着打，直到他死了重生、退出（换了一个实体）
        self.1 = self.1.filter(|p| c.entity(p.0).is_some() && c.player_uuid(p.0) == p.1);
        let area = DVec3::new(10.0, 8.0, 10.0);
        let (mut players, mut others): (Vec<EntityRef>, Vec<EntityRef>) = c.living_entities(area).into_iter().partition(|e| e.is_player());
        // `forCombat().range(64)`。看视线贵：玩家一个也没有就不看别的，不是村民的也不看
        let fits = |e: EntityRef| c.hostile_to(e) && c.entity(e).is_some_and(|v| c.targeting(&v, 64.0, true));
        // 玩家看的是站的那一点在不在框里（`getNearbyPlayers`）
        let feet = c.mob().bbox().inflate(area);
        players.retain(|e| c.entity(*e).is_some_and(|v| (v.pos.cmpge(feet.min) & v.pos.cmplt(feet.max)).all()) && fits(*e));
        if !players.is_empty() {
            others.retain(|e| crate::villager::core::villager(c, *e).is_some() && fits(*e));
            let villagers: Vec<&Villager> = others.iter().filter_map(|e| crate::villager::core::villager(c, *e)).collect();
            let hated = |p: &EntityRef| c.player_uuid(*p).is_some_and(|who| villagers.iter().any(|v| v.gossips.reputation(who) <= -100));
            // 恨的不止一个时，原版是排在最后的村民、最后的玩家说了算；这里取最远的那个
            self.1 = players.into_iter().rfind(hated).map(|p| (p, c.player_uuid(p))).or(self.1);
        }
        self.1.is_some_and(|p| c.can_attack(p.0))
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0.can_continue_to_use(c)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        if let Some(p) = self.1 {
            self.0.start_with(c, p.0);
        }
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        self.0.stop(c);
    }
}

// ---------------- 村民叫出来 ----------------

/// `Villager.wantsToSpawnGolem`：一天以内睡过觉，最近没见过铁傀儡。
fn wants_to_spawn_golem(c: &GoalCtx, e: EntityRef, now: i64) -> bool {
    let brain = if e == EntityRef::Mob(c.mob().id) { Some(c.brain()) } else { c.brain_of(e) };
    brain.is_some_and(|b| b.memory(&mem::LAST_SLEPT).is_some_and(|t| now.saturating_sub(*t) < 24000) && !b.has_memory(&mem::GOLEM_DETECTED_RECENTLY))
}

/// `Villager.spawnGolemIfNeeded`：自己在内 `needed` 个村民都想要时，在旁边放一只。
pub fn spawn_golem_if_needed(c: &mut GoalCtx, now: i64, needed: usize) {
    let me = EntityRef::Mob(c.mob().id);
    if !wants_to_spawn_golem(c, me, now) {
        return;
    }
    let mut nearby = c.living_entities(DVec3::splat(10.0));
    nearby.retain(|e| crate::villager::core::villager(c, *e).is_some());
    let want = 1 + nearby.iter().filter(|e| wants_to_spawn_golem(c, **e, now)).take(4).count();
    let Some(k) = kind().filter(|_| want >= needed) else { return };
    let start = here(c);
    if c.try_spawn_mob(k, start, 10, [8, 6], can_spawn_on, has_room).is_none() {
        return;
    }
    c.brain_mut().set_memory_with_expiry(&mem::GOLEM_DETECTED_RECENTLY, true, 599);
    for e in nearby {
        if let Some(b) = c.brain_of_mut(e) {
            b.set_memory_with_expiry(&mem::GOLEM_DETECTED_RECENTLY, true, 599);
        }
    }
}

/// `SpawnUtil.Strategy.LEGACY_IRON_GOLEM`
fn can_spawn_on(below: BlockId, above: BlockId) -> bool {
    let r = reg();
    let name = r.block(below).name;
    let bad = matches!(name, "cobweb" | "cactus" | "glass_pane" | "conduit" | "ice" | "tnt" | "glowstone" | "beacon" | "sea_lantern" | "frosted_ice" | "tinted_glass" | "glass")
        || name.ends_with("_stained_glass")
        || name.ends_with("_stained_glass_pane")
        || r.tag(below, "leaves");
    let open = above == AIR || matches!(r.block(above).name, "water" | "lava");
    !bad && open && (r.state(below).flags & modapi::player::flag::BLOCKS_MOTION != 0 || name == "powder_snow")
}

/// `checkSpawnObstruction`
fn has_room(c: &GoalCtx, p: IVec3) -> bool {
    let Some(k) = kind() else { return false };
    c.can_stand_on(p - IVec3::Y) && (1..3).all(|i| c.valid_empty_spawn_block(k, p + IVec3::Y * i)) && c.valid_empty_spawn_block_dry(k, p) && c.unobstructed_by_entities(k, p)
}

// ---------------- 堆出来 ----------------

const PUMPKINS: [&str; 2] = ["carved_pumpkin", "jack_o_lantern"];

/// `Direction.values()`：下、上、北、南、西、东。
const DIRS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

/// 一处对上了的 `~^~`、`###`、`~#~`：左上角、往右、往下。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Match {
    corner: IVec3,
    right: IVec3,
    down: IVec3,
}

impl Match {
    fn at(self, x: i32, y: i32) -> IVec3 {
        self.corner + self.right * x + self.down * y
    }
    fn cells(self) -> impl Iterator<Item = IVec3> {
        (0..3).flat_map(move |x| (0..3).map(move |y| self.at(x, y)))
    }
}

/// `BlockPattern.find`：从 `origin` 起往正方向 3×3×3 格逐个当左上角，24 个朝向逐个试。`top` 判断最上面中间那一格。
fn find(get: &dyn Fn(IVec3) -> BlockId, origin: IVec3, top: &dyn Fn(BlockId) -> bool) -> Option<Match> {
    let iron = reg().default_of("iron_block")?;
    let fits = |m: Match| {
        (0..3).all(|x| {
            (0..3).all(|y| {
                let id = get(m.at(x, y));
                match (x, y) {
                    (1, 0) => top(id),
                    (_, 1) | (1, 2) => reg().same_block(id, iron),
                    _ => id == AIR,
                }
            })
        })
    };
    for i in 0..27 {
        let corner = origin + IVec3::new(i % 3, i / 3 % 3, i / 9);
        for forward in DIRS {
            for up in DIRS {
                if up != forward && up != -forward {
                    let m = Match { corner, right: forward.cross(up), down: -up };
                    if fits(m) {
                        return Some(m);
                    }
                }
            }
        }
    }
    None
}

fn is_pumpkin(id: BlockId) -> bool {
    PUMPKINS.contains(&reg().block(id).name)
}

/// `CarvedPumpkinBlock.trySpawnGolem`；雪傀儡、铜傀儡还没有。
fn on_pumpkin_placed(c: &mut BlockCtx, _: BlockId, p: IVec3, _: BlockId) {
    let (Some(m), Some(k)) = (find(&|q| c.get(q), p, &is_pumpkin), kind()) else { return };
    for q in m.cells() {
        let was = c.get(q);
        c.set_block(q, AIR, UPDATE_CLIENTS);
        if was != AIR {
            c.broke(q, was);
        }
    }
    let at = m.at(1, 2).as_dvec3() + DVec3::new(0.5, 0.05, 0.5);
    c.cmd(Cmd::edit_mobs(move |cx| {
        let id = cx.mobs.spawn(k, at, false, false);
        if let Some(golem) = cx.mobs.get_mut(id) {
            golem.snap_to(at, 0.0);
            if let Some(d) = golem.data_mut::<IronGolem>() {
                d.player_created = true;
            }
        }
    }));
    for q in m.cells() {
        c.update_neighbors_at(q);
    }
}

/// `DispenseItemBehavior` 里雕刻南瓜的：前面空着、放上就能堆成时放下。戴到头上的那一半还没有。
fn dispense_pumpkin(c: &mut BlockCtx, src: BlockSource, _: Stack) -> Result<Slot, ()> {
    let p = src.target();
    let Some(pumpkin) = reg().default_of("carved_pumpkin") else { return Err(()) };
    if c.get(p) != AIR || find(&|q| c.get(q), p, &|_| true).is_none() {
        return Err(());
    }
    c.set(p, pumpkin);
    Ok(None)
}

// ---------------- 登记 ----------------

fn angry(c: &GoalCtx, e: EntityRef) -> bool {
    anger::is_angry_at::<IronGolem>(c, e)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    for name in PUMPKINS {
        r.on_place_block(&format!("minecraft:{name}"), on_pumpkin_placed);
    }
    r.dispense_behavior("minecraft:carved_pumpkin", dispense_pumpkin);
    let class = EntityClass::animal()
        .goal(1, Goal::Custom { name: "MeleeAttackGoal", new: || Box::new(MeleeAttackGoal::new(1.0, true)) })
        .goal(2, Goal::Custom { name: "MoveTowardsTargetGoal", new: || Box::new(MoveTowardsTarget { target: None, wanted: DVec3::ZERO }) })
        .goal(2, Goal::Custom { name: "MoveBackToVillageGoal", new: || Box::new(Stroll { interval: 10, position: back_to_village, wanted: DVec3::ZERO }) })
        .goal(4, Goal::Custom { name: "GolemRandomStrollInVillageGoal", new: || Box::new(Stroll { interval: 240, position: stroll_in_village, wanted: DVec3::ZERO }) })
        .goal(5, Goal::Custom { name: "OfferFlowerGoal", new: || Box::new(OfferFlower::default()) })
        .goal(7, Goal::LookAtPlayer { distance: 6.0 })
        .goal(8, Goal::RandomLookAround)
        .target_goal(1, Goal::Custom { name: "DefendVillageTargetGoal", new: || Box::new(DefendVillage(NearestAttackableTargetGoal::new("minecraft:player", false), None)) })
        .target_goal(2, Goal::HurtByTarget { ignore: &[], alert_others: false })
        .target_goal(3, Goal::Custom { name: "NearestAttackableTargetGoal", new: || Box::new(NearestAttackableTargetGoal::new("minecraft:player", true).selector(|c, v| angry(c, v.entity))) })
        .target_goal(3, Goal::Custom {
            name: "NearestAttackableTargetGoal",
            new: || Box::new(NearestAttackableTargetGoal::any_mob(false).interval(5).selector(|c, v: &EntityView| is_enemy(c, v.entity))),
        })
        .target_goal(4, Goal::Custom { name: "ResetUniversalAngerTargetGoal", new: || Box::new(ResetUniversalAnger::<IronGolem>::default()) })
        .fields(
            EntityFields::of(IronGolem::default)
                .save(|d, out| {
                    out.insert("PlayerCreated".into(), d.player_created.into());
                    d.anger.save(out);
                })
                .read(|d, input| {
                    d.player_created = input.get("PlayerCreated").and_then(Value::as_bool).unwrap_or(false);
                    d.anger.read(input);
                })
                .sync(
                    |d, out| {
                        let [lo, hi] = (d.flower_tick as u16).to_le_bytes();
                        out.extend([d.attack_tick as u8, d.cracks, lo, hi]);
                    },
                    |d, b| {
                        let &[attack, cracks, lo, hi] = b else { return };
                        (d.attack_tick, d.cracks, d.flower_tick) = (attack as i32, cracks, u16::from_le_bytes([lo, hi]) as i32);
                    },
                ),
        )
        .ai_step(ai_step)
        .do_hurt_target(do_hurt_target)
        .after_hurt(|c, _, _| {
            // 裂得更厉害时响一声
            let (now, was) = (cracks(c.mob()), c.data::<IronGolem>().map_or(0, |d| d.cracks));
            if now > was {
                set(c, |d| d.cracks = now);
                c.play_sound("minecraft:entity.iron_golem.damage", 1.0, 1.0);
            }
        })
        .can_attack(|m, k| match k {
            None => !m.data::<IronGolem>().is_some_and(|d| d.player_created),
            Some(k) => !is_creeper(k),
        })
        .mob_interact(repair)
        .custom_persistence(|_| true)
        .no_fall_damage()
        .sinks()
        .never_baby()
        .step_sound("minecraft:entity.iron_golem.step")
        .step_volume(1.0)
        .can_spawn_sprint_particle(|v, random| v.with_y(0.0).length_squared() > 2.5000003e-7 && random() < 0.2)
        .leash_height(0.875)
        .walk_target_value(|_| 0.0)
        // 只要引擎那段公共的（`Mob.finalizeSpawn`：跟踪距离的随机加成、左撇子）
        .finalize_spawn(|_| {})
        .sounds(SOUNDS);
    let attributes = AttributeSupplier::mob()
        .add(Attribute::MaxHealth, 100.0)
        .add(Attribute::MovementSpeed, 0.25)
        .add(Attribute::KnockbackResistance, 1.0)
        .add(Attribute::AttackDamage, 15.0)
        .add(Attribute::Other("minecraft:step_height"), 1.0);
    crate::mob(r, "iron_golem", EntityTypeBuilder::of(class, MobCategory::Misc).sized(1.4, 2.7).client_tracking_range(10), attributes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn world(cells: &[(IVec3, &str)]) -> HashMap<IVec3, BlockId> {
        modtest::install_test_mods_with(&[&crate::MOD]);
        cells.iter().map(|(p, n)| (*p, reg().default_of(n).unwrap_or_else(|| panic!("没有 {n}")))).collect()
    }

    /// 立着、躺着、倒着、朝哪边都认得出，南瓜在哪一格就从哪一格找；手臂底下有东西就不算。
    #[test]
    fn finds_every_orientation() {
        let top = IVec3::new(100, 64, -30);
        for down in DIRS {
            for right in DIRS.into_iter().filter(|r| r.dot(down) == 0) {
                let body = top + down;
                let mut w = world(&[(top, "carved_pumpkin"), (body, "iron_block"), (body + right, "iron_block"), (body - right, "iron_block"), (body + down, "iron_block")]);
                let look = |w: &HashMap<IVec3, BlockId>| find(&|q| w.get(&q).copied().unwrap_or(AIR), top, &is_pumpkin);
                let m = look(&w).unwrap_or_else(|| panic!("往下 {down}、手臂 {right} 的没认出来"));
                assert_eq!((m.at(1, 0), m.at(1, 2)), (top, body + down));
                w.extend(world(&[(body + down + right, "dirt")]));
                assert_eq!(look(&w), None, "手臂底下 {} 不空", body + down + right);
            }
        }
    }

    /// 村民叫的时候能站在哪些方块上。
    #[test]
    fn legacy_strategy() {
        modtest::install_test_mods_with(&[&crate::MOD]);
        for (name, ok) in [("glass", false), ("oak_leaves", false), ("red_stained_glass", false), ("powder_snow", true), ("stone", true), ("torch", false)] {
            assert_eq!(can_spawn_on(reg().default_of(name).unwrap_or_else(|| panic!("没有 {name}")), AIR), ok, "{name}");
        }
    }
}
