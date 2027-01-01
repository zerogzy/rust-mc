//! 内置的 Goal（openspec 变更 mod-entity-ai，design.md D4），逐个照原版 26.3 `world/entity/ai/goal/` 和
//! `ai/goal/target/` 下的同名类，数值都是那边的。

use super::hunt::{FleeSun, LeapAtTarget, RestrictSun, WaterAvoidingRandomStroll};
use super::{Act, EntityRef, EntityView, Flags, GoalBehaviour, GoalCtx, TargetType, reduced_tick_delay};
use crate::mob::Env;
use crate::mob::types::{Attribute, Goal, PanicWhen};
use crate::vitals::Cause;
use glam::DVec3;

/// 登记的一条 → 跑起来的一份；引擎做不了的是 None（启动时写过警告）。
pub fn build(g: Goal) -> Option<Box<dyn GoalBehaviour>> {
    Some(match g {
        Goal::Float => Box::new(Float),
        Goal::Panic { speed, when } => Box::new(Panic { speed: speed as f64, when, to: DVec3::ZERO }),
        Goal::Breed { .. } => Box::new(Breed),
        Goal::AvoidEntity { avoid, max_dist, walk, sprint } => {
            Box::new(AvoidEntity { avoid: TargetType::named(avoid), max_dist: max_dist as f64, walk, sprint, from: None, to: DVec3::ZERO })
        }
        // 引诱的物品和食物是同一份（启动时检查过），用换成短名的那份
        Goal::Tempt { speed, can_scare, .. } => Box::new(Tempt { speed: speed as f64, can_scare, calm_down: 0, who: None, at: DVec3::ZERO, look: DVec3::ZERO }),
        Goal::FollowParent { speed } => Box::new(FollowParent { speed: speed as f64, parent: None, recalc: 0 }),
        Goal::RandomStroll { speed } => Box::new(RandomStroll { speed: speed as f64, to: DVec3::ZERO }),
        Goal::LookAtPlayer { distance } => Box::new(LookAtPlayer { distance: distance as f64, time: 0, who: None }),
        Goal::RandomLookAround => Box::new(RandomLookAround { angle: 0.0, time: 0 }),
        Goal::MeleeAttack { speed, follow_even_if_not_seen } => Box::new(MeleeAttackGoal::new(speed, follow_even_if_not_seen)),
        Goal::WaterAvoidingRandomStroll { speed } => Box::new(WaterAvoidingRandomStroll { speed, to: DVec3::ZERO }),
        Goal::RestrictSun => Box::new(RestrictSun),
        Goal::FleeSun { speed } => Box::new(FleeSun { speed, to: DVec3::ZERO }),
        Goal::LeapAtTarget { yd } => Box::new(LeapAtTarget { yd, to: DVec3::ZERO }),
        Goal::NearestAttackableTarget { target, must_see } => Box::new(NearestAttackableTargetGoal::new(target, must_see)),
        Goal::HurtByTarget { ignore, alert_others } => {
            let mut goal = HurtByTargetGoal::new(ignore);
            goal.alert_others = alert_others;
            Box::new(goal)
        }
        Goal::Custom { new, .. } => new(),
        Goal::CustomWith { arg, new, .. } => new(arg),
        Goal::Other(_) => return None,
    })
}

/// 伤害类型标签 `minecraft:panic_causes`（`DamageTypeTagsProvider`）里、引擎有的原因。引擎自己加的（电线、刺网、机器……）
/// 标签里没有。`Cause::Mob` 对应 `mob_attack`，`PlayerAttack` 对应 `player_attack`。
fn causes_panic(c: Cause) -> bool {
    matches!(
        c,
        Cause::Cactus
            | Cause::Freeze
            | Cause::HotFloor
            | Cause::InFire
            | Cause::Lava
            | Cause::Lightning
            | Cause::OnFire
            | Cause::Explosion
            | Cause::Firework
            | Cause::Magic
            | Cause::Mob(_)
            | Cause::Arrow(_)
            | Cause::PlayerArrow
            | Cause::PlayerAttack
    )
}

/// `FloatGoal`。往上浮是引擎走路那一步固定做的，这里只占住跳的标志。
struct Float;

