//! 原版粒子的样子。
//!
//! 照抄 Minecraft 26.3 `net/minecraft/client/particle/` 里各个粒子类的构造函数、`tick`、`getQuadSize`、`getLightCoords`，
//! 类型和“远处也显示”照 `core/particles/ParticleTypes.java`，哪种用哪个类照 `ParticleResources.java`。
//! 改动：
//! - 类的状态都在 [`SpriteParticle`] 里，重写的方法按 [`Vanilla`] 分支；
//! - `RisingParticle` 构造时把 x、y、z 挪了一点但没动碰撞箱，第一次移动就回到原位，这里不挪；
//! - `SpellParticle` 举着望远镜时近处透明，没有做（见变更 mod-effects-particles 的 debt.md）。

use glam::DVec3;
use modapi::client::particle::{ParticleCtx, ParticleLevel, ParticleProvider, ParticleRandom, ParticleTick, Sprite, SpriteParticle};
use world::Identifier;

/// 一种原版粒子用哪个类、哪个 `Provider`。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Vanilla {
    Heart { angry: bool },
    Cloud { sneeze: bool },
    Mycelium,
    Composter,
    Dolphin,
    /// `HappyVillagerProvider`、`EggCrackProvider`。
    WhiteTown,
    Crit,
    EnchantedHit,
    DamageIndicator,
    /// `MobEffectProvider`、`InstantProvider`：带颜色的。
    ColorSpell,
    Spell,
    Witch,
    EndRod,
    Totem,
    Flame { scale: f32 },
    Smoke { scale: f32, white: bool },
    Poof { gravity: f32 },
    Soul { glowing: bool },
    Snowflake,
    SquidInk { color: [f32; 3] },
    Glow,
    WaxOn,
    WaxOff,
    ElectricSpark,
    Scrape,
    Lava,
    Note,
    Portal,
    ReversePortal,
    Campfire { signal: bool },
    SweepAttack,
    Gust { scale: f32 },
    Explosion,
    ExplosionEmitter,
    /// `GustSeedParticle(scale, lifetime, tickDelayInBetween)`
    GustEmitter { scale: f64, life: u32, every: u32 },
    SonicBoom,
    BubblePop,
    /// `DustParticle`；大小的倍数由放的那边乘。
    Dust,
}

use Vanilla as V;

/// (名字, 远处也显示, 样子)。
pub const ALL: [(&str, bool, Vanilla); 56] = [
    ("dust", false, V::Dust),
    ("angry_villager", false, V::Heart { angry: true }),
    ("heart", false, V::Heart { angry: false }),
    ("cloud", false, V::Cloud { sneeze: false }),
    ("sneeze", false, V::Cloud { sneeze: true }),
    ("composter", false, V::Composter),
    ("happy_villager", false, V::WhiteTown),
    ("mycelium", false, V::Mycelium),
    ("dolphin", false, V::Dolphin),
    ("egg_crack", false, V::WhiteTown),
    ("crit", false, V::Crit),
    ("enchanted_hit", false, V::EnchantedHit),
    ("damage_indicator", true, V::DamageIndicator),
    ("entity_effect", false, V::ColorSpell),
    ("effect", false, V::ColorSpell),
    ("instant_effect", false, V::ColorSpell),
    ("witch", false, V::Witch),
    ("infested", false, V::Spell),
    ("raid_omen", false, V::Spell),
    ("trial_omen", false, V::Spell),
    ("end_rod", false, V::EndRod),
    ("totem_of_undying", false, V::Totem),
    ("flame", false, V::Flame { scale: 1.0 }),
    ("small_flame", false, V::Flame { scale: 0.5 }),
    ("soul_fire_flame", false, V::Flame { scale: 1.0 }),
    ("copper_fire_flame", false, V::Flame { scale: 1.0 }),
    ("smoke", false, V::Smoke { scale: 1.0, white: false }),
    ("large_smoke", false, V::Smoke { scale: 2.5, white: false }),
    ("white_smoke", false, V::Smoke { scale: 1.0, white: true }),
    ("poof", true, V::Poof { gravity: -0.1 }),
    ("spit", true, V::Poof { gravity: 0.5 }),
    ("soul", false, V::Soul { glowing: false }),
    ("sculk_soul", false, V::Soul { glowing: true }),
    ("snowflake", false, V::Snowflake),
    ("squid_ink", true, V::SquidInk { color: [0.0; 3] }),
    ("glow_squid_ink", true, V::SquidInk { color: [0.2, 0.8, 0.6] }),
    ("glow", true, V::Glow),
    ("wax_on", true, V::WaxOn),
    ("wax_off", true, V::WaxOff),
    ("electric_spark", true, V::ElectricSpark),
    ("scrape", true, V::Scrape),
    ("lava", false, V::Lava),
    ("note", false, V::Note),
    ("portal", false, V::Portal),
    ("reverse_portal", false, V::ReversePortal),
    ("campfire_cosy_smoke", true, V::Campfire { signal: false }),
    ("campfire_signal_smoke", true, V::Campfire { signal: true }),
    ("sweep_attack", true, V::SweepAttack),
    ("gust", true, V::Gust { scale: 1.0 }),
    ("small_gust", false, V::Gust { scale: 0.15 }),
    ("gust_emitter_large", true, V::GustEmitter { scale: 3.0, life: 7, every: 1 }),
    ("gust_emitter_small", true, V::GustEmitter { scale: 1.0, life: 3, every: 3 }),
    ("explosion", true, V::Explosion),
    ("explosion_emitter", true, V::ExplosionEmitter),
    ("sonic_boom", true, V::SonicBoom),
    ("bubble_pop", false, V::BubblePop),
];

