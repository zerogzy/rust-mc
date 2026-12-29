//! 史莱姆。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/cubemob/{AbstractCubeMob,Slime}.java
//! 改动：移动控制（`CubeMobMoveControl`）的字段并进 `SlimeData`；没做的见变更的 debt.md。

use modapi::{
    Attribute, AttributeSupplier, Cmd, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, Flags, Goal, GoalBehaviour, GoalCtx, Heightmap, Identifier, Mob, MobCategory, Operation, ParticleCmd, Registrar, Sounds, SpawnCtx,
    SpawnFinish, SpawnPlacementType, reduced_tick_delay, serde_json::Value,
};
use std::f32::consts::PI;

/// `AbstractCubeMob` 的字段，后半是 `CubeMobMoveControl` 的。
#[derive(Clone, Debug, PartialEq)]
pub struct SlimeData {
    /// `ID_SIZE`
    pub size: i32,
    pub target_squish: f32,
    pub squish: f32,
    pub old_squish: f32,
    pub was_on_ground: bool,
    y_rot: f32,
    jump_delay: i32,
    aggressive: bool,
    /// 这一刻要往前挪（`Operation.MOVE_TO`）和速度倍数。
    wanted: Option<f64>,
}

impl Default for SlimeData {
    fn default() -> Self {
        Self { size: 1, target_squish: 0.0, squish: 0.0, old_squish: 0.0, was_on_ground: false, y_rot: 0.0, jump_delay: 0, aggressive: false, wanted: None }
    }
}

impl SlimeData {
    /// `Mth.lerp(partialTick, oSquish, squish)`
    pub fn squish_at(&self, partial: f32) -> f32 {
        self.old_squish + (self.squish - self.old_squish) * partial
    }
}

/// `getSize`
pub fn size(m: &Mob) -> i32 {
    m.data::<SlimeData>().map_or(1, |d| d.size)
}

/// `setSize(size, true)`：大小、血、速度、攻击都跟着变。
pub fn set_size(m: &mut Mob, size: i32) {
    if let Some(d) = m.data_mut::<SlimeData>() {
        d.size = size.clamp(1, 127);
    }
    apply_size(m);
    m.health = m.max_hp();
}

/// `setSize(getSize(), false)`：照大小换属性，血不动。
fn apply_size(m: &mut Mob) {
    let size = size(m);
    let n = size as f64;
    m.set_base_value(Attribute::MovementSpeed, (0.2f32 + 0.1 * size as f32) as f64);
    m.set_base_value(Attribute::MaxHealth, n * n);
    m.set_base_value(Attribute::AttackDamage, n);
}

fn data(c: &mut GoalCtx, f: impl FnOnce(&mut SlimeData)) {
    if let Some(d) = c.data_mut::<SlimeData>() {
        f(d);
    }
}

/// `canDealDamage`
fn can_deal_damage(c: &GoalCtx) -> bool {
    size(c.mob()) > 1 && c.is_effective_ai()
}

/// `CubeMobFloatGoal`
struct FloatGoal;

impl GoalBehaviour for FloatGoal {
    fn flags(&self) -> Flags {
        Flags::JUMP | Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.in_water()
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        if c.random_float() < 0.8 {
            c.jump_in_liquid();
        }
        data(c, |d| d.wanted = Some(1.2));
    }
}

/// `CubeMobAttackGoal`：朝着目标跳，过一阵子就烦了。
struct AttackGoal(i32);

impl GoalBehaviour for AttackGoal {
    fn flags(&self) -> Flags {
        Flags::LOOK
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.target().is_some_and(|t| c.can_attack(t))
    }
    fn start(&mut self, _: &mut GoalCtx) {
        self.0 = reduced_tick_delay(300);
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        if !self.can_use(c) {
            return false;
        }
        self.0 -= 1;
        self.0 > 0
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        if let Some(t) = c.target() {
            c.face_entity(t, 10.0);
        }
        let (yaw, angry) = (c.mob().yaw, can_deal_damage(c));
        data(c, |d| (d.y_rot, d.aggressive) = (yaw, angry));
    }
}

