//! 鳕鱼、鲑鱼、热带鱼、河豚。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/animal/fish/{WaterAnimal,AbstractFish,AbstractSchoolingFish,Cod,Salmon,TropicalFish,Pufferfish}.java、
//! world/entity/ai/goal/{RandomSwimmingGoal,FollowFlockLeaderGoal}.java
//! 改动：四种共用一份字段；鱼桶没做，见变更的 debt.md。

use modapi::{
    Attribute, AttributeSupplier, Cause, DVec3, Effect, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, Flags, Goal, GoalBehaviour, GoalCtx, Heightmap, Kind, Mob, MobCategory, MobEffectInstance, Operation,
    Registrar, Sounds, SpawnCtx, SpawnFinish, SpawnPlacementType, reduced_tick_delay,
    serde_json::{Map, Value},
};

/// 几种鱼自己的字段，各用各的。
#[derive(Clone, Debug, PartialEq)]
pub struct FishData {
    /// `Mob.speed`：移动控制慢慢加上去的速度。
    speed: f32,
    /// `getAirSupply`：离了水每刻少 1。
    pub air: i32,
    /// `FROM_BUCKET`：桶里倒出来的不消失。
    pub from_bucket: bool,
    /// 跟着哪条鱼（`leader`）、自己带着几条（`schoolSize`，算上自己）。
    pub leader: Option<u32>,
    pub school: i32,
    /// 鲑鱼的大小（0、1、2）；热带鱼的花纹和颜色（`packVariant`）。
    pub variant: i32,
    /// 河豚鼓到哪一档，鼓了多久、瘪了多久。
    pub puff: i32,
    inflate: i32,
    deflate: i32,
}

impl Default for FishData {
    fn default() -> Self {
        Self { speed: 0.0, air: 300, from_bucket: false, leader: None, school: 1, variant: 0, puff: 0, inflate: 0, deflate: 0 }
    }
}

fn data(c: &mut GoalCtx, f: impl FnOnce(&mut FishData)) {
    if let Some(d) = c.data_mut::<FishData>() {
        f(d);
    }
}

fn get<R: Default>(c: &GoalCtx, f: impl FnOnce(&FishData) -> R) -> R {
    c.data::<FishData>().map(f).unwrap_or_default()
}

fn own(m: &Mob) -> Option<&FishData> {
    m.data()
}

// ---- WaterAnimal ----

/// `handleAirSupply`：离了水 300 刻以后每秒憋一口。返回还剩多少气。
pub(crate) fn handle_air_supply(c: &mut GoalCtx, air: i32) -> i32 {
    if c.in_water() {
        return 300;
    }
    if air - 1 > -20 {
        return air - 1;
    }
    c.hurt_self(Cause::Drown, 2.0);
    0
}

/// `checkSurfaceWaterAnimalSpawnRules`
pub(crate) fn check_surface_water_animal_spawn_rules(c: &SpawnCtx) -> bool {
    let sea = c.sea_level();
    (sea - 13..=sea).contains(&c.pos.y) && in_deep_water(c)
}

/// 脚下是水、头上是水方块。
fn in_deep_water(c: &SpawnCtx) -> bool {
    let r = modapi::reg();
    let below = c.block(c.pos - modapi::IVec3::Y);
    r.state(below).fluid != 0 && !r.state(below).lava() && r.block(c.block(c.pos + modapi::IVec3::Y)).name == "water"
}

/// `checkTropicalFishSpawnRules`：红树林沼泽、繁茂洞穴里多深都行。
fn check_tropical_fish_spawn_rules(c: &SpawnCtx) -> bool {
    in_deep_water(c) && c.biome_is("#minecraft:allows_tropical_fish_spawns_at_any_height") || check_surface_water_animal_spawn_rules(c)
}

// ---- AbstractFish ----

/// 在岸上扑腾的声音（`getFlopSound`）。
fn flop_sound(kind: Kind) -> &'static str {
    match kind.spec().name {
        "minecraft:cod" => "minecraft:entity.cod.flop",
        "minecraft:salmon" => "minecraft:entity.salmon.flop",
        "minecraft:pufferfish" => "minecraft:entity.puffer_fish.flop",
        _ => "minecraft:entity.tropical_fish.flop",
    }
}