/// 什么都不挡的世界（`CritParticle` 的构造函数里就走了一刻，它本来就不碰撞）。
struct Nowhere;

impl ParticleLevel for Nowhere {
    fn collide(&self, _: &sim::Aabb, m: DVec3) -> DVec3 {
        m
    }
    fn is_air(&self, _: glam::IVec3) -> bool {
        true
    }
    fn nearest_player(&self, _: DVec3, _: f64) -> Option<(DVec3, DVec3)> {
        None
    }
}

/// `(int)(n / (random.nextFloat() * 0.8 + 0.2))`。
fn life(r: &mut ParticleRandom, n: f32) -> i32 {
    (n / (r.next_float() * 0.8 + 0.2)) as i32
}

/// 每个方向 `(random.nextFloat() * 2.0F - 1.0F) * k`。
fn jitter(r: &mut ParticleRandom, k: f64) -> DVec3 {
    DVec3::from_array(std::array::from_fn(|_| (r.next_double() * 2.0 - 1.0) * k))
}

/// 三个分量一样的灰色：`random.nextFloat() * k + base`。
fn gray(p: &mut SpriteParticle, k: f32, base: f32) {
    p.color = [p.random.next_float() * k + base; 3];
}

/// `SuspendedTownParticle` 的构造函数。
fn town(c: &mut ParticleCtx) -> SpriteParticle {
    let n = c.sprites;
    let mut p = SpriteParticle::with_speed(c, c.vel);
    gray(&mut p, 0.1, 0.2);
    p.size = [0.02; 2];
    p.quad_size *= p.random.next_float() * 0.6 + 0.5;
    p.vel *= 0.02;
    p.lifetime = life(&mut p.random, 20.0);
    p.pick_sprite(n);
    p
}

/// `CritParticle` 的构造函数（末尾的 `tick()` 由调用处走）。
fn crit(c: &mut ParticleCtx, vel: DVec3) -> SpriteParticle {
    let n = c.sprites;
    let mut p = SpriteParticle::with_speed(c, DVec3::ZERO);
    (p.friction, p.gravity) = (0.7, 0.5);
    p.vel = p.vel * 0.1 + vel * 0.4;
    gray(&mut p, 0.3, 0.6);
    p.quad_size *= 0.75;
    p.lifetime = ((6.0 / (p.random.next_float() * 0.8 + 0.6)) as i32).max(1);
    p.has_physics = false;
    p.pick_sprite(n);
    p.tick(&Nowhere);
    fade_crit(&mut p);
    p
}

fn fade_crit(p: &mut SpriteParticle) {
    p.color[1] *= 0.96;
    p.color[2] *= 0.9;
}

