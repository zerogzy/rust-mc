//! 末影人。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/Enderman.java、world/entity/NeutralMob.java、
//! world/entity/ai/goal/target/ResetUniversalAngerTargetGoal.java
//! 改动：恼怒记还剩几刻，不记到哪一刻为止；没做的见变更的 debt.md。

use modapi::{
    Attribute, AttributeModifier, AttributeSupplier, Cause, DVec3, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, EntityView, Flags, Goal, GoalBehaviour, GoalCtx, Heightmap, IVec3, Identifier, MeleeAttackGoal,
    MobCategory, ModifierOperation, NearestAttackableTargetGoal, Operation, Registrar, Sounds, SpawnPlacementType, Stack,
    serde_json::{self, Value},
};

const SOUNDS: Sounds = Sounds { ambient: "minecraft:entity.enderman.ambient", baby_ambient: "", hurt: "minecraft:entity.enderman.hurt", death: "minecraft:entity.enderman.death" };

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EndermanData {
    /// 手里抱着的方块（`carriedBlockState`）。
    pub carried: Option<modapi::BlockId>,
    /// 张着嘴（`isCreepy`）。
    pub creepy: bool,
    /// 被人盯过（`hasBeenStaredAt`）。
    pub stared_at: bool,
    /// 还要恼怒几刻，对谁（`persistentAngerEndTime`、`persistentAngerTarget`）。
    pub anger: i32,
    pub angry_at: Option<EntityRef>,
    target_change_time: u32,
    /// 下一次能响盯人声是第几刻（`lastStareSound + 400`）。
    next_stare_sound: u32,
}

fn data(c: &mut GoalCtx, f: impl FnOnce(&mut EndermanData)) {
    if let Some(d) = c.data_mut::<EndermanData>() {
        f(d);
    }
}

fn get<R: Default>(c: &GoalCtx, f: impl FnOnce(&EndermanData) -> R) -> R {
    c.data::<EndermanData>().map(f).unwrap_or_default()
}

fn attacking() -> Identifier {
    Identifier::of("minecraft", "attacking").expect("原版的名字")
}

/// `setTarget` 里 `super` 后面的：有了目标就张嘴、跑快。
fn on_set_target(c: &mut GoalCtx, target: Option<EntityRef>) {
    if target.is_none() {
        data(c, |d| (d.target_change_time, d.creepy, d.stared_at) = (0, false, false));
        c.remove_modifier(Attribute::MovementSpeed, attacking());
        return;
    }
    let (now, was) = (c.tick_count(), get(c, |d| d.creepy));
    data(c, |d| (d.target_change_time, d.creepy) = (now, true));
    if !was {
        c.add_modifier(Attribute::MovementSpeed, AttributeModifier { id: attacking(), amount: 0.15f32 as f64, operation: ModifierOperation::AddValue }, false);
        // onSyncedDataUpdated(DATA_CREEPY)：被盯出来的才响，400 刻一次
        if get(c, |d| d.stared_at && now >= d.next_stare_sound) {
            data(c, |d| d.next_stare_sound = now + 400);
            let at = c.eye_position();
            c.play_sound_at(at, "minecraft:entity.enderman.stare", 2.5, 1.0);
        }
    }
}

// ---- NeutralMob ----

/// `isAngryAt`
fn is_angry_at(c: &GoalCtx, e: EntityRef) -> bool {
    let (anger, at) = get(c, |d| (d.anger, d.angry_at));
    c.can_attack(e) && (at == Some(e) || e.is_player() && at.is_none() && anger > 0 && c.universal_anger())
}

/// `startPersistentAngerTimer`：20 到 39 秒。
fn start_anger(c: &mut GoalCtx) {
    let n = 400 + c.random_int(381);
    data(c, |d| d.anger = n);
}

/// `stopBeingAngry`
fn stop_being_angry(c: &mut GoalCtx) {
    c.forget_last_hurt_by();
    data(c, |d| (d.anger, d.angry_at) = (0, None));
    c.set_target(None);
}