/// `aiStep` 和 `baseTick` 里 `super` 之前的：扑腾、憋气、数一数还有没有同伴。
fn tick(c: &mut GoalCtx) {
    if !c.in_water() && c.mob().on_ground {
        let (x, z) = (c.random_float() * 2.0 - 1.0, c.random_float() * 2.0 - 1.0);
        c.set_delta_movement(c.delta_movement() + DVec3::new((x * 0.05) as f64, 0.4, (z * 0.05) as f64));
        c.leave_ground();
        let name = flop_sound(c.mob().kind);
        c.play_own_sound(name);
    }
    let air = get(c, |d| d.air);
    let air = handle_air_supply(c, air);
    data(c, |d| d.air = air);
    if get(c, |d| d.school) > 1 && c.random_int(200) == 1 {
        let kind = c.mob().kind;
        if !c.mobs_near(8.0).iter().any(|o| o.1 == kind) {
            data(c, |d| d.school = 1);
        }
    }
}

/// `FishMoveControl.tick`
fn move_control(c: &mut GoalCtx, wanted: Option<(DVec3, f64)>) {
    if c.is_eye_in_water() {
        c.set_delta_movement(c.delta_movement() + DVec3::Y * 0.005);
    }
    let Some((to, modifier)) = wanted else {
        data(c, |d| d.speed = 0.0);
        return c.set_travel(0.0, 0.0);
    };
    let target = (modifier * c.attribute_value(Attribute::MovementSpeed)) as f32;
    let was = get(c, |d| d.speed);
    let speed = was + 0.125 * (target - was);
    data(c, |d| d.speed = speed);
    let d = to - c.position();
    if d.y != 0.0 {
        c.set_delta_movement(c.delta_movement() + DVec3::Y * speed as f64 * (d.y / d.length()) * 0.1);
    }
    if d.x != 0.0 || d.z != 0.0 {
        let yaw = d.z.atan2(d.x).to_degrees() as f32 - 90.0;
        c.turn_body(yaw, 90.0);
    }
    // setSpeed 同时设了速度和往前的输入
    c.set_travel(speed, speed);
}

/// `travelInWater`；不在水里照引擎的走。
fn travel(c: &mut GoalCtx) -> bool {
    if !c.in_water() {
        return false;
    }
    let forward = get(c, |d| d.speed) as f64 * 0.98;
    c.move_relative(0.01, forward);
    c.move_self();
    let sink = if c.target().is_none() { 0.005 } else { 0.0 };
    c.set_delta_movement(c.delta_movement() * 0.9 - DVec3::Y * sink);
    true
}

/// 这条鱼跟着的那条还活着（`isFollower`）。
fn is_follower(c: &GoalCtx, d: &FishData) -> bool {
    d.leader.is_some_and(|l| l == c.mob().id || c.entity(EntityRef::Mob(l)).is_some())
}

/// `AbstractFish.FishSwimGoal`：跟着别人的不自己乱游。
#[derive(Default)]
struct FishSwimGoal(DVec3);

impl GoalBehaviour for FishSwimGoal {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if c.data::<FishData>().is_some_and(|d| is_follower(c, d)) || c.no_action_time() >= 100 || c.random_int(reduced_tick_delay(40)) != 0 {
            return false;
        }
        let Some(to) = c.random_swimmable_pos(10, 7) else { return false };
        self.0 = to;
        true
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.move_to(self.0, 1.0);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        c.stop_navigation();
    }
}

/// `FollowFlockLeaderGoal`；`max` 是一群最多几条（`getMaxSchoolSize`）。
struct FollowFlockLeaderGoal {
    max: i32,
    recalc: i32,
    /// 还没抽第一次是 None（原版一造出来就抽）。
    next_start: Option<i32>,
}

fn next_start_tick(c: &mut GoalCtx) -> i32 {
    reduced_tick_delay(200 + c.random_int(200) % 20)
}