/// `CubeMobRandomDirectionGoal`
#[derive(Default)]
struct RandomDirectionGoal {
    degrees: f32,
    next: i32,
}

impl GoalBehaviour for RandomDirectionGoal {
    fn flags(&self) -> Flags {
        Flags::LOOK
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.target().is_none() && (c.mob().on_ground || c.in_water())
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.next -= 1;
        if self.next <= 0 {
            self.next = self.adjusted_tick_delay(40 + c.random_int(60));
            self.degrees = c.random_int(360) as f32;
        }
        data(c, |d| (d.y_rot, d.aggressive) = (self.degrees, false));
    }
}

/// `CubeMobKeepOnJumpingGoal`
struct KeepOnJumpingGoal;

impl GoalBehaviour for KeepOnJumpingGoal {
    fn flags(&self) -> Flags {
        Flags::JUMP | Flags::MOVE
    }
    fn can_use(&mut self, _: &mut GoalCtx) -> bool {
        true
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        data(c, |d| d.wanted = Some(1.0));
    }
}

/// `Slime.addTargetingGoals` 里找玩家的那条：上下差 4 格以内。
struct TargetGoal(modapi::NearestAttackableTargetGoal);

impl GoalBehaviour for TargetGoal {
    fn flags(&self) -> Flags {
        self.0.flags()
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0.can_use(c)
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        self.0.can_continue_to_use(c)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.0.start(c);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        self.0.stop(c);
    }
}

/// `random.nextFloat() - random.nextFloat()`
fn spread(c: &mut GoalCtx) -> f32 {
    c.random_float() - c.random_float()
}

/// 小的和大的声音不一样。
fn pick(c: &GoalCtx, small: &'static str, big: &'static str) -> &'static str {
    if size(c.mob()) <= 1 { small } else { big }
}

/// `getSoundVolume`
fn volume(m: &Mob) -> f32 {
    0.4 * size(m) as f32
}

/// `CubeMobMoveControl.tick`：转过去，到点了就跳一下。
fn move_control(c: &mut GoalCtx) {
    let Some((want, to, delay, angry)) = c.data::<SlimeData>().map(|d| (d.wanted, d.y_rot, d.jump_delay, d.aggressive)) else { return };
    let now = c.mob().yaw;
    let turn = (to - now + 180.0).rem_euclid(360.0) - 180.0;
    c.set_rot(now + turn.clamp(-90.0, 90.0));
    data(c, |d| d.wanted = None);
    let Some(k) = want else { return c.set_travel(0.0, 0.0) };
    let speed = (k * c.attribute_value(Attribute::MovementSpeed)) as f32;
    if !c.mob().on_ground {
        return c.set_travel(speed, speed);
    }
    if delay > 0 {
        data(c, |d| d.jump_delay = delay - 1);
        return c.set_travel(0.0, 0.0);
    }
    // getJumpDelay
    let next = c.random_int(20) + 10;
    data(c, |d| d.jump_delay = if angry { next / 3 } else { next });
    c.set_travel(speed, speed);
    c.jump_from_ground();
    let pitch = (spread(c) * 0.2 + 1.0) * if size(c.mob()) <= 1 { 1.4 } else { 0.8 };
    let sound = pick(c, "minecraft:entity.slime.jump_small", "minecraft:entity.slime.jump");
    c.play_sound(sound, volume(c.mob()), pitch);
}

/// `tick` 里 `super.tick()` 前面的一行。
fn tick(c: &mut GoalCtx) {
    data(c, |d| {
        d.old_squish = d.squish;
        d.squish += (d.target_squish - d.squish) * 0.5;
    });
}

