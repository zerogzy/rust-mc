//! 自己的几种粒子：蒸汽、油花、水龙头的水、蹦床的圈。

use modapi::client::particle::{ParticleCtx, ParticleProvider, ParticleRegistrar, ParticleTick, Sprite, SpriteParticle};
use modapi::{DVec3, Identifier, Registrar};

use super::rig::id;
use crate::blocks::Puffs;

/// 登记过的种类。
#[derive(Clone, Copy)]
pub struct Kinds {
    pub steam: Identifier,
    pub oil: Identifier,
    pub tap: Identifier,
    pub flame: Identifier,
    pub smoke: Identifier,
}

/// 往旁边乱飘着往上，30 刻里从浓到淡。
struct Steam;
impl ParticleProvider for Steam {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let v = c.vel;
        let mut p = SpriteParticle::with_speed(c, v);
        p.vel.y = v.y;
        (p.lifetime, p.size, p.sprite) = (30, [0.06, 0.06], Sprite::FromAge);
        p
    }
}

/// 溅出来的油：小小的黄点。
struct Oil;
impl ParticleProvider for Oil {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let v = c.vel;
        let mut p = SpriteParticle::with_speed(c, v);
        p.vel *= 0.1;
        p.quad_size *= 0.75 * 0.25;
        p.lifetime = (p.lifetime / 4).max(1);
        p.color = [0.882, 0.659, 0.012];
        p.sprite = Sprite::FromAge;
        p
    }
}

/// 水龙头的水：比溅起来的水花散得开，直着往下掉。
struct Tap;
impl ParticleProvider for Tap {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let mut p = SpriteParticle::with_speed(c, DVec3::ZERO);
        p.vel = DVec3::new(p.vel.x * 0.9, -0.1, p.vel.z * 0.9);
        (p.gravity, p.size) = (1.0, [0.01, 0.01]);
        p.lifetime = (8.0 / (p.random.next_float() * 0.8 + 0.2)) as i32;
        p.color = [0.247, 0.463, 0.894];
        p.pick_sprite(c.sprites);
        p
    }

    /// WaterDropParticle：落地以后一半的机会马上没。
    fn tick(&self, p: &mut SpriteParticle, t: &mut ParticleTick) {
        p.tick(t.level);
        if p.on_ground && p.random.next_float() < 0.5 {
            p.removed = true;
        }
    }
}

/// 蹦床上的一圈，平躺着。
struct Ring {
    size: f32,
    life: i32,
}
impl ParticleProvider for Ring {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let mut p = SpriteParticle::new(c);
        (p.quad_size, p.lifetime, p.sprite, p.has_physics) = (self.size, self.life, Sprite::FromAge, false);
        p
    }

    fn lies_flat(&self) -> bool {
        true
    }
}

pub fn register(r: &mut Registrar) -> (Kinds, Puffs) {
    let mut kind = |name: &str| r.particle_type(name, false);
    let [steam, oil, tap, jump, land] = ["steam", "oil", "tap_water", "bounce", "super_bounce"].map(&mut kind);
    r.register_particle_provider(steam, Steam);
    r.register_particle_provider(oil, Oil);
    r.register_particle_provider(tap, Tap);
    r.register_particle_provider(jump, Ring { size: 0.55, life: 3 });
    r.register_particle_provider(land, Ring { size: 0.75, life: 6 });
    (Kinds { steam, oil, tap, flame: id("minecraft:flame"), smoke: id("minecraft:smoke") }, Puffs { jump, land })
}