impl GoalBehaviour for FollowFlockLeaderGoal {
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        let Some(me) = c.data::<FishData>().cloned() else { return false };
        if me.school > 1 {
            return false;
        }
        if is_follower(c, &me) {
            return true;
        }
        let left = match self.next_start {
            Some(n) => n,
            None => next_start_tick(c),
        };
        if left > 0 {
            self.next_start = Some(left - 1);
            return false;
        }
        self.next_start = Some(next_start_tick(c));
        let (id, kind) = (c.mob().id, c.mob().kind);
        // 附近能带的、没跟着谁的（自己两样都算不上带头的，但没跟着谁）
        let near: Vec<(u32, FishData)> = c.mobs_near(8.0).into_iter().filter(|o| o.1 == kind).filter_map(|o| Some((o.0, own(c.other(o.0)?)?.clone()))).collect();
        let can_be_followed = |d: &FishData| d.school > 1 && d.school < self.max;
        let (leader, size) = near.iter().find(|o| can_be_followed(&o.1)).map_or((id, me.school), |o| (o.0, o.1.school));
        let free = near.iter().filter(|o| !is_follower(c, &o.1)).map(|o| o.0).chain([id]);
        let join: Vec<u32> = free.take((self.max - size).max(0) as usize).filter(|&f| f != leader).collect();
        for &f in &join {
            fish_mut(c, f, |d| d.leader = Some(leader));
        }
        fish_mut(c, leader, |d| d.school += join.len() as i32);
        join.contains(&id)
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        let Some(l) = get(c, |d| d.leader) else { return false };
        c.entity(EntityRef::Mob(l)).is_some_and(|v| v.pos.distance_squared(c.position()) <= 121.0)
    }
    fn start(&mut self, _: &mut GoalCtx) {
        self.recalc = 0;
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        if let Some(l) = get(c, |d| d.leader) {
            fish_mut(c, l, |d| d.school -= 1);
        }
        data(c, |d| d.leader = None);
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.recalc -= 1;
        if self.recalc > 0 {
            return;
        }
        self.recalc = self.adjusted_tick_delay(10);
        if let Some(v) = get(c, |d| d.leader).and_then(|l| c.entity(EntityRef::Mob(l))) {
            c.move_to(v.pos, 1.0);
        }
    }
}

/// 改自己或者另一条鱼的字段。
fn fish_mut(c: &mut GoalCtx, id: u32, f: impl FnOnce(&mut FishData)) {
    if id == c.mob().id {
        return data(c, f);
    }
    if let Some(d) = c.other_mut(id).and_then(|m| m.data_mut::<FishData>()) {
        f(d);
    }
}

/// 一群共用的：带头的，热带鱼还有花色（`SchoolSpawnGroupData`、`TropicalFishGroupData`）。
struct SchoolGroup {
    leader: u32,
    variant: Option<i32>,
}

/// `AbstractSchoolingFish.finalizeSpawn`：第一条带头，后面的都跟着它。返回这一群的花色。
fn join_school(c: &mut SpawnFinish) -> Option<i32> {
    let id = c.mob().id;
    let Some((leader, variant)) = c.group.as_ref().and_then(|g| g.downcast_ref::<SchoolGroup>()).map(|g| (g.leader, g.variant)) else {
        *c.group = Some(Box::new(SchoolGroup { leader: id, variant: None }));
        return None;
    };
    if let Some(d) = c.mob_mut().data_mut::<FishData>() {
        d.leader = Some(leader);
    }
    if let Some(d) = c.other_mut(leader).and_then(|m| m.data_mut::<FishData>()) {
        d.school += 1;
    }
    variant
}

fn set_variant(c: &mut SpawnFinish, v: i32) {
    if let Some(d) = c.mob_mut().data_mut::<FishData>() {
        d.variant = v;
    }
}

// ---- 鲑鱼 ----

/// `Salmon.Variant`：名字、个头。
pub const SALMON: [(&str, f64); 3] = [("small", 0.5), ("medium", 1.0), ("large", 1.5)];

fn salmon_size(d: &FishData) -> usize {
    d.variant.clamp(0, 2) as usize
}

fn finalize_salmon(c: &mut SpawnFinish) {
    let size = match c.random_int(95) {
        n if n < 30 => 0,
        n if n < 80 => 1,
        _ => 2,
    };
    set_variant(c, size);
    join_school(c);
}

// ---- 热带鱼 ----