/// `updatePersistentAnger(level, true)`，在 `aiStep` 开头。
fn tick(c: &mut GoalCtx) {
    data(c, |d| d.anger = (d.anger - 1).max(0));
    let was = get(c, |d| d.angry_at);
    let target = c.target();
    if let Some(e) = was
        && !e.is_player()
        && c.entity(e).is_none()
    {
        return stop_being_angry(c);
    }
    if let Some(t) = target {
        data(c, |d| d.angry_at = Some(t));
        start_anger(c);
    }
    let Some(e) = was else { return };
    let calm = get(c, |d| d.anger) == 0 && target.is_none();
    if calm || e.is_player() && c.entity(e).is_some() && !c.can_attack(e) {
        stop_being_angry(c);
    }
}

// ---- 传送 ----

fn bad_floor(id: modapi::BlockId) -> bool {
    let r = modapi::reg();
    r.tag(id, "enderman_does_not_teleport_to") || r.tag(id, "dangerous_for_teleportation") || r.state(id).fluid != 0
}

/// `teleport(x, y, z)`
fn teleport_to(c: &mut GoalCtx, to: DVec3) -> bool {
    let (from, old) = (c.position(), c.old_position());
    if !c.random_teleport(to, &bad_floor) {
        return false;
    }
    c.teleport_trail(from);
    c.play_sound_at(old, "minecraft:entity.enderman.teleport", 1.0, 1.0);
    c.play_sound("minecraft:entity.enderman.teleport", 1.0, 1.0);
    true
}

fn spread(c: &mut GoalCtx) -> f64 {
    c.random_float() as f64 - 0.5
}

/// `teleport()`：四面、上下各 32 格里随便一处。
fn teleport(c: &mut GoalCtx) -> bool {
    if !c.mob().alive() {
        return false;
    }
    let d = DVec3::new(spread(c) * 64.0, (c.random_int(64) - 32) as f64, spread(c) * 64.0);
    let to = c.position() + d;
    teleport_to(c, to)
}

/// `teleportTowards`：朝它挪 16 格。
fn teleport_towards(c: &mut GoalCtx, e: EntityRef) -> bool {
    let Some(v) = c.entity(e) else { return false };
    let at = c.position();
    let middle = at + DVec3::Y * c.mob().height() * 0.5;
    let dir = (middle - v.eye).normalize_or_zero();
    let d = DVec3::new(spread(c) * 8.0, (c.random_int(16) - 8) as f64, spread(c) * 8.0);
    teleport_to(c, at + d - dir * 16.0)
}

/// `isBeingStaredBy`
fn is_being_stared_by(c: &GoalCtx, e: EntityRef) -> bool {
    c.helmet_of(e) != Some("carved_pumpkin") && c.is_looking_at_me(e, 0.025)
}

/// `customServerAiStep`：白天在露天，600 刻没换过目标就忘了它、走掉。
fn custom_server_ai_step(c: &mut GoalCtx) {
    if !c.is_bright_outside() || c.tick_count() < get(c, |d| d.target_change_time) + 600 {
        return;
    }
    let br = c.brightness();
    let here = c.position().floor().as_ivec3();
    if br > 0.5 && c.can_see_sky(here) && c.random_float() * 30.0 < (br - 0.4) * 2.0 {
        c.set_target(None);
        teleport(c);
    }
}

/// `hurtServer`：弹射物一律躲开，不受伤。
fn incoming_hurt(c: &mut GoalCtx, cause: Cause) -> bool {
    if !cause.is_projectile() {
        return true;
    }
    for _ in 0..64 {
        if teleport(c) {
            break;
        }
    }
    false
}

