//! 锅里冒的白汽、汤面上的泡（CookingParticle、StockpotParticle）。

use modapi::client::particle::{ParticleCtx, ParticleProvider, ParticleRegistrar, Sprite, SpriteParticle};
use modapi::Registrar;

struct Cooking;

impl ParticleProvider for Cooking {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let v = c.vel;
        let mut p = SpriteParticle::with_speed(c, v);
        p.vel *= 0.1;
        p.quad_size *= 0.75;
        (p.friction, p.speed_up_when_y_motion_is_blocked, p.lifetime, p.sprite) = (0.96, true, 50, Sprite::FromAge);
        p
    }

    fn quad_size(&self, p: &SpriteParticle, a: f32) -> f32 {
        p.quad_size * ((p.age as f32 + a) / p.lifetime as f32 * 32.0).clamp(0.0, 1.0)
    }
}

struct Stew;

impl ParticleProvider for Stew {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let v = c.vel;
        let mut p = SpriteParticle::new(c);
        p.set_rgb(c.color.unwrap_or(0xFF_FFFF));
        let size = 0.9 + p.random.next_float() * 0.2;
        (p.vel, p.size, p.lifetime) = (v, [size; 2], p.random.next_int(4) + 6);
        (p.friction, p.has_physics, p.translucent, p.sprite) = (0.96, false, true, Sprite::FromAge);
        p
    }

    /// `getLightColor` 返回 240：方块光满，天空光 0。
    fn light(&self, _: &SpriteParticle, _: f32, _: [f32; 2]) -> [f32; 2] {
        [0.0, 1.0]
    }
}

pub fn register(r: &mut Registrar) {
    let id = r.particle_type("cooking_particle", false);
    r.register_particle_provider(id, Cooking);
    let id = r.particle_type("stockpot_particle", false);
    r.register_particle_provider(id, Stew);
}