/// `TropicalFish.Pattern`：名字、`packedId`（低 8 位是大小两种身子，再往上是第几张花纹）。
pub const PATTERNS: [(&str, i32); 12] = [
    ("kob", 0),
    ("sunstreak", 1 << 8),
    ("snooper", 2 << 8),
    ("dasher", 3 << 8),
    ("brinely", 4 << 8),
    ("spotty", 5 << 8),
    ("flopper", 1),
    ("stripey", 1 | 1 << 8),
    ("glitter", 1 | 2 << 8),
    ("blockfish", 1 | 3 << 8),
    ("betty", 1 | 4 << 8),
    ("clayfish", 1 | 5 << 8),
];
const KOB: i32 = PATTERNS[0].1;
const SUNSTREAK: i32 = PATTERNS[1].1;
const SNOOPER: i32 = PATTERNS[2].1;
const DASHER: i32 = PATTERNS[3].1;
const BRINELY: i32 = PATTERNS[4].1;
const SPOTTY: i32 = PATTERNS[5].1;
const FLOPPER: i32 = PATTERNS[6].1;
const STRIPEY: i32 = PATTERNS[7].1;
const GLITTER: i32 = PATTERNS[8].1;
const BLOCKFISH: i32 = PATTERNS[9].1;
const BETTY: i32 = PATTERNS[10].1;
const CLAYFISH: i32 = PATTERNS[11].1;

// `DyeColor` 的编号
const WHITE: i32 = 0;
const ORANGE: i32 = 1;
const LIGHT_BLUE: i32 = 3;
const YELLOW: i32 = 4;
const LIME: i32 = 5;
const PINK: i32 = 6;
const GRAY: i32 = 7;
const CYAN: i32 = 9;
const PURPLE: i32 = 10;
const BLUE: i32 = 11;
const RED: i32 = 14;

/// `COMMON_VARIANTS`：花纹、底色、花纹的颜色。
pub const COMMON_VARIANTS: [(i32, i32, i32); 22] = [
    (STRIPEY, ORANGE, GRAY),
    (FLOPPER, GRAY, GRAY),
    (FLOPPER, GRAY, BLUE),
    (CLAYFISH, WHITE, GRAY),
    (SUNSTREAK, BLUE, GRAY),
    (KOB, ORANGE, WHITE),
    (SPOTTY, PINK, LIGHT_BLUE),
    (BLOCKFISH, PURPLE, YELLOW),
    (CLAYFISH, WHITE, RED),
    (SPOTTY, WHITE, YELLOW),
    (GLITTER, WHITE, GRAY),
    (CLAYFISH, WHITE, ORANGE),
    (DASHER, CYAN, PINK),
    (BRINELY, LIME, LIGHT_BLUE),
    (BETTY, RED, WHITE),
    (SNOOPER, GRAY, RED),
    (BLOCKFISH, RED, WHITE),
    (FLOPPER, WHITE, YELLOW),
    (KOB, RED, WHITE),
    (SUNSTREAK, GRAY, WHITE),
    (DASHER, CYAN, YELLOW),
    (FLOPPER, YELLOW, YELLOW),
];

/// `packVariant`
pub fn pack_variant((pattern, base, color): (i32, i32, i32)) -> i32 {
    pattern & 0xFFFF | (base & 0xFF) << 16 | (color & 0xFF) << 24
}

/// `getPattern`、`getBaseColor`、`getPatternColor`；认不出的花纹是 `KOB`。
pub fn unpack_variant(v: i32) -> (i32, i32, i32) {
    let pattern = PATTERNS.iter().map(|p| p.1).find(|&p| p == v & 0xFFFF).unwrap_or(KOB);
    (pattern, v >> 16 & 0xFF, v >> 24 & 0xFF)
}

fn finalize_tropical(c: &mut SpawnFinish) {
    let v = match join_school(c) {
        Some(v) => v,
        None if (c.random_float() as f64) < 0.9 => {
            let v = pack_variant(COMMON_VARIANTS[c.random_int(COMMON_VARIANTS.len() as i32) as usize]);
            if let Some(g) = c.group.as_mut().and_then(|g| g.downcast_mut::<SchoolGroup>()) {
                *g = SchoolGroup { leader: c.mob().id, variant: Some(v) };
            }
            v
        }
        None => pack_variant((PATTERNS[c.random_int(12) as usize].1, c.random_int(16), c.random_int(16))),
    };
    set_variant(c, v);
}

// ---- 河豚 ----

/// 标签 `not_scary_for_pufferfish`：靠近了也不鼓。
const NOT_SCARY: [&str; 14] = [
    "turtle", "guardian", "elder_guardian", "cod", "pufferfish", "salmon", "tropical_fish", "dolphin", "squid", "glow_squid", "tadpole", "nautilus", "zombie_nautilus", "sulfur_cube",
];

fn scary(kind: Kind) -> bool {
    let name = kind.spec().name;
    !NOT_SCARY.contains(&name.strip_prefix("minecraft:").unwrap_or(name))
}

