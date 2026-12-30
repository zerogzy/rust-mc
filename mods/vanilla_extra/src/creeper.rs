//! 苦力怕。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/Creeper.java、ai/goal/SwellGoal.java
//! 改动：药水云的效果装在一瓶滞留药水里。

use modapi::{
    AnimalExt, Attribute, AttributeSupplier, Cloud, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, ExplosionInteraction, Flags, Goal, GoalBehaviour, GoalCtx, Heightmap, Herd, Mob, MobCategory, Operation, PotionContents,
    Registrar, Sounds, SpawnPlacementType, Stack, Used, Watcher, check_monster_spawn_rules, serde_json::Value,
};

const SOUNDS: Sounds = Sounds { ambient: "", baby_ambient: "", hurt: "minecraft:entity.creeper.hurt", death: "minecraft:entity.creeper.death" };

#[derive(Clone, Debug, PartialEq)]
pub struct CreeperData {
    pub old_swell: i32,
    pub swell: i32,
    /// `DATA_SWELL_DIR`
    pub swell_dir: i32,
    pub max_swell: i32,
    pub explosion_radius: i32,
    pub powered: bool,
    pub ignited: bool,
}

impl Default for CreeperData {
    fn default() -> Self {
        Self { old_swell: 0, swell: 0, swell_dir: -1, max_swell: 30, explosion_radius: 3, powered: false, ignited: false }
    }
}

impl CreeperData {
    /// `getSwelling`
    pub fn swelling(&self, partial: f32) -> f32 {
        (self.old_swell as f32 + (self.swell - self.old_swell) as f32 * partial) / (self.max_swell - 2) as f32
    }
}

fn dir(c: &mut GoalCtx, d: i32) {
    if let Some(m) = c.data_mut::<CreeperData>() {
        m.swell_dir = d;
    }
}

/// `SwellGoal`
struct SwellGoal(Option<EntityRef>);

impl GoalBehaviour for SwellGoal {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.data::<CreeperData>().is_some_and(|d| d.swell_dir > 0) || c.target().and_then(|t| c.entity(t)).is_some_and(|t| t.pos.distance_squared(c.position()) < 9.0)
    }
    fn start(&mut self, c: &mut GoalCtx) {
        c.stop_navigation();
        self.0 = c.target();
    }
    fn stop(&mut self, _: &mut GoalCtx) {
        self.0 = None;
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        let on = self.0.is_some_and(|t| c.entity(t).is_some_and(|v| v.pos.distance_squared(c.position()) <= 49.0) && c.has_line_of_sight(t));
        dir(c, if on { 1 } else { -1 });
    }
}

fn class() -> EntityClass {
    EntityClass::monster()
        .goal(1, Goal::Float)
        .goal(2, Goal::Custom { name: "SwellGoal", new: || Box::new(SwellGoal(None)) })
        .goal(3, Goal::AvoidEntity { avoid: "minecraft:ocelot", max_dist: 6.0, walk: 1.0, sprint: 1.2 })
        .goal(3, Goal::AvoidEntity { avoid: "minecraft:cat", max_dist: 6.0, walk: 1.0, sprint: 1.2 })
        .goal(4, Goal::MeleeAttack { speed: 1.0, follow_even_if_not_seen: false })
        .goal(5, Goal::WaterAvoidingRandomStroll { speed: 0.8 })
        .goal(6, Goal::LookAtPlayer { distance: 8.0 })
        .goal(6, Goal::RandomLookAround)
        .target_goal(1, Goal::NearestAttackableTarget { target: "minecraft:player", must_see: true })
        .target_goal(2, Goal::HurtByTarget { ignore: &[], alert_others: false })
        .fields(
            EntityFields::of(CreeperData::default)
                .save(|d, out| {
                    out.insert("powered".into(), d.powered.into());
                    out.insert("Fuse".into(), d.max_swell.into());
                    out.insert("ExplosionRadius".into(), d.explosion_radius.into());
                    out.insert("ignited".into(), d.ignited.into());
                })
                .read(|d, input| {
                    let on = |k: &str| input.get(k).and_then(Value::as_bool).unwrap_or(false);
                    let int = |k: &str, or: i32| input.get(k).and_then(Value::as_i64).map_or(or, |n| n as i32);
                    (d.powered, d.ignited) = (on("powered"), on("ignited"));
                    (d.max_swell, d.explosion_radius) = (int("Fuse", 30), int("ExplosionRadius", 3));
                })
                .sync(
                    |d, out| {
                        for n in [d.old_swell, d.swell, d.max_swell] {
                            out.extend((n as i16).to_le_bytes());
                        }
                        out.push(d.powered as u8);
                    },
                    |d, b| {
                        let Ok([a0, a1, b0, b1, c0, c1, p]) = <[u8; 7]>::try_from(b) else { return };
                        let n = |lo, hi| i16::from_le_bytes([lo, hi]) as i32;
                        (d.old_swell, d.swell, d.max_swell, d.powered) = (n(a0, a1), n(b0, b1), n(c0, c1), p != 0);
                    },
                ),
        )
        .tick(tick)
        // doHurtTarget 什么也不做，算打着了
        .do_hurt_target(|_, _| true)
        .cause_fall_damage(|m, distance| {
            if let Some(d) = m.data_mut::<CreeperData>() {
                d.swell = (d.swell + (distance * 1.5) as i32).min(d.max_swell - 5);
            }
        })
        .thunder_hit(|m| {
            if let Some(d) = m.data_mut::<CreeperData>() {
                d.powered = true;
            }
        })
        .sounds(SOUNDS)
        .never_baby()
}