impl GoalBehaviour for Float {
    fn flags(&self) -> Flags {
        Flags::JUMP
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.in_water()
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
}

/// `PanicGoal`；`when` 是子类改写的条件。着火找水那一段没有：引擎的生物不会着火。
struct Panic {
    speed: f64,
    when: Option<PanicWhen>,
    to: DVec3,
}

/// 取不到落脚点时最多再试几轮（原版一轮、下次再来；这里多试几轮，挨打以后马上就跑，design.md D4）。
const PANIC_ROUNDS: usize = 8;

impl GoalBehaviour for Panic {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if !c.last_damage_source().is_some_and(causes_panic) || self.when.is_some_and(|f| !c.check(f)) {
            return false;
        }
        let found = (0..PANIC_ROUNDS).find_map(|_| c.random_pos(5, 4, None));
        self.to = found.unwrap_or(self.to);
        found.is_some()
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.move_to(self.to, self.speed);
    }
    fn act(&self) -> Act {
        Act::Flee
    }
}

/// `BreedGoal`：找伴、走近、60 刻生一只，都在 `Mobs::mate` 里（速度取登记的）。
struct Breed;

impl GoalBehaviour for Breed {
    fn flags(&self) -> Flags {
        Flags::MOVE | Flags::LOOK
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.has_partner()
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        c.stop_navigation();
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        c.mate();
    }
    fn act(&self) -> Act {
        Act::Mate
    }
}

/// `AvoidEntityGoal`
struct AvoidEntity {
    avoid: TargetType,
    max_dist: f64,
    walk: f64,
    sprint: f64,
    from: Option<EntityRef>,
    to: DVec3,
}

impl GoalBehaviour for AvoidEntity {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        let far = self.max_dist;
        let Some(o) = c.nearest(self.avoid, far, 3.0, |c, v| c.hostile_to(v.entity) && c.targeting(v, far, true)) else { return false };
        let Some(to) = c.random_pos(16, 7, Some(o.pos)) else { return false };
        if o.pos.distance_squared(to) < o.pos.distance_squared(c.position()) {
            return false;
        }
        (self.from, self.to) = (Some(o.entity), to);
        true
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.move_to(self.to, self.walk);
    }
    fn stop(&mut self, _: &mut GoalCtx) {
        self.from = None;
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        let near = self.from.and_then(|e| c.entity(e)).is_some_and(|v| v.pos.distance_squared(c.position()) < 49.0);
        c.set_speed(if near { self.sprint } else { self.walk });
    }
    fn act(&self) -> Act {
        Act::Flee
    }
}

/// `TemptGoal`，停下的距离是 2.5。
struct Tempt {
    speed: f64,
    can_scare: bool,
    calm_down: i32,
    /// 跟着哪个玩家。
    who: Option<EntityRef>,
    at: DVec3,
    /// 玩家眼睛的位置（代替原版记的视角：动了头也算吓着，引擎的 Env 里没有视角）。
    look: DVec3,
}

impl GoalBehaviour for Tempt {
    fn flags(&self) -> Flags {
        Flags::MOVE | Flags::LOOK
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if self.calm_down > 0 {
            self.calm_down -= 1;
            return false;
        }
        let range = c.attribute_value(Attribute::TemptRange);
        let food = c.food();
        // 只在拿着吃的里面找最近的（targetingConditions 的 selector 是 shouldFollow）
        let holds = |p: &Env| [p.held, p.off].into_iter().flatten().any(|h| food.contains(&h));
        self.who = c.nearest_player(|p, v| holds(p) && c.targeting(v, range, false)).map(|v| v.entity);
        self.who.is_some()
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        if self.can_scare
            && let Some(v) = self.who.and_then(|p| c.entity(p))
        {
            if v.pos.distance_squared(c.position()) < 36.0 {
                if v.pos.distance_squared(self.at) > 0.010000000000000002 || (v.eye - v.pos - self.look).length_squared() > 0.01 {
                    return false;
                }
            } else {
                self.at = v.pos;
            }
            self.look = v.eye - v.pos;
        }
        self.can_use(c)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        if let Some(v) = self.who.and_then(|p| c.entity(p)) {
            (self.at, self.look) = (v.pos, v.eye - v.pos);
        }
        c.keep();
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        c.stop_navigation();
        self.calm_down = reduced_tick_delay(100);
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        let Some(v) = self.who.and_then(|p| c.entity(p)) else { return };
        c.look_at(v.eye);
        if v.pos.distance_squared(c.position()) < 2.5 * 2.5 {
            c.stop_navigation();
        } else {
            c.move_to(v.pos, self.speed);
        }
    }
    fn act(&self) -> Act {
        Act::Follow
    }
}