/// `hurtServer` 后一半：不是活物伤的，十回有九回传送走。死了把抱着的方块掉出来（`dropCustomDeathLoot`）。
fn after_hurt(c: &mut GoalCtx, _: Cause, by: Option<EntityRef>) {
    if c.mob().alive() {
        if by.is_none() && c.random_int(10) != 0 {
            teleport(c);
        }
        return;
    }
    // 用精准采集的斧头挖：能抱的方块掉的都是它自己
    let Some(item) = get(c, |d| d.carried).filter(|_| c.mob_drops()).and_then(|id| modapi::reg().item_id(id)) else { return };
    data(c, |d| d.carried = None);
    c.spawn_at_location(Stack::new(item, 1));
}

// ---- Goal ----

/// `EndermanFreezeWhenLookedAt`：16 格以内被目标盯着就站住。
#[derive(Default)]
struct FreezeWhenLookedAt(Option<EntityRef>);

impl GoalBehaviour for FreezeWhenLookedAt {
    fn flags(&self) -> Flags {
        Flags::JUMP | Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0 = c.target();
        let Some((e, v)) = self.0.filter(|e| e.is_player()).and_then(|e| Some((e, c.entity(e)?))) else { return false };
        v.pos.distance_squared(c.position()) <= 256.0 && is_being_stared_by(c, e)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.stop_navigation();
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        if let Some(v) = self.0.and_then(|e| c.entity(e)) {
            c.look_at(v.eye);
        }
    }
}

/// 在自己周围挑一格：水平正负 `wide`，往上 `up` 以内。
fn near(c: &mut GoalCtx, wide: f64, up: f64) -> IVec3 {
    let d = DVec3::new(c.random_float() as f64 * 2.0 * wide - wide, c.random_float() as f64 * up, c.random_float() as f64 * 2.0 * wide - wide);
    (c.position() + d).floor().as_ivec3()
}

/// `EndermanLeaveBlockGoal`
struct LeaveBlock;

impl GoalBehaviour for LeaveBlock {
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        get(c, |d| d.carried).is_some() && c.mob_griefing() && c.random_int(modapi::reduced_tick_delay(2000)) == 0
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        let pos = near(c, 1.0, 2.0);
        let Some(carried) = get(c, |d| d.carried) else { return };
        let (r, below) = (modapi::reg(), pos - IVec3::Y);
        let under = c.block(below);
        if c.block(pos) == modapi::AIR && under != modapi::AIR && r.block(under).name != "bedrock" && c.is_full_block(below) && c.can_survive(carried, pos) && c.no_entities_in(pos) {
            c.set_block(pos, carried);
            data(c, |d| d.carried = None);
        }
    }
}

/// `EndermanTakeBlockGoal`
struct TakeBlock;

impl GoalBehaviour for TakeBlock {
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        get(c, |d| d.carried).is_none() && c.mob_griefing() && c.random_int(modapi::reduced_tick_delay(20)) == 0
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        let pos = near(c, 2.0, 3.0);
        let state = c.block(pos);
        let r = modapi::reg();
        let here = c.position().floor();
        let from = DVec3::new(here.x + 0.5, pos.y as f64 + 0.5, here.z + 0.5);
        if state != modapi::AIR && r.tag(state, "enderman_holdable") && c.block_reachable(from, pos) {
            c.remove_block(pos);
            let carried = r.default_of(r.block(state).name);
            data(c, |d| d.carried = carried);
        }
    }
}

/// `EndermanLookForPlayerGoal`：谁盯着它看，过 5 刻就去打谁。
struct LookForPlayer {
    base: NearestAttackableTargetGoal,
    pending: Option<EntityRef>,
    target: Option<EntityRef>,
    aggro_time: i32,
    teleport_time: i32,
}

impl Default for LookForPlayer {
    fn default() -> Self {
        Self { base: NearestAttackableTargetGoal::new("minecraft:player", false), pending: None, target: None, aggro_time: 0, teleport_time: 0 }
    }
}

/// `isAngerInducing`
fn is_anger_inducing(c: &GoalCtx, e: EntityRef) -> bool {
    is_being_stared_by(c, e) || is_angry_at(c, e)
}

