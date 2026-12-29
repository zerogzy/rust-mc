//! 鱿鱼、发光鱿鱼。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/animal/squid/{Squid,GlowSquid}.java、world/entity/animal/AgeableWaterCreature.java
//! 改动：转身子、甩触手只在服务端算，发给客户端画（原版两边各算一份）。

use crate::fish::{check_surface_water_animal_spawn_rules, handle_air_supply};
use modapi::{
    Attribute, AttributeSupplier, Cause, Cmd, DVec3, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, Goal, GoalBehaviour, GoalCtx, Heightmap, Identifier, Mob, MobCategory, Operation, ParticleCmd, Registrar,
    Sounds, SpawnCtx, SpawnFinish, SpawnPlacementType, reduced_tick_delay,
    serde_json::{Map, Value},
};
use std::f32::consts::{PI, TAU};

const SOUNDS: Sounds = Sounds { ambient: "minecraft:entity.squid.ambient", baby_ambient: "minecraft:entity.squid.ambient", hurt: "minecraft:entity.squid.hurt", death: "minecraft:entity.squid.death" };
const GLOW_SOUNDS: Sounds = Sounds {
    ambient: "minecraft:entity.glow_squid.ambient",
    baby_ambient: "minecraft:entity.glow_squid.ambient",
    hurt: "minecraft:entity.glow_squid.hurt",
    death: "minecraft:entity.glow_squid.death",
};

#[derive(Clone, Debug, PartialEq)]
pub struct SquidData {
    /// 身子仰多少、转多少（度），前一刻和这一刻。
    pub x_body_rot: [f32; 2],
    pub z_body_rot: [f32; 2],
    /// 触手张多开（弧度），前一刻和这一刻。
    pub tentacle_angle: [f32; 2],
    tentacle_movement: f32,
    /// 还没抽是 0（原版一造出来就抽）。
    tentacle_speed: f32,
    rotate_speed: f32,
    movement_vector: DVec3,
    air: i32,
    /// 发光鱿鱼挨了打还要暗几刻（`DATA_DARK_TICKS_REMAINING`）。
    pub dark_ticks: i32,
}

impl Default for SquidData {
    fn default() -> Self {
        Self {
            x_body_rot: [0.0; 2],
            z_body_rot: [0.0; 2],
            tentacle_angle: [0.0; 2],
            tentacle_movement: 0.0,
            tentacle_speed: 0.0,
            rotate_speed: 0.0,
            movement_vector: DVec3::ZERO,
            air: 300,
            dark_ticks: 0,
        }
    }
}

fn data(c: &mut GoalCtx, f: impl FnOnce(&mut SquidData)) {
    if let Some(d) = c.data_mut::<SquidData>() {
        f(d);
    }
}

fn is_glow(m: &Mob) -> bool {
    m.kind.spec().name == "minecraft:glow_squid"
}

fn random_tentacle_speed(c: &mut GoalCtx) -> f32 {
    1.0 / (c.random_float() + 1.0) * 0.2
}

/// `baseTick`
fn tick(c: &mut GoalCtx) {
    let Some(air) = c.data::<SquidData>().map(|d| d.air) else { return };
    let air = handle_air_supply(c, air);
    data(c, |d| d.air = air);
}

/// `aiStep` 里 `super` 后面的：甩触手、喷水、转身子。
fn ai_step(c: &mut GoalCtx) {
    let Some(mut d) = c.data::<SquidData>().cloned() else { return };
    if d.tentacle_speed == 0.0 {
        d.tentacle_speed = random_tentacle_speed(c);
    }
    (d.x_body_rot[0], d.z_body_rot[0], d.tentacle_angle[0]) = (d.x_body_rot[1], d.z_body_rot[1], d.tentacle_angle[1]);
    d.tentacle_movement += d.tentacle_speed;
    if d.tentacle_movement > TAU {
        d.tentacle_movement -= TAU;
        if c.random_int(10) == 0 {
            d.tentacle_speed = random_tentacle_speed(c);
        }
    }
    if c.in_water() {
        if d.tentacle_movement < PI {
            let scale = d.tentacle_movement / PI;
            d.tentacle_angle[1] = (scale * scale * PI).sin() * PI * 0.25;
            if scale > 0.75 {
                c.set_delta_movement(d.movement_vector);
                d.rotate_speed = 1.0;
            } else {
                d.rotate_speed *= 0.8;
            }
        } else {
            d.tentacle_angle[1] = 0.0;
            c.set_delta_movement(c.delta_movement() * 0.9);
            d.rotate_speed *= 0.99;
        }
        let v = c.delta_movement();
        let yaw = c.mob().yaw;
        c.set_rot(yaw + (-(v.x.atan2(v.z).to_degrees() as f32) - yaw) * 0.1);
        d.z_body_rot[1] += PI * d.rotate_speed * 1.5;
        d.x_body_rot[1] += (-(v.x.hypot(v.z).atan2(v.y).to_degrees() as f32) - d.x_body_rot[1]) * 0.1;
    } else {
        d.tentacle_angle[1] = d.tentacle_movement.sin().abs() * PI * 0.25;
        // 引擎没有飘浮效果
        let y = c.delta_movement().y - c.attribute_value(Attribute::Other("minecraft:gravity"));
        c.set_delta_movement(DVec3::new(0.0, y * 0.98, 0.0));
        d.x_body_rot[1] += (-90.0 - d.x_body_rot[1]) * 0.02;
    }
    d.dark_ticks = (d.dark_ticks - 1).max(0);
    data(c, |own| *own = d);
}