/// `FollowParentGoal`：原版没有占标志。
struct FollowParent {
    speed: f64,
    parent: Option<EntityRef>,
    recalc: i32,
}

impl GoalBehaviour for FollowParent {
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if !c.mob().baby() {
            return false;
        }
        let Some(p) = c.parent().filter(|p| p.pos.distance_squared(c.position()) >= 9.0) else { return false };
        self.parent = Some(p.entity);
        true
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        c.mob().baby() && self.parent.and_then(|p| c.entity(p)).is_some_and(|p| (9.0..=256.0).contains(&p.pos.distance_squared(c.position())))
    }
    fn start(&mut self, _: &mut GoalCtx) {
        self.recalc = 0;
    }
    fn stop(&mut self, _: &mut GoalCtx) {
        self.parent = None;
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.recalc -= 1;
        if self.recalc <= 0 {
            self.recalc = self.adjusted_tick_delay(10);
            if let Some(p) = self.parent.and_then(|p| c.entity(p)) {
                c.move_to(p.pos, self.speed);
            }
        }
    }
    fn act(&self) -> Act {
        Act::Follow
    }
}

/// `RandomStrollGoal`，间隔 120。
struct RandomStroll {
    speed: f64,
    to: DVec3,
}

impl GoalBehaviour for RandomStroll {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if c.no_action_time() >= 100 || c.random_int(reduced_tick_delay(120)) != 0 {
            return false;
        }
        let found = c.random_pos(10, 7, None);
        self.to = found.unwrap_or(self.to);
        found.is_some()
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.move_to(self.to, self.speed);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        c.stop_navigation();
    }
    fn act(&self) -> Act {
        Act::Stroll
    }
}

/// `LookAtPlayerGoal(Player.class, lookDistance)`，概率 0.02。
struct LookAtPlayer {
    distance: f64,
    time: i32,
    /// `lookAt`
    who: Option<EntityRef>,
}

impl GoalBehaviour for LookAtPlayer {
    fn flags(&self) -> Flags {
        Flags::LOOK
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if c.random_float() >= 0.02 {
            return false;
        }
        self.who = c.nearest_player(|_, v| c.targeting(v, self.distance, true)).map(|v| v.entity);
        self.who.is_some()
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        self.time > 0 && self.who.and_then(|p| c.entity(p)).is_some_and(|v| v.pos.distance_squared(c.position()) <= self.distance * self.distance)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.time = self.adjusted_tick_delay(40 + c.random_int(40));
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        if let Some(v) = self.who.and_then(|p| c.entity(p)) {
            c.look_at(v.eye);
        }
        self.time -= 1;
    }
}

/// `RandomLookAroundGoal`
struct RandomLookAround {
    angle: f64,
    time: i32,
}

impl GoalBehaviour for RandomLookAround {
    fn flags(&self) -> Flags {
        Flags::MOVE | Flags::LOOK
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.random_float() < 0.02
    }
    fn can_continue_to_use(&mut self, _: &mut GoalCtx) -> bool {
        self.time >= 0
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.angle = std::f64::consts::TAU * c.random_float() as f64;
        self.time = 20 + c.random_int(20);
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.time -= 1;
        let p = c.ahead(self.angle);
        c.look_at(p);
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
}

/// `MeleeAttackGoal`
pub struct MeleeAttackGoal {
    speed: f64,
    /// `followingTargetEvenIfNotSeen`
    follow: bool,
    /// `ticksUntilNextPathRecalculation`、`ticksUntilNextAttack`
    recalc: i32,
    attack: i32,
    /// 上次算路时目标在哪。
    pathed: Option<DVec3>,
    /// `lastCanUseCheck`
    checked: Option<u32>,
}

impl MeleeAttackGoal {
    pub fn new(speed: f64, following_target_even_if_not_seen: bool) -> Self {
        Self { speed, follow: following_target_even_if_not_seen, recalc: 0, attack: 0, pathed: None, checked: None }
    }

    /// `getTicksUntilNextAttack`
    pub fn ticks_until_next_attack(&self) -> i32 {
        self.attack
    }

    /// `isTimeToAttack`
    pub fn is_time_to_attack(&self) -> bool {
        self.attack <= 0
    }

    /// `resetAttackCooldown`
    pub fn reset_attack_cooldown(&mut self) {
        self.attack = 20;
    }