impl GoalBehaviour for LookForPlayer {
    fn flags(&self) -> Flags {
        Flags::TARGET
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        self.pending = self.base.find_nearest(c, true, |c, v: &EntityView| is_anger_inducing(c, v.entity));
        self.pending.is_some()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        (self.aggro_time, self.teleport_time) = (self.adjusted_tick_delay(5), 0);
        data(c, |d| d.stared_at = true);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        (self.pending, self.target) = (None, None);
        self.base.stop(c);
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        if let Some(e) = self.pending {
            if !is_anger_inducing(c, e) {
                return false;
            }
            c.face_entity(e, 10.0);
            return true;
        }
        // forCombat().ignoreLineOfSight()：打得着就行，不看距离
        self.target.is_some_and(|e| c.can_attack(e)) || self.base.can_continue_to_use(c)
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        if c.target().is_none() {
            self.target = None;
        }
        if let Some(e) = self.pending {
            self.aggro_time -= 1;
            if self.aggro_time <= 0 {
                (self.target, self.pending) = (Some(e), None);
                self.base.start_with(c, e);
            }
            return;
        }
        let Some((e, v)) = self.target.and_then(|e| Some((e, c.entity(e)?))) else { return };
        let d2 = v.pos.distance_squared(c.position());
        if is_being_stared_by(c, e) {
            if d2 < 16.0 {
                teleport(c);
            }
            self.teleport_time = 0;
        } else if d2 > 256.0 {
            let due = self.teleport_time >= self.adjusted_tick_delay(30);
            self.teleport_time += 1;
            if due && teleport_towards(c, e) {
                self.teleport_time = 0;
            }
        }
    }
}

/// `ResetUniversalAngerTargetGoal(this, false)`：规则 `universal_anger` 开着时，被玩家打了就对所有玩家恼怒。
#[derive(Default)]
struct ResetUniversalAnger(Option<u32>);

impl GoalBehaviour for ResetUniversalAnger {
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.universal_anger() && c.last_hurt_by().is_some_and(|(e, at)| e.is_player() && self.0.is_none_or(|t| at > t))
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.0 = c.last_hurt_by().map(|h| h.1);
        stop_being_angry(c);
        start_anger(c);
    }
}

fn state_name(id: Option<modapi::BlockId>) -> Option<String> {
    id.map(|id| modapi::reg().full_id(id))
}

fn state_of(name: &str) -> Option<modapi::BlockId> {
    modapi::reg().parse(name).filter(|&id| id != modapi::AIR && modapi::reg().as_block(id).is_some())
}

/// `BlockState.CODEC`：`{Name, Properties}`，属性只写和默认值不同的。
fn state_json(id: modapi::BlockId) -> Value {
    let full = modapi::reg().full_id(id);
    let (name, props) = full.split_once('[').unwrap_or((&full, ""));
    let props: serde_json::Map<String, Value> = props.trim_end_matches(']').split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), v.into())).collect();
    let mut out = serde_json::Map::new();
    out.insert("Name".into(), name.into());
    if !props.is_empty() {
        out.insert("Properties".into(), props.into());
    }
    out.into()
}

fn state_of_json(v: &Value) -> Option<modapi::BlockId> {
    let name = v.get("Name")?.as_str()?;
    let mut props = v.get("Properties").and_then(Value::as_object).into_iter().flatten().filter_map(|(k, v)| Some(format!("{k}={}", v.as_str()?))).collect::<Vec<_>>();
    // 这种方块没有的属性不算（`/data merge` 换方块时会留下原来那块的）
    props.retain(|p| state_of(&format!("{name}[{p}]")).is_some());
    if props.is_empty() { state_of(name) } else { state_of(&format!("{name}[{}]", props.join(","))) }
}

