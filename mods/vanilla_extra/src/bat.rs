//! 蝙蝠。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/ambient/Bat.java
//! 改动：没做的见变更的 debt.md。

use glam::{DVec3, IVec3};
use modapi::{
    Attribute, AttributeSupplier, EntityClass, EntityFields, EntityKey, EntityTypeBuilder, GoalCtx, Heightmap, MobCategory, Operation, Registrar, Sounds, SpawnCtx, SpawnPlacementType, check_mob_spawn_rules, serde_json::Value,
};

const SOUNDS: Sounds = Sounds { ambient: "minecraft:entity.bat.ambient", baby_ambient: "", hurt: "minecraft:entity.bat.hurt", death: "minecraft:entity.bat.death" };

#[derive(Clone, Debug, PartialEq)]
pub struct BatData {
    /// `FLAG_RESTING`
    pub resting: bool,
    target: Option<IVec3>,
}

impl Default for BatData {
    /// 构造时 `setResting(true)`。
    fn default() -> Self {
        Self { resting: true, target: None }
    }
}

fn resting(c: &GoalCtx) -> bool {
    c.data::<BatData>().is_some_and(|d| d.resting)
}

fn set_resting(c: &mut GoalCtx, on: bool) {
    if let Some(d) = c.data_mut::<BatData>() {
        d.resting = on;
    }
}

/// 飞起来，拍一下翅膀（`levelEvent(1025)`）。
fn take_off(c: &mut GoalCtx) {
    set_resting(c, false);
    let pitch = (c.random_float() - c.random_float()) * 0.2 + 1.0;
    c.play_sound("minecraft:entity.bat.takeoff", 0.05, pitch);
}

/// `customServerAiStep`
fn custom_server_ai_step(c: &mut GoalCtx) {
    let pos = c.position().floor().as_ivec3();
    let above = pos + IVec3::Y;
    if resting(c) {
        if !c.is_redstone_conductor(above) {
            return take_off(c);
        }
        if c.random_int(200) == 0 {
            let to = c.random_int(360) as f32;
            c.set_head_rot(to);
        }
        // BAT_RESTING_TARGETING：4 格以内、不管看不看得见
        if c.player_within(4.0) {
            take_off(c);
        }
        return;
    }
    let me = c.position();
    let old = c.data::<BatData>().and_then(|d| d.target).filter(|&t| c.block(t) == modapi::AIR && t.y > c.min_y());
    let again = c.random_int(30) == 0;
    let to = match old {
        Some(t) if !again && (t.as_dvec3() + 0.5).distance_squared(me) >= 4.0 => t,
        _ => {
            let mut off = |n: i32| (c.random_int(n) - c.random_int(n)) as f64;
            let (x, z) = (off(7), off(7));
            (me + DVec3::new(x, c.random_int(6) as f64 - 2.0, z)).floor().as_ivec3()
        }
    };
    if let Some(d) = c.data_mut::<BatData>() {
        d.target = Some(to);
    }
    let d = to.as_dvec3() + DVec3::new(0.5, 0.1, 0.5) - me;
    let sign = |v: f64| if v == 0.0 { 0.0 } else { v.signum() };
    let v = c.delta_movement();
    let v = v + (DVec3::new(sign(d.x) * 0.5, sign(d.y) * 0.7f32 as f64, sign(d.z) * 0.5) - v) * 0.1f32 as f64;
    c.set_delta_movement(v);
    c.set_rot(v.z.atan2(v.x).to_degrees() as f32 - 90.0);
    c.set_travel(0.0, 0.5);
    if c.random_int(100) == 0 && c.is_redstone_conductor(above) {
        set_resting(c, true);
    }
}

/// `super.tick()` 后面的：倒挂着贴住上面那格，飞着竖直方向慢下来。
fn after_tick(c: &mut GoalCtx) {
    if resting(c) {
        let p = c.position();
        c.set_delta_movement(DVec3::ZERO);
        c.set_position(p.with_y(p.y.floor() + 1.0 - c.mob().height()));
    } else {
        c.set_delta_movement(c.delta_movement() * DVec3::new(1.0, 0.6, 1.0));
    }
}

/// `checkBatSpawnRules`：地底下、暗处、石头一类的上面。
fn check_bat_spawn_rules(c: &SpawnCtx) -> bool {
    c.pos.y < c.world_surface() && c.random_int(2) != 0 && c.max_local_raw_brightness() <= c.random_int(4) && c.below_is("bats_spawnable_on") && check_mob_spawn_rules(c)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let class = EntityClass::monster()
        .fields(
            EntityFields::of(BatData::default)
                .save(|d, out| {
                    out.insert("BatFlags".into(), (d.resting as u8).into());
                })
                .read(|d, input| d.resting = input.get("BatFlags").and_then(Value::as_i64).unwrap_or(0) & 1 != 0)
                .sync(|d, out| out.push(d.resting as u8), |d, b| d.resting = b == [1]),
        )
        .custom_server_ai_step(custom_server_ai_step)
        .ai_step(after_tick)
        .hurt_server(|c, _, _| set_resting(c, false))
        .sounds(SOUNDS)
        // 倒挂着时四次里只有一次出声
        .ambient_sound(|m, random| if m.data::<BatData>().is_some_and(|d| d.resting) && random(4) != 0 { "" } else { SOUNDS.ambient })
        .sound_volume(|_| 0.1)
        .voice_pitch(0.95)
        .not_pushable()
        .no_fall_damage()
        .sinks()
        .not_pathfinder()
        .never_baby();
    let key = crate::mob(
        r,
        "bat",
        EntityTypeBuilder::of(class, MobCategory::Ambient).sized(0.5, 0.9).eye_height(0.45).client_tracking_range(5),
        AttributeSupplier::mob().add(Attribute::MaxHealth, 6.0),
    );
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_bat_spawn_rules, Operation::And);
    key
}