/// `super.tick()` 后面的：落地压扁、溅黏液，起跳拉长；碰着玩家就打（`playerTouch`）。
fn after_tick(c: &mut GoalCtx) {
    let on_ground = c.mob().on_ground;
    let was = c.data::<SlimeData>().is_some_and(|d| d.was_on_ground);
    if on_ground && !was {
        let wide = c.mob().width() as f32 * 2.0;
        let at = c.position();
        let (particle, ball) = (Identifier::of("minecraft", "item").expect("原版的名字"), modapi::reg().item("slime_ball"));
        for _ in 0..(wide * 16.0).ceil() as i32 {
            let (dir, d) = (c.random_float() * PI * 2.0, c.random_float() * 0.5 + 0.5);
            let r = wide / 2.0 * d;
            let at = at + glam::DVec3::new((dir.sin() * r) as f64, 0.0, (dir.cos() * r) as f64);
            c.cmd(Cmd::Particles(ParticleCmd { particle, color: None, scale: 1.0, thing: ball, pos: at, count: 0, dist: glam::DVec3::ZERO, speed: 1.0 }));
        }
        let pitch = (spread(c) * 0.2 + 1.0) / 0.8;
        let sound = pick(c, "minecraft:entity.slime.squish_small", "minecraft:entity.slime.squish");
        c.play_sound(sound, volume(c.mob()), pitch);
    }
    data(c, |d| {
        if on_ground && !was {
            d.target_squish = -0.5;
        } else if !on_ground && was {
            d.target_squish = 1.0;
        }
        d.was_on_ground = on_ground;
        // decreaseSquish
        d.target_squish *= 0.6;
    });
    if can_deal_damage(c) {
        for p in c.touching_players() {
            deal_damage(c, p);
        }
    }
}

/// `dealDamage`
fn deal_damage(c: &mut GoalCtx, target: EntityRef) {
    if c.mob().alive() && c.within_melee_range(target) && c.has_line_of_sight(target) && c.super_do_hurt_target(target) {
        let pitch = spread(c) * 0.2 + 1.0;
        c.play_sound_if_hurt(target, "minecraft:entity.slime.attack", 1.0, pitch);
    }
}

/// `remove`：死透了裂成 2 到 4 只一半大的。
fn split(c: &mut GoalCtx) {
    let size = size(c.mob());
    if size <= 1 {
        return;
    }
    let off = c.mob().width() as f32 / 2.0;
    let at = c.position();
    for i in 0..2 + c.random_int(3) {
        let (xd, zd) = (((i % 2) as f32 - 0.5) * off, ((i / 2) as f32 - 0.5) * off);
        let yaw = c.random_float() * 360.0;
        c.split_on_death(|new| {
            let m = new.mob_mut();
            set_size(m, size / 2);
            m.snap_to(at + glam::DVec3::new(xd as f64, 0.5, zd as f64), yaw);
        });
    }
}

/// `setSpawnSize`：1、2、4，难度高的更大。
fn finalize_spawn(c: &mut SpawnFinish) {
    let mut scale = c.random_int(3);
    if scale < 2 && c.random_float() < 0.5 * c.difficulty.special_multiplier() {
        scale += 1;
    }
    set_size(c.mob_mut(), 1 << scale);
}

/// `WorldgenRandom.seedSlimeChunk(x, z, seed, 987234911).nextInt(10) == 0`
pub fn slime_chunk(x: i32, z: i32, seed: i64) -> bool {
    let n = |v: i32| v as i64;
    let s = seed
        .wrapping_add(n(x.wrapping_mul(x).wrapping_mul(4_987_142)))
        .wrapping_add(n(x.wrapping_mul(5_947_611)))
        .wrapping_add(n(z.wrapping_mul(z)).wrapping_mul(4_392_871))
        .wrapping_add(n(z.wrapping_mul(389_711)))
        ^ 987_234_911;
    // java.util.Random.nextInt(10)
    let mut s = (s ^ 0x5DEE_CE66D) & ((1 << 48) - 1);
    loop {
        s = s.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB) & ((1 << 48) - 1);
        let bits = (s >> 17) as i32;
        let val = bits % 10;
        if bits.wrapping_sub(val).wrapping_add(9) >= 0 {
            return val == 0;
        }
    }
}