fn puffer_tick(c: &mut GoalCtx) {
    let (state, inflate, deflate) = get(c, |d| (d.puff, d.inflate, d.deflate));
    let (up, down) = ("minecraft:entity.puffer_fish.blow_up", "minecraft:entity.puffer_fish.blow_out");
    let next = if inflate > 0 {
        data(c, |d| d.inflate += 1);
        match state {
            0 => Some((1, up)),
            1 if inflate > 40 => Some((2, up)),
            _ => None,
        }
    } else if state != 0 {
        data(c, |d| d.deflate += 1);
        match state {
            2 if deflate > 60 => Some((1, down)),
            1 if deflate > 100 => Some((0, down)),
            _ => None,
        }
    } else {
        None
    };
    if let Some((state, sound)) = next {
        c.play_own_sound(sound);
        data(c, |d| d.puff = state);
    }
    tick(c);
}

/// `aiStep` 和 `playerTouch`：鼓着的时候碰着谁就扎谁一下。
fn puffer_touch(c: &mut GoalCtx) {
    let puff = get(c, |d| d.puff);
    if puff <= 0 || !c.mob().alive() {
        return;
    }
    let mobs = c.mobs_near(0.3).into_iter().filter(|o| scary(o.1)).map(|o| EntityRef::Mob(o.0));
    for e in mobs.chain(c.touching_players()).collect::<Vec<_>>() {
        if c.hurt_entity(e, (1 + puff) as f32) {
            c.add_effect_to(e, MobEffectInstance::new(Effect::Poison, 60 * puff, 0));
            c.play_sound_if_hurt(e, "minecraft:entity.puffer_fish.sting", 1.0, 1.0);
        }
    }
}

/// `PufferfishPuffGoal`：2 格以内有吓人的。
struct PuffGoal;

impl GoalBehaviour for PuffGoal {
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.players_near(2.0).is_empty() || c.mobs_near(2.0).iter().any(|o| scary(o.1))
    }
    fn start(&mut self, c: &mut GoalCtx) {
        data(c, |d| (d.inflate, d.deflate) = (1, 0));
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        data(c, |d| d.inflate = 0);
    }
}

// ---- 登记 ----

fn save(d: &FishData, out: &mut Map<String, Value>) {
    out.insert("FromBucket".into(), d.from_bucket.into());
    out.insert("Air".into(), d.air.into());
}

fn read(d: &mut FishData, input: &Map<String, Value>) {
    let int = |key: &str| input.get(key).and_then(Value::as_i64).map(|n| n as i32);
    d.from_bucket = input.get("FromBucket").and_then(|v| v.as_bool().or(v.as_i64().map(|n| n != 0))).unwrap_or(false);
    d.air = int("Air").unwrap_or(300);
}

fn int(input: &Map<String, Value>, key: &str) -> Option<i32> {
    input.get(key).and_then(Value::as_i64).map(|n| n as i32)
}

/// `AbstractFish.registerGoals` 和几样共用的。
fn abstract_fish(fields: impl Into<EntityFields>) -> EntityClass {
    EntityClass::monster()
        .goal(0, Goal::Panic { speed: 1.25, when: None })
        .goal(2, Goal::AvoidEntity { avoid: "minecraft:player", max_dist: 8.0, walk: 1.6, sprint: 1.4 })
        .goal(4, Goal::Custom { name: "FishSwimGoal", new: || Box::new(FishSwimGoal::default()) })
        .fields(fields)
        .walk_target_value(|_| 0.0)
        .tick(tick)
        .move_control(move_control)
        .travel(travel)
        .water_bound()
        .max_spawn_cluster(8)
        .custom_persistence(|m| own(m).is_some_and(|d| d.from_bucket))
        .not_leashable()
        .never_baby()
}

/// `AbstractSchoolingFish`；`max` 是一群最多几条。
fn schooling(class: EntityClass, max: u32) -> EntityClass {
    class
        .goal(5, Goal::CustomWith { name: "FollowFlockLeaderGoal", arg: max, new: |max| Box::new(FollowFlockLeaderGoal { max: max as i32, recalc: 0, next_start: None }) })
        .max_spawn_cluster(max as i32)
}

const fn sounds(ambient: &'static str, hurt: &'static str, death: &'static str) -> Sounds {
    Sounds { ambient, baby_ambient: "", hurt, death }
}