/// `SpellParticle` 的构造函数。
fn spell(c: &mut ParticleCtx) -> SpriteParticle {
    let aim = DVec3::new(0.5 - c.random.next_double(), c.vel.y, 0.5 - c.random.next_double());
    let mut p = SpriteParticle::with_speed(c, aim);
    (p.friction, p.gravity) = (0.96, -0.1);
    p.speed_up_when_y_motion_is_blocked = true;
    p.vel.y *= 0.2;
    if c.vel.x == 0.0 && c.vel.z == 0.0 {
        p.vel.x *= 0.1;
        p.vel.z *= 0.1;
    }
    p.quad_size *= 0.75;
    p.lifetime = life(&mut p.random, 8.0);
    p.has_physics = false;
    p.sprite = Sprite::FromAge;
    p.translucent = true;
    p
}

/// `SimpleAnimatedParticle` 的构造函数。
fn animated(c: &mut ParticleCtx, gravity: f32) -> SpriteParticle {
    let mut p = SpriteParticle::new(c);
    (p.friction, p.gravity) = (0.91, gravity);
    p.sprite = Sprite::FromAge;
    p.translucent = true;
    p.vel = c.vel;
    p
}

/// `SimpleAnimatedParticle.tick` 里移动以后的部分：过了一半寿命开始变淡，有 `fade` 的往那个颜色变。
fn fade_out(p: &mut SpriteParticle, fade: Option<u32>) {
    if p.age > p.lifetime / 2 {
        p.alpha = 1.0 - (p.age as f32 - (p.lifetime / 2) as f32) / p.lifetime as f32;
        if let Some(rgb) = fade {
            for (c, s) in p.color.iter_mut().zip([16, 8, 0]) {
                *c += ((rgb >> s & 0xFF) as f32 / 255.0 - *c) * 0.2;
            }
        }
    }
}

/// `RisingParticle` 的构造函数。
fn rising(c: &mut ParticleCtx) -> SpriteParticle {
    let mut p = SpriteParticle::with_speed(c, c.vel);
    p.friction = 0.96;
    p.vel = p.vel * 0.01 + c.vel;
    let r = &mut p.random;
    let off = DVec3::from_array(std::array::from_fn(|_| ((r.next_float() - r.next_float()) * 0.05) as f64));
    p.shift(off);
    p.lifetime = life(&mut p.random, 8.0) + 4;
    p
}

/// `GlowParticle` 的构造函数。
fn glow(c: &mut ParticleCtx, vel: DVec3) -> SpriteParticle {
    let mut p = SpriteParticle::with_speed(c, vel);
    p.friction = 0.96;
    p.speed_up_when_y_motion_is_blocked = true;
    p.quad_size *= 0.75;
    p.has_physics = false;
    p.sprite = Sprite::FromAge;
    p
}

/// `GlowParticle` 的几个 `Provider`：换颜色、速度和寿命（`min`～`min + span`）。
fn glint(c: &mut ParticleCtx, color: [f32; 3], speed: DVec3, min: i32, span: i32) -> SpriteParticle {
    let mut p = glow(c, DVec3::ZERO);
    p.color = color;
    p.vel = c.vel * speed;
    p.lifetime = p.random.next_int(span) + min;
    p
}

/// `HugeExplosionParticle`、`AttackSweepParticle`：原地放一串图。
fn burst(c: &mut ParticleCtx, lifetime: i32, quad_size: f32) -> SpriteParticle {
    let mut p = SpriteParticle::new(c);
    p.lifetime = lifetime;
    gray(&mut p, 0.6, 0.4);
    p.quad_size = quad_size;
    p.sprite = Sprite::FromAge;
    p
}