    /// `canPerformAttack`
    pub fn can_perform_attack(&self, c: &GoalCtx, target: EntityRef) -> bool {
        self.is_time_to_attack() && c.within_melee_range(target) && c.has_line_of_sight(target)
    }

    /// `tick`，最后一步换成 `check_and_perform_attack`（重写的 `checkAndPerformAttack`）。
    pub fn tick_with(&mut self, c: &mut GoalCtx, check_and_perform_attack: impl FnOnce(&mut Self, &mut GoalCtx, &EntityView)) {
        let Some((t, v)) = c.target().and_then(|t| Some((t, c.entity(t)?))) else { return };
        c.look_at(v.eye);
        self.recalc = (self.recalc - 1).max(0);
        let sees = c.has_line_of_sight(t);
        if (self.follow || sees) && self.recalc <= 0 && (self.pathed.is_none_or(|p| v.pos.distance_squared(p) >= 1.0) || c.random_float() < 0.05) {
            self.pathed = Some(v.pos);
            let d = v.pos.distance_squared(c.position());
            self.recalc = 4 + c.random_int(7) + if d > 1024.0 { 10 } else if d > 256.0 { 5 } else { 0 };
            if !c.move_to(v.pos, self.speed) {
                self.recalc += 15;
            }
        }
        self.attack = (self.attack - 1).max(0);
        check_and_perform_attack(self, c, &v);
    }
}

impl GoalBehaviour for MeleeAttackGoal {
    fn flags(&self) -> Flags {
        Flags::MOVE | Flags::LOOK
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        let now = c.tick_count();
        if self.checked.is_some_and(|t| now - t < 20) {
            return false;
        }
        self.checked = Some(now);
        // 原版还要先算出一条路；引擎的寻路总能走到最近的地方，等于总有路
        c.target().is_some()
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        let Some(t) = c.target() else { return false };
        if !self.follow {
            return !c.navigation_done();
        }
        !t.is_player() || c.can_attack(t)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        if let Some(v) = c.target().and_then(|t| c.entity(t)) {
            c.move_to(v.pos, self.speed);
        }
        // 照原版不清 pathed；冷却清零，所以停下再重新开始时两下可以隔不到 20 刻
        (self.recalc, self.attack) = (0, 0);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        // NO_CREATIVE_OR_SPECTATOR
        if c.target().is_some_and(|t| t.is_player() && !c.can_attack(t)) {
            c.set_target(None);
        }
        c.stop_navigation();
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.tick_with(c, |goal, c, v| {
            if goal.can_perform_attack(c, v.entity) {
                goal.reset_attack_cooldown();
                c.do_hurt_target(v.entity);
            }
        });
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
    fn act(&self) -> Act {
        Act::Fight
    }
}

/// `TargetGoal`：选好目标以后什么时候放弃。
struct TargetGoal {
    must_see: bool,
    /// 几次没看见了、最多几次（刻）。
    unseen: i32,
    memory: i32,
    target: Option<EntityRef>,
    /// 跟踪距离乘多少（重写的 `getFollowDistance`）。
    follow: f64,
}

impl TargetGoal {
    fn new(must_see: bool) -> Self {
        Self { must_see, unseen: 0, memory: 60, target: None, follow: 1.0 }
    }

    /// `getFollowDistance`
    fn follow_distance(&self, c: &GoalCtx) -> f64 {
        c.attribute_value(Attribute::FollowRange) * self.follow
    }

    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        let Some(t) = c.target().or(self.target) else { return false };
        let Some(v) = c.entity(t).filter(|_| c.hostile_to(t)) else { return false };
        let within = self.follow_distance(c);
        if v.pos.distance_squared(c.position()) > within * within {
            return false;
        }
        if self.must_see {
            if c.has_line_of_sight(t) {
                self.unseen = 0;
            } else {
                self.unseen += 1;
                if self.unseen > reduced_tick_delay(self.memory) {
                    return false;
                }
            }
        }
        c.set_target(Some(t));
        true
    }

    fn start(&mut self) {
        self.unseen = 0;
    }