fn tick(c: &mut GoalCtx) {
    let Some(d) = c.data_mut::<CreeperData>() else { return };
    d.old_swell = d.swell;
    if d.ignited {
        d.swell_dir = 1;
    }
    let primed = d.swell_dir > 0 && d.swell == 0;
    d.swell = (d.swell + d.swell_dir).max(0);
    let boom = (d.swell >= d.max_swell).then(|| {
        d.swell = d.max_swell;
        d.explosion_radius as f32 * if d.powered { 2.0 } else { 1.0 }
    });
    if primed {
        c.play_sound("minecraft:entity.creeper.primed", 1.0, 0.5);
    }
    // explodeCreeper
    if let Some(power) = boom {
        let cloud = lingering_cloud(c);
        c.blow_up(power, ExplosionInteraction::Mob, cloud);
    }
}

/// `spawnLingeringCloud`：身上有效果的，炸完留一团云，没有主人。
fn lingering_cloud(c: &GoalCtx) -> Option<Cloud> {
    let effects = &c.mob().effects;
    let mut bottle = Stack::named("lingering_potion", 1).filter(|_| !effects.is_empty())?;
    // 云的时长折扣 0.25 就是滞留药水自己的
    PotionContents { custom_effects: effects.clone(), ..Default::default() }.put(&mut bottle);
    Some(Cloud { radius: 2.5, radius_per_tick: -2.5 / 300.0, duration: 300, ..Cloud::lingering(c.position(), bottle, 0) })
}

/// `mobInteract`：打火石（`#creeper_igniters`）点着它。
struct Igniters;

impl AnimalExt for Igniters {
    fn interact(&mut self, h: &mut Herd, i: usize, held: Option<&'static str>, _: &Watcher) -> Option<Used> {
        let (sound, used) = match held? {
            "flint_and_steel" => ("minecraft:item.flintandsteel.use", Used::Wear),
            "fire_charge" => ("minecraft:item.firecharge.use", Used::Spend),
            _ => return None,
        };
        let m: &mut Mob = &mut h.list_mut()[i];
        let pos = m.pos;
        m.data_mut::<CreeperData>()?.ignited = true;
        let pitch = h.float() * 0.4 + 0.8;
        h.cry(pos, sound, 1.0, pitch);
        Some(used)
    }
}

/// `Creeper.createAttributes`。
fn attributes() -> AttributeSupplier {
    AttributeSupplier::monster().add(Attribute::MovementSpeed, 0.25)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let key = crate::mob(r, "creeper", EntityTypeBuilder::of(class(), MobCategory::Monster).sized(0.6, 1.7).client_tracking_range(8), attributes());
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_monster_spawn_rules, Operation::And);
    r.animal_ext(|| Box::new(Igniters));
    key
}