impl ParticleProvider for Vanilla {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let n = c.sprites;
        match *self {
            V::Heart { angry } => {
                if angry {
                    c.pos.y += 0.5;
                }
                let mut p = SpriteParticle::with_speed(c, DVec3::ZERO);
                p.speed_up_when_y_motion_is_blocked = true;
                p.friction = 0.86;
                p.vel *= 0.01;
                p.vel.y += 0.1;
                p.quad_size *= 1.5;
                p.lifetime = 16;
                p.has_physics = false;
                p.pick_sprite(n);
                p
            }
            V::Cloud { sneeze } => {
                let mut p = SpriteParticle::with_speed(c, DVec3::ZERO);
                p.friction = 0.96;
                p.vel = p.vel * 0.1 + c.vel;
                p.color = [1.0 - p.random.next_float() * 0.3; 3];
                p.quad_size *= 1.875;
                let base = (8.0 / (p.random.next_float() * 0.8 + 0.3)) as i32;
                p.lifetime = (base as f32 * 2.5).max(1.0) as i32;
                p.has_physics = false;
                p.sprite = Sprite::FromAge;
                p.translucent = true;
                if sneeze {
                    p.color = [0.22, 1.0, 0.53];
                    p.alpha = 0.4;
                }
                p
            }
            V::Mycelium => town(c),
            V::Composter => {
                let mut p = town(c);
                p.color = [1.0; 3];
                p.lifetime = 3 + p.random.next_int(5);
                p
            }
            V::Dolphin => {
                let mut p = town(c);
                p.color = [0.3, 0.5, 1.0];
                p.alpha = 1.0 - p.random.next_float() * 0.7;
                p.lifetime /= 2;
                p
            }
            V::WhiteTown => {
                let mut p = town(c);
                p.color = [1.0; 3];
                p
            }
            V::Crit => crit(c, c.vel),
            V::EnchantedHit => {
                let mut p = crit(c, c.vel);
                p.color[0] *= 0.3;
                p.color[1] *= 0.8;
                p
            }
            V::DamageIndicator => {
                let mut p = crit(c, c.vel + DVec3::Y);
                p.lifetime = 20;
                p
            }
            V::Spell => spell(c),
            V::Dust => {
                let mut p = SpriteParticle::with_speed(c, c.vel);
                p.friction = 0.96;
                p.speed_up_when_y_motion_is_blocked = true;
                p.vel *= 0.1_f32 as f64;
                p.quad_size *= 0.75;
                p.lifetime = (8.0 / (p.random.next_double() * 0.8 + 0.2)) as i32;
                p.sprite = Sprite::FromAge;
                let base = p.random.next_float() * 0.4 + 0.6;
                p.set_rgb(c.color.unwrap_or(0xFF_FF_FF));
                for i in 0..3 {
                    p.color[i] *= (p.random.next_float() * 0.2 + 0.8) * base;
                }
                p
            }
            V::ColorSpell => {
                let mut p = spell(c);
                p.set_rgb(c.color.unwrap_or(0xFF_FF_FF));
                p
            }
            V::Witch => {
                let mut p = spell(c);
                let b = p.random.next_float() * 0.5 + 0.35;
                p.color = [b, 0.0, b];
                p
            }
            V::EndRod => {
                let mut p = animated(c, 0.0125);
                p.quad_size *= 0.75;
                p.lifetime = 60 + p.random.next_int(12);
                p.has_physics = false;
                p
            }
            V::Totem => {
                let mut p = animated(c, 1.25);
                p.friction = 0.6;
                p.quad_size *= 0.75;
                p.lifetime = 60 + p.random.next_int(12);
                let r = &mut p.random;
                p.color = if r.next_int(4) == 0 {
                    [0.6 + r.next_float() * 0.2, 0.6 + r.next_float() * 0.3, r.next_float() * 0.2]
                } else {
                    [0.1 + r.next_float() * 0.2, 0.4 + r.next_float() * 0.3, r.next_float() * 0.2]
                };
                p
            }
            V::Flame { scale } => {
                let mut p = rising(c);
                p.has_physics = false;
                p.pick_sprite(n);
                if scale != 1.0 {
                    p.scale(scale);
                }
                p
            }
            V::Smoke { scale, white } => {
                // BaseAshSmokeParticle(…, 0.1, 0.1, 0.1, …, colorRandom 0.3, maxLifetime 8, gravity -0.1, hasPhysics true)
                let mut p = SpriteParticle::with_speed(c, DVec3::ZERO);
                (p.friction, p.gravity) = (0.96, -0.1);
                p.speed_up_when_y_motion_is_blocked = true;
                p.vel = p.vel * 0.1 + c.vel;
                gray(&mut p, 0.3, 0.0);
                p.quad_size *= 0.75 * scale;
                p.lifetime = ((8.0 / (p.random.next_float() * 0.8 + 0.2) * scale) as i32).max(1);
                p.sprite = Sprite::FromAge;
                if white {
                    p.color = [0.7294118, 0.69411767, 0.7607843];
                }
                p
            }
            V::Poof { gravity } => {
                let mut p = SpriteParticle::new(c);
                (p.friction, p.gravity) = (0.9, gravity);
                p.vel = c.vel + jitter(&mut p.random, 0.05);
                gray(&mut p, 0.3, 0.7);
                p.quad_size = 0.1 * (p.random.next_float() * p.random.next_float() * 6.0 + 1.0);
                p.lifetime = life(&mut p.random, 16.0) + 2;
                p.sprite = Sprite::FromAge;
                p
            }
            V::Soul { .. } => {
                let mut p = rising(c);
                p.scale(1.5);
                p.sprite = Sprite::FromAge;
                p.translucent = true;
                p
            }
            V::Snowflake => {
                let mut p = SpriteParticle::new(c);
                (p.friction, p.gravity) = (1.0, 0.225);
                p.vel = c.vel + jitter(&mut p.random, 0.05);
                p.quad_size = 0.1 * (p.random.next_float() * p.random.next_float() + 1.0);
                p.lifetime = life(&mut p.random, 16.0) + 2;
                p.sprite = Sprite::FromAge;
                p.color = [0.923, 0.964, 0.999];
                p
            }
            V::SquidInk { color } => {
                let mut p = animated(c, 0.0);
                p.friction = 0.92;
                p.quad_size = 0.5;
                p.color = color;
                p.lifetime = life(&mut p.random, 6.0);
                p.has_physics = false;
                p
            }
            V::Glow => {
                let aim = DVec3::new(0.5 - c.random.next_double(), c.vel.y, 0.5 - c.random.next_double());
                let mut p = glow(c, aim);
                p.color = if p.random.next_boolean() { [0.6, 1.0, 0.8] } else { [0.08, 0.4, 0.4] };
                p.vel.y *= 0.2;
                if c.vel.x == 0.0 && c.vel.z == 0.0 {
                    p.vel.x *= 0.1;
                    p.vel.z *= 0.1;
                }
                p.lifetime = life(&mut p.random, 8.0);
                p
            }
            V::WaxOn => glint(c, [0.91, 0.55, 0.08], DVec3::new(0.005, 0.01, 0.005), 10, 30),
            V::WaxOff => glint(c, [1.0, 0.9, 1.0], DVec3::new(0.005, 0.01, 0.005), 10, 30),
            V::ElectricSpark => glint(c, [1.0, 0.9, 1.0], DVec3::splat(0.25), 2, 2),
            V::Scrape => {
                let color = if c.random.next_boolean() { [0.29, 0.58, 0.51] } else { [0.43, 0.77, 0.62] };
                glint(c, color, DVec3::splat(0.01), 10, 30)
            }
            V::Lava => {
                let mut p = SpriteParticle::with_speed(c, DVec3::ZERO);
                (p.friction, p.gravity) = (0.999, 0.75);
                p.vel *= 0.8;
                p.vel.y = p.random.next_double() * 0.4 + 0.05;
                p.quad_size *= p.random.next_float() * 2.0 + 0.2;
                p.lifetime = life(&mut p.random, 16.0);
                p.pick_sprite(n);
                p
            }
            V::Note => {
                let mut p = SpriteParticle::with_speed(c, DVec3::ZERO);
                p.friction = 0.66;
                p.speed_up_when_y_motion_is_blocked = true;
                p.vel *= 0.01;
                p.vel.y += 0.2;
                let tone = c.vel.x as f32;
                p.color = [0.0, 1.0 / 3.0, 2.0 / 3.0].map(|o| (((tone + o) * std::f32::consts::TAU).sin() * 0.65 + 0.35).max(0.0));
                p.quad_size *= 1.5;
                p.lifetime = 6;
                p.pick_sprite(n);
                p
            }
            V::Portal | V::ReversePortal => {
                let mut p = SpriteParticle::new(c);
                p.vel = c.vel;
                p.data = c.pos.to_array();
                p.quad_size = 0.1 * (p.random.next_float() * 0.2 + 0.5);
                let b = p.random.next_float() * 0.6 + 0.4;
                p.color = [b * 0.9, b * 0.3, b];
                p.lifetime = (p.random.next_float() * 10.0) as i32 + 40;
                if *self == V::ReversePortal {
                    p.quad_size *= 1.5;
                    p.lifetime = (p.random.next_float() * 2.0) as i32 + 60;
                }
                p.pick_sprite(n);
                p
            }
            V::Campfire { signal } => {
                let mut p = SpriteParticle::new(c);
                p.scale(3.0);
                p.size = [0.25; 2];
                p.lifetime = p.random.next_int(50) + if signal { 280 } else { 80 };
                p.gravity = 3.0e-6;
                p.vel = c.vel;
                p.vel.y += p.random.next_double() / 500.0;
                p.translucent = true;
                p.alpha = if signal { 0.95 } else { 0.9 };
                p.pick_sprite(n);
                p
            }
            V::SweepAttack => burst(c, 4, 1.0 - c.vel.x as f32 * 0.5),
            V::Explosion => {
                let lifetime = 6 + c.random.next_int(4);
                burst(c, lifetime, 2.0 * (1.0 - c.vel.x as f32 * 0.5))
            }
            V::SonicBoom => burst(c, 16, 1.5),
            V::Gust { scale } => {
                let mut p = SpriteParticle::new(c);
                p.lifetime = 12 + p.random.next_int(4);
                p.quad_size = 1.0;
                p.size = [1.0; 2];
                p.sprite = Sprite::FromAge;
                if scale != 1.0 {
                    p.scale(scale);
                }
                p
            }
            V::ExplosionEmitter => {
                let mut p = SpriteParticle::new(c);
                p.lifetime = 8;
                p.hidden = true;
                p
            }
            V::GustEmitter { life, .. } => {
                let mut p = SpriteParticle::new(c);
                p.lifetime = life as _;
                p.hidden = true;
                p
            }
            V::BubblePop => {
                let mut p = SpriteParticle::new(c);
                p.lifetime = 4;
                p.gravity = 0.008;
                p.vel = c.vel;
                p.sprite = Sprite::FromAge;
                p
            }
        }
    }

    fn tick(&self, p: &mut SpriteParticle, t: &mut ParticleTick) {
        match *self {
            V::Mycelium | V::Composter | V::Dolphin | V::WhiteTown => {
                p.old = p.pos;
                p.lifetime -= 1;
                if p.lifetime < 0 {
                    p.removed = true;
                } else {
                    p.pos += p.vel;
                    p.vel *= 0.99;
                }
            }
            V::Crit | V::EnchantedHit | V::DamageIndicator => {
                p.tick(t.level);
                fade_crit(p);
            }
            V::Cloud { .. } => {
                p.tick(t.level);
                if !p.removed
                    && let Some((at, vel)) = t.level.nearest_player(p.pos, 2.0)
                    && p.pos.y > at.y
                {
                    p.pos.y += (at.y - p.pos.y) * 0.2;
                    p.vel.y += (vel.y - p.vel.y) * 0.2;
                }
            }
            V::EndRod => {
                p.tick(t.level);
                fade_out(p, Some(15916745));
            }
            V::Totem => {
                p.tick(t.level);
                fade_out(p, None);
            }
            V::SquidInk { .. } => {
                p.tick(t.level);
                fade_out(p, None);
                if !p.removed && t.level.is_air(p.pos.floor().as_ivec3()) {
                    p.vel.y -= 0.0074;
                }
            }
            V::Snowflake => {
                p.tick(t.level);
                p.vel *= DVec3::new(0.95, 0.9, 0.95);
            }
            V::Lava => {
                p.tick(t.level);
                if !p.removed && p.random.next_float() > p.age as f32 / p.lifetime as f32 {
                    t.add_particle(super::vanilla_id("smoke"), p.pos, p.vel);
                }
            }
            V::Portal => {
                if p.grow_older() {
                    let k = p.age as f64 / p.lifetime as f64;
                    p.pos = DVec3::from_array(p.data) + p.vel * (1.0 - (-k + k * k * 2.0)) + DVec3::Y * (1.0 - k);
                }
            }
            V::ReversePortal => {
                if p.grow_older() {
                    p.pos += p.vel * (p.age as f64 / p.lifetime as f64);
                }
            }
            V::Campfire { .. } => {
                if p.alpha <= 0.0 {
                    p.removed = true;
                }
                if p.grow_older() {
                    let mut sway = || p.random.next_double() / 5000.0 * if p.random.next_boolean() { 1.0 } else { -1.0 };
                    let (x, z) = (sway(), sway());
                    p.vel += DVec3::new(x, -p.gravity as f64, z);
                    p.move_by(p.vel, t.level);
                    if p.age >= p.lifetime - 60 && p.alpha > 0.01 {
                        p.alpha -= 0.015;
                    }
                }
            }
            V::SweepAttack | V::Explosion | V::SonicBoom | V::Gust { .. } => _ = p.grow_older(),
            V::GustEmitter { scale, every, .. } => {
                if p.age as u32 % every == 0 {
                    for _ in 0..3 {
                        let r = &mut p.random;
                        let o = DVec3::from_array(std::array::from_fn(|_| (r.next_double() - r.next_double()) * scale));
                        t.add_particle(super::vanilla_id("gust"), p.pos + o, DVec3::X * (p.age as f64 / p.lifetime as f64));
                    }
                }
                p.removed = p.age == p.lifetime;
                p.age += 1;
            }
            V::ExplosionEmitter => {
                for _ in 0..6 {
                    let r = &mut p.random;
                    let o = DVec3::from_array(std::array::from_fn(|_| (r.next_double() - r.next_double()) * 4.0));
                    t.add_particle(super::vanilla_id("explosion"), p.pos + o, DVec3::X * (p.age as f64 / p.lifetime as f64));
                }
                p.age += 1;
                p.removed = p.age >= p.lifetime;
            }
            V::BubblePop => {
                if p.grow_older() {
                    p.vel.y -= p.gravity as f64;
                    p.move_by(p.vel, t.level);
                }
            }
            _ => p.tick(t.level),
        }
    }

    fn quad_size(&self, p: &SpriteParticle, a: f32) -> f32 {
        let s = (p.age as f32 + a) / p.lifetime.max(1) as f32;
        p.quad_size
            * match *self {
                V::Heart { .. } | V::Cloud { .. } | V::Crit | V::EnchantedHit | V::DamageIndicator | V::Smoke { .. } | V::Note | V::Dust => (s * 32.0).clamp(0.0, 1.0),
                V::Flame { .. } => 1.0 - s * s * 0.5,
                V::Lava => 1.0 - s * s,
                V::Portal => 1.0 - (1.0 - s) * (1.0 - s),
                V::ReversePortal => 1.0 - s / 1.5,
                _ => 1.0,
            }
    }

    fn light(&self, p: &SpriteParticle, a: f32, [sky, block]: [f32; 2]) -> [f32; 2] {
        let s = (p.age as f32 + a) / p.lifetime.max(1) as f32;
        // LightCoordsUtil.addSmoothBlockEmission：方块光加上这么多，最多满
        let add = |k: f32| [sky, (block + k.clamp(0.0, 1.0)).min(1.0)];
        match *self {
            V::Explosion | V::SonicBoom | V::SweepAttack | V::Gust { .. } | V::GustEmitter { .. } | V::EndRod | V::Totem | V::SquidInk { .. } => [1.0, 1.0],
            V::Flame { .. } | V::Glow | V::WaxOn | V::WaxOff | V::ElectricSpark | V::Scrape => add(s),
            V::Soul { glowing: true } | V::Lava => [sky, 1.0],
            V::Portal | V::ReversePortal => add((p.age as f32 / p.lifetime.max(1) as f32).powi(4)),
            _ => [sky, block],
        }
    }
}

/// 全部原版粒子的 id。
pub fn ids() -> impl Iterator<Item = Identifier> {
    ALL.iter().map(|x| super::vanilla_id(x.0))
}