/// 客户端每刻两颗传送门粒子（`aiStep`）。
fn client_tick(m: &modapi::Mob, random: &mut dyn FnMut() -> f64, put: &mut dyn FnMut(modapi::ParticleCmd)) {
    let portal = Identifier::of("minecraft", "portal").expect("原版的名字");
    for _ in 0..2 {
        let at = m.pos + DVec3::new((random() - 0.5) * m.width(), random() * m.height() - 0.25, (random() - 0.5) * m.width());
        let v = DVec3::new((random() - 0.5) * 2.0, -random(), (random() - 0.5) * 2.0);
        if let modapi::Cmd::Particles(p) = modapi::Cmd::add_particle(portal, at, v) {
            put(p);
        }
    }
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let class = EntityClass::monster()
        .goal(0, Goal::Float)
        .goal(1, Goal::Custom { name: "EndermanFreezeWhenLookedAt", new: || Box::new(FreezeWhenLookedAt::default()) })
        .goal(2, Goal::Custom { name: "MeleeAttackGoal", new: || Box::new(MeleeAttackGoal::new(1.0, false)) })
        .goal(7, Goal::WaterAvoidingRandomStroll { speed: 1.0 })
        .goal(8, Goal::LookAtPlayer { distance: 8.0 })
        .goal(8, Goal::RandomLookAround)
        .goal(10, Goal::Custom { name: "EndermanLeaveBlockGoal", new: || Box::new(LeaveBlock) })
        .goal(11, Goal::Custom { name: "EndermanTakeBlockGoal", new: || Box::new(TakeBlock) })
        .target_goal(1, Goal::Custom { name: "EndermanLookForPlayerGoal", new: || Box::new(LookForPlayer::default()) })
        .target_goal(2, Goal::HurtByTarget { ignore: &[], alert_others: false })
        .target_goal(4, Goal::Custom { name: "ResetUniversalAngerTargetGoal", new: || Box::new(ResetUniversalAnger::default()) })
        .fields(
            EntityFields::of(EndermanData::default)
                .save(|d, out| {
                    if let Some(id) = d.carried {
                        out.insert("carriedBlockState".into(), state_json(id));
                    }
                    out.insert("AngerTime".into(), d.anger.into());
                })
                .read(|d, input| {
                    d.carried = input.get("carriedBlockState").and_then(state_of_json);
                    d.anger = input.get("AngerTime").and_then(Value::as_i64).unwrap_or(0) as i32;
                })
                .sync(
                    |d, out| {
                        out.push(d.creepy as u8);
                        out.extend(state_name(d.carried).unwrap_or_default().into_bytes());
                    },
                    |d, b| {
                        let Some((&creepy, name)) = b.split_first() else { return };
                        d.creepy = creepy != 0;
                        d.carried = std::str::from_utf8(name).ok().filter(|n| !n.is_empty()).and_then(state_of);
                    },
                ),
        )
        .walk_target_value(|_| 0.0)
        .tick(tick)
        .custom_server_ai_step(custom_server_ai_step)
        .on_set_target(on_set_target)
        .incoming_hurt(incoming_hurt)
        .after_hurt(after_hurt)
        .sensitive_to_water()
        .custom_persistence(|m| m.data::<EndermanData>().is_some_and(|d| d.carried.is_some()))
        .client_tick(client_tick)
        .ambient_sound(|m, _| if m.data::<EndermanData>().is_some_and(|d| d.creepy) { "minecraft:entity.enderman.scream" } else { SOUNDS.ambient })
        .sounds(SOUNDS)
        .never_baby();
    let attributes = AttributeSupplier::monster()
        .add(Attribute::MaxHealth, 40.0)
        .add(Attribute::MovementSpeed, 0.3f32 as f64)
        .add(Attribute::AttackDamage, 7.0)
        .add(Attribute::FollowRange, 64.0)
        .add(Attribute::Other("minecraft:step_height"), 1.0);
    let key = crate::mob(r, "enderman", EntityTypeBuilder::of(class, MobCategory::Monster).sized(0.6, 2.9).eye_height(2.55).client_tracking_range(8), attributes);
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, modapi::check_monster_spawn_rules, Operation::And);
    key
}