    fn stop(&mut self, c: &mut GoalCtx) {
        c.set_target(None);
        self.target = None;
    }
}

/// `NearestAttackableTargetGoal`，间隔不写是 10。
pub struct NearestAttackableTargetGoal {
    /// `randomInterval`，已经折算成几次想一次。
    interval: i32,
    what: TargetType,
    base: TargetGoal,
    found: Option<EntityRef>,
    /// `TargetingConditions.Selector`：这个不算的跳过。
    selector: Option<fn(&GoalCtx, &EntityView) -> bool>,
}

impl NearestAttackableTargetGoal {
    /// `target` 是实体类型的全名。
    pub fn new(target: &str, must_see: bool) -> Self {
        Self { interval: reduced_tick_delay(10), what: TargetType::named(target), base: TargetGoal::new(must_see), found: None, selector: None }
    }
    /// 哪种生物都算，由 [`Self::selector`] 挑（构造参数 `Mob.class`）。
    pub fn any_mob(must_see: bool) -> Self {
        Self { what: TargetType::AnyMob, ..Self::new("", must_see) }
    }
    /// 构造参数 `randomInterval`。
    pub fn interval(mut self, ticks: i32) -> Self {
        self.interval = reduced_tick_delay(ticks);
        self
    }
    /// 重写的 `getFollowDistance`：原来的乘 `k`。
    pub fn follow_distance(mut self, k: f64) -> Self {
        self.base.follow = k;
        self
    }
    pub fn selector(mut self, f: fn(&GoalCtx, &EntityView) -> bool) -> Self {
        self.selector = Some(f);
        self
    }
    /// 跟踪距离以内最近的一个：打得着、`must_see` 时看得见、`pick` 说算的。
    pub fn find_nearest(&self, c: &GoalCtx, must_see: bool, pick: fn(&GoalCtx, &EntityView) -> bool) -> Option<EntityRef> {
        let range = self.base.follow_distance(c);
        c.nearest(self.what, range, range, |c, v| c.hostile_to(v.entity) && c.targeting(v, range, must_see) && pick(c, v)).map(|v| v.entity)
    }
    /// `this.target = …; super.start()`
    pub fn start_with(&mut self, c: &mut GoalCtx, t: EntityRef) {
        self.found = Some(t);
        self.start(c);
    }
}

impl GoalBehaviour for NearestAttackableTargetGoal {
    fn flags(&self) -> Flags {
        Flags::TARGET
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if c.random_int(self.interval) != 0 {
            return false;
        }
        // `targetConditions` 不管 `mustSee` 都要看得见；`mustSee` 只管盯上以后看不见了放不放弃。
        // 先问挑不挑它再看视线，和 `TargetingConditions.test` 一样：看视线贵
        let range = self.base.follow_distance(c);
        let pick = self.selector;
        self.found = c.nearest(self.what, range, range, |c, v| c.hostile_to(v.entity) && pick.is_none_or(|f| f(c, v)) && c.targeting(v, range, true)).map(|v| v.entity);
        self.found.is_some()
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        self.base.can_continue_to_use(c)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.set_target(self.found);
        self.base.start();
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        self.base.stop(c);
    }
}

/// `HurtByTargetGoal`
pub struct HurtByTargetGoal {
    ignore: Vec<TargetType>,
    /// `setAlertOthers()`
    alert_others: bool,
    stamp: Option<u32>,
    base: TargetGoal,
}

impl HurtByTargetGoal {
    /// `ignore` 是实体类型的全名（`toIgnoreDamage`）。
    pub fn new(ignore: &[&str]) -> Self {
        Self { ignore: ignore.iter().map(|n| TargetType::named(n)).collect(), alert_others: false, stamp: None, base: TargetGoal::new(true) }
    }
}

impl GoalBehaviour for HurtByTargetGoal {
    fn flags(&self) -> Flags {
        Flags::TARGET
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        let Some((by, _)) = c.last_hurt_by().filter(|h| Some(h.1) != self.stamp) else { return false };
        let ignored = self.ignore.iter().any(|&what| match (by, what) {
            (EntityRef::Human(_), TargetType::Player) => true,
            (EntityRef::Mob(_), TargetType::Mob(k)) => c.kind_of(by) == Some(k),
            _ => false,
        });
        if by.is_player() && c.universal_anger() {
            return false;
        }
        // HURT_BY_TARGETING：不看距离（range 是 -1）和看不看得见
        !ignored && c.hostile_to(by)
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        self.base.can_continue_to_use(c)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        let Some((by, stamp)) = c.last_hurt_by() else { return };
        c.set_target(Some(by));
        (self.base.target, self.stamp, self.base.memory) = (Some(by), Some(stamp), 300);
        if self.alert_others {
            c.alert_others_if(by, |_| true);
        }
        self.base.start();
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        self.base.stop(c);
    }
}