/// `rotateVector`
fn rotate(v: DVec3, x_rot: f32, y_rot: f32) -> DVec3 {
    let (s, k) = (x_rot as f64).to_radians().sin_cos();
    let v = DVec3::new(v.x, v.y * k + v.z * s, v.z * k - v.y * s);
    let (s, k) = (-y_rot as f64).to_radians().sin_cos();
    DVec3::new(v.x * k + v.z * s, v.y, v.z * k - v.x * s)
}

/// `hurtServer`：被活物打了就喷墨；发光的暗 5 秒。
fn hurt(c: &mut GoalCtx, _: Cause, _: Option<EntityRef>) {
    let glow = is_glow(c.mob());
    if c.last_hurt_by().is_some() {
        spawn_ink(c, glow);
    }
    if glow {
        data(c, |d| d.dark_ticks = 100);
    }
}

fn spawn_ink(c: &mut GoalCtx, glow: bool) {
    c.play_own_sound(if glow { "minecraft:entity.glow_squid.squirt" } else { "minecraft:entity.squid.squirt" });
    let ink = Identifier::of("minecraft", if glow { "glow_squid_ink" } else { "squid_ink" }).expect("原版的名字");
    let (x_rot, y_rot) = (c.data::<SquidData>().map_or(0.0, |d| d.x_body_rot[0]), c.mob().yaw);
    let at = rotate(DVec3::NEG_Y, x_rot, y_rot) + c.position() + DVec3::Y * 0.5;
    let base = if c.mob().baby() { 0.1 } else { 0.3 };
    for _ in 0..30 {
        let dir = DVec3::new(c.random_float() as f64 * 0.6 - 0.3, -1.0, c.random_float() as f64 * 0.6 - 0.3);
        let v = rotate(dir, x_rot, y_rot) * (base + c.random_float() * 2.0) as f64;
        c.cmd(Cmd::send_particles(ink, at, 0, v, 0.1));
    }
}

/// `SquidRandomMovementGoal`
struct RandomMovementGoal;

impl GoalBehaviour for RandomMovementGoal {
    fn can_use(&mut self, _: &mut GoalCtx) -> bool {
        true
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        if c.no_action_time() > 100 {
            return data(c, |d| d.movement_vector = DVec3::ZERO);
        }
        let still = c.data::<SquidData>().is_none_or(|d| d.movement_vector.length_squared() <= 1.0e-5);
        if c.random_int(reduced_tick_delay(50)) == 0 || !c.in_water() || still {
            let (angle, y) = (c.random_float() * TAU, c.random_float());
            let v = DVec3::new((angle.cos() * 0.2) as f64, (-0.1 + y * 0.2) as f64, (angle.sin() * 0.2) as f64);
            data(c, |d| d.movement_vector = v);
        }
    }
}

/// `SquidFleeGoal`：谁打的就背着谁游。
struct FleeGoal;

impl GoalBehaviour for FleeGoal {
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.in_water() && attacker(c).is_some_and(|at| at.distance_squared(c.position()) < 100.0)
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        let Some(from) = attacker(c) else { return };
        let mut to = c.position() - from;
        let there = (c.position() + to).floor().as_ivec3();
        let air = c.block(there) == modapi::AIR;
        if !air && !c.is_water(there) {
            return;
        }
        // 原版算了 `normalize()` 却没用上，照它：离得越远游得越快，10 格以外又慢下来
        let length = to.length();
        let speed = 3.0 - (length - 5.0).max(0.0) / 5.0;
        if length > 0.0 && speed > 0.0 {
            to *= speed;
        }
        if air {
            to.y = 0.0;
        }
        data(c, |d| d.movement_vector = to / 20.0);
    }
}

fn attacker(c: &GoalCtx) -> Option<DVec3> {
    c.last_hurt_by().and_then(|(e, _)| c.entity(e)).map(|v| v.pos)
}

/// `AgeableMobGroupData(0.05F)`：一群里除了第一只，每只 5% 是小的。
struct GroupData(u32);

fn finalize_spawn(c: &mut SpawnFinish) {
    let n = c.group.as_ref().and_then(|g| g.downcast_ref::<GroupData>()).map_or(0, |g| g.0);
    if n > 0 && c.random_float() <= 0.05 {
        c.mob_mut().set_baby(true);
    }
    *c.group = Some(Box::new(GroupData(n + 1)));
}