fn register(r: &mut Registrar, name: &str, class: EntityClass, [w, h, eye]: [f32; 3], rule: fn(&SpawnCtx) -> bool) -> EntityKey {
    let builder = EntityTypeBuilder::of(class, MobCategory::WaterAmbient).sized(w, h).eye_height(eye).client_tracking_range(4);
    let key = crate::mob(r, name, builder, AttributeSupplier::mob().add(Attribute::MaxHealth, 3.0));
    r.spawn_placement(key, SpawnPlacementType::InWater, Heightmap::MotionBlockingNoLeaves, rule, Operation::And);
    key
}

pub fn cod(r: &mut Registrar) -> EntityKey {
    let class = schooling(abstract_fish(EntityFields::of(FishData::default).save(save).read(read)), 8)
        .finalize_spawn(|c| {
            join_school(c);
        })
        .sounds(sounds("minecraft:entity.cod.ambient", "minecraft:entity.cod.hurt", "minecraft:entity.cod.death"));
    register(r, "cod", class, [0.5, 0.3, 0.195], check_surface_water_animal_spawn_rules)
}

pub fn salmon(r: &mut Registrar) -> EntityKey {
    let fields = EntityFields::of(|| FishData { variant: 1, ..FishData::default() })
        .save(|d, out| {
            save(d, out);
            out.insert("type".into(), SALMON[salmon_size(d)].0.into());
        })
        .read(|d, input| {
            read(d, input);
            d.variant = input.get("type").and_then(Value::as_str).and_then(|n| SALMON.iter().position(|s| s.0 == n)).unwrap_or(1) as i32;
        })
        .sync(|d, out| out.push(d.variant as u8), |d, b| d.variant = b.first().copied().unwrap_or(1) as i32);
    let class = schooling(abstract_fish(fields), 5)
        .dimensions_scale(|m| own(m).map_or(1.0, |d| SALMON[salmon_size(d)].1))
        .finalize_spawn(finalize_salmon)
        .sounds(sounds("minecraft:entity.salmon.ambient", "minecraft:entity.salmon.hurt", "minecraft:entity.salmon.death"));
    register(r, "salmon", class, [0.7, 0.4, 0.26], check_surface_water_animal_spawn_rules)
}

pub fn tropical_fish(r: &mut Registrar) -> EntityKey {
    let fields = EntityFields::of(FishData::default)
        .save(|d, out| {
            save(d, out);
            out.insert("Variant".into(), d.variant.into());
        })
        .read(|d, input| {
            read(d, input);
            d.variant = int(input, "Variant").unwrap_or(0);
        })
        .sync(|d, out| out.extend(d.variant.to_le_bytes()), |d, b| d.variant = b.try_into().map_or(0, i32::from_le_bytes));
    let class = schooling(abstract_fish(fields), 8)
        .finalize_spawn(finalize_tropical)
        .sounds(sounds("minecraft:entity.tropical_fish.ambient", "minecraft:entity.tropical_fish.hurt", "minecraft:entity.tropical_fish.death"));
    register(r, "tropical_fish", class, [0.5, 0.4, 0.26], check_tropical_fish_spawn_rules)
}

pub fn pufferfish(r: &mut Registrar) -> EntityKey {
    let fields = EntityFields::of(FishData::default)
        .save(|d, out| {
            save(d, out);
            out.insert("PuffState".into(), d.puff.into());
        })
        .read(|d, input| {
            read(d, input);
            d.puff = int(input, "PuffState").unwrap_or(0).min(2);
        })
        .sync(|d, out| out.push(d.puff as u8), |d, b| d.puff = b.first().copied().unwrap_or(0) as i32);
    let class = abstract_fish(fields)
        .goal(1, Goal::Custom { name: "PufferfishPuffGoal", new: || Box::new(PuffGoal) })
        .tick(puffer_tick)
        .ai_step(puffer_touch)
        .dimensions_scale(|m| match own(m).map_or(0, |d| d.puff) {
            0 => 0.5,
            1 => 0.7f32 as f64,
            _ => 1.0,
        })
        // 原版没给平常的叫声
        .sounds(sounds("", "minecraft:entity.puffer_fish.hurt", "minecraft:entity.puffer_fish.death"));
    register(r, "pufferfish", class, [0.7, 0.7, 0.455], check_surface_water_animal_spawn_rules)
}