/// 环境属性 `gameplay/surface_slime_spawn_chance`：满月一半，新月没有（官方 jar 的 timeline/moon.json）。
fn surface_slime_spawn_chance(clock: i64) -> f32 {
    [0.5, 0.375, 0.25, 0.125, 0.0, 0.125, 0.25, 0.375][(clock.div_euclid(24_000).rem_euclid(8)) as usize]
}

/// `checkSlimeSpawnRules`：沼泽的地面上看月相，别处只在史莱姆区块的地底下。
fn check_slime_spawn_rules(c: &SpawnCtx) -> bool {
    if c.biome_is("#minecraft:allows_surface_slime_spawns") && c.pos.y > 50 && c.pos.y < 70 && c.random_float() < surface_slime_spawn_chance(c.clock) && c.max_local_raw_brightness() <= c.random_int(8) {
        return modapi::check_mob_spawn_rules(c);
    }
    c.random_int(10) == 0 && slime_chunk(c.pos.x >> 4, c.pos.z >> 4, c.seed) && c.pos.y < 40 && modapi::check_mob_spawn_rules(c)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let class = EntityClass::monster()
        .goal(1, Goal::Custom { name: "CubeMobFloatGoal", new: || Box::new(FloatGoal) })
        .goal(2, Goal::Custom { name: "CubeMobAttackGoal", new: || Box::new(AttackGoal(0)) })
        .goal(4, Goal::Custom { name: "CubeMobRandomDirectionGoal", new: || Box::new(RandomDirectionGoal::default()) })
        .goal(5, Goal::Custom { name: "CubeMobKeepOnJumpingGoal", new: || Box::new(KeepOnJumpingGoal) })
        .target_goal(1, Goal::Custom { name: "NearestAttackableTargetGoal", new: || Box::new(TargetGoal(modapi::NearestAttackableTargetGoal::new("minecraft:player", true).selector(|c, v| (v.pos.y - c.position().y).abs() <= 4.0))) })
        .fields(
            EntityFields::of(SlimeData::default)
                .save(|d, out| {
                    out.insert("Size".into(), (d.size - 1).into());
                    out.insert("wasOnGround".into(), d.was_on_ground.into());
                })
                .read(|d, input| {
                    d.size = (input.get("Size").and_then(Value::as_i64).unwrap_or(0) as i32 + 1).clamp(1, 127);
                    d.was_on_ground = input.get("wasOnGround").and_then(Value::as_bool).unwrap_or(false);
                })
                .sync(
                    |d, out| {
                        // 压扁的程度在 -0.5～1 之间，一个字节够画
                        let q = |v: f32| (v * 100.0).round().clamp(-127.0, 127.0) as i8 as u8;
                        out.extend([d.size as u8, q(d.old_squish), q(d.squish)]);
                    },
                    |d, b| {
                        let &[size, a, b] = b else { return };
                        (d.size, d.old_squish, d.squish) = (size as i32, a as i8 as f32 / 100.0, b as i8 as f32 / 100.0);
                    },
                ),
        )
        .loaded(apply_size)
        .dimensions_scale(|m| size(m) as f64)
        .cube_mob()
        .tick(tick)
        .custom_server_ai_step(move_control)
        .ai_step(after_tick)
        .on_removed(split)
        .finalize_spawn(finalize_spawn)
        .sounds_by(|m| if size(m) <= 1 { SMALL } else { BIG })
        .sound_volume(volume)
        // 自己的 FloatGoal 管往上跳，引擎的那份不要
        .sinks()
        .not_pathfinder()
        .never_baby();
    let key = crate::mob(r, "slime", EntityTypeBuilder::of(class, MobCategory::Monster).sized(0.52, 0.52).eye_height(0.325).spawn_dimensions_scale(4.0).client_tracking_range(10), AttributeSupplier::monster());
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_slime_spawn_rules, Operation::And);
    key
}

const SMALL: Sounds = Sounds { ambient: "", baby_ambient: "", hurt: "minecraft:entity.slime.hurt_small", death: "minecraft:entity.slime.death_small" };
const BIG: Sounds = Sounds { ambient: "", baby_ambient: "", hurt: "minecraft:entity.slime.hurt", death: "minecraft:entity.slime.death" };