/// `checkGlowSquidSpawnRules`：海平面往下 33 格、一点光也没有的水里。
fn check_glow_squid_spawn_rules(c: &SpawnCtx) -> bool {
    c.pos.y <= c.sea_level() - 33 && c.light == 0 && modapi::reg().block(c.block(c.pos)).name == "water"
}

/// `GlowSquid.aiStep`：每刻一颗发光的粒子。
fn glow_tick(m: &Mob, random: &mut dyn FnMut() -> f64, put: &mut dyn FnMut(ParticleCmd)) {
    let glow = Identifier::of("minecraft", "glow").expect("原版的名字");
    let side = m.width() * 0.6;
    let at = m.pos + DVec3::new((random() * 2.0 - 1.0) * side, random() * m.height(), (random() * 2.0 - 1.0) * side);
    if let Cmd::Particles(p) = Cmd::add_particle(glow, at, DVec3::ZERO) {
        put(p);
    }
}

fn save(d: &SquidData, out: &mut Map<String, Value>) {
    out.insert("Air".into(), d.air.into());
}

fn read(d: &mut SquidData, input: &Map<String, Value>) {
    d.air = input.get("Air").and_then(Value::as_i64).unwrap_or(300) as i32;
}

/// 画的时候用的，一样一个字节：角度 256 份一圈，触手 0～π/4。
fn write(d: &SquidData, out: &mut Vec<u8>) {
    let turn = |v: f32| (v / 360.0 * 256.0).round() as i32 as u8;
    let open = |v: f32| (v / (PI * 0.25) * 255.0).round() as u8;
    let [x, z, t] = [d.x_body_rot, d.z_body_rot, d.tentacle_angle];
    out.extend([turn(x[0]), turn(x[1]), turn(z[0]), turn(z[1]), open(t[0]), open(t[1]), d.dark_ticks as u8]);
}

fn read_sync(d: &mut SquidData, b: &[u8]) {
    let &[x0, x1, z0, z1, t0, t1, dark] = b else { return };
    let turn = |v: u8| v as i8 as f32 * 360.0 / 256.0;
    // 两个角度挨着的那一边转过去，不绕一整圈
    let pair = |a: u8, b: u8| [turn(a), turn(a) + turn(b.wrapping_sub(a))];
    let open = |v: u8| v as f32 / 255.0 * PI * 0.25;
    (d.x_body_rot, d.z_body_rot, d.tentacle_angle, d.dark_ticks) = (pair(x0, x1), pair(z0, z1), [open(t0), open(t1)], dark as i32);
}

fn class(fields: EntityFields) -> EntityClass {
    EntityClass::animal()
        .goal(0, Goal::Custom { name: "SquidRandomMovementGoal", new: || Box::new(RandomMovementGoal) })
        .goal(1, Goal::Custom { name: "SquidFleeGoal", new: || Box::new(FleeGoal) })
        .fields(fields)
        .walk_target_value(|_| 0.0)
        .tick(tick)
        .ai_step(ai_step)
        .travel(|c| {
            c.move_self();
            true
        })
        .hurt_server(hurt)
        .finalize_spawn(finalize_spawn)
        .sound_volume(|_| 0.4)
        .baby_sized(0.5, 0.5, 0.37)
}

fn register(r: &mut Registrar, name: &str, class: EntityClass, category: MobCategory, range: i32, rule: fn(&SpawnCtx) -> bool) -> EntityKey {
    let builder = EntityTypeBuilder::of(class, category).sized(0.8, 0.8).eye_height(0.4).client_tracking_range(range);
    let key = crate::mob(r, name, builder, AttributeSupplier::mob().add(Attribute::MaxHealth, 10.0));
    r.spawn_placement(key, SpawnPlacementType::InWater, Heightmap::MotionBlockingNoLeaves, rule, Operation::And);
    key
}

pub fn squid(r: &mut Registrar) -> EntityKey {
    let class = class(EntityFields::of(SquidData::default).save(save).read(read).sync(write, read_sync).into()).sounds(SOUNDS);
    register(r, "squid", class, MobCategory::WaterCreature, 8, check_surface_water_animal_spawn_rules)
}

pub fn glow_squid(r: &mut Registrar) -> EntityKey {
    let fields = EntityFields::of(SquidData::default)
        .save(|d, out| {
            save(d, out);
            out.insert("DarkTicksRemaining".into(), d.dark_ticks.into());
        })
        .read(|d, input| {
            read(d, input);
            d.dark_ticks = input.get("DarkTicksRemaining").and_then(Value::as_i64).unwrap_or(0) as i32;
        })
        .sync(write, read_sync);
    let class = class(fields.into()).sounds(GLOW_SOUNDS).client_tick(glow_tick);
    register(r, "glow_squid", class, MobCategory::UndergroundWaterCreature, 10, check_glow_squid_spawn_rules)
}
