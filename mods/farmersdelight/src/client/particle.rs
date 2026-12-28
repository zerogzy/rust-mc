//! 蒸汽（SteamParticle）、星星和火花。

use modapi::client::particle::{ParticleCtx, ParticleProvider, ParticleRegistrar, ParticleTick, SpriteParticle};
use modapi::{Identifier, Registrar};

struct Steam;

impl ParticleProvider for Steam {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let v = c.vel;
        let mut p = SpriteParticle::new(c);
        p.pos.y += 0.3;
        p.old = p.pos;
        p.quad_size *= 2.0;
        p.lifetime = 80 + p.random.next_int(50);
        p.vel = v;
        p.vel.y += p.random.next_float() as f64 / 500.0;
        (p.size, p.gravity, p.alpha, p.translucent) = ([0.25, 0.25], 3.0e-6, 0.6, true);
        p
    }

    fn tick(&self, p: &mut SpriteParticle, t: &mut ParticleTick) {
        if !p.grow_older() || p.alpha <= 0.0 {
            p.removed = true;
            return;
        }
        let mut drift = || p.random.next_float() as f64 / 5000.0 * if p.random.next_float() < 0.5 { 1.0 } else { -1.0 };
        let (x, z) = (drift(), drift());
        p.vel.x += x;
        p.vel.z += z;
        p.vel.y -= p.gravity as f64;
        p.move_by(p.vel, t.level);
        if p.age >= p.lifetime - 60 && p.alpha > 0.01 {
            p.alpha -= 0.02;
        }
    }
}

/// 喂狗、喂马时冒的星星。
struct Star;

impl ParticleProvider for Star {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let v = c.vel;
        let mut p = SpriteParticle::new(c);
        p.vel = v;
        p.pick_sprite(c.sprites);
        p
    }
}

/// 返回蒸汽的 id。
pub fn register(r: &mut Registrar) -> Identifier {
    for n in ["star", "sparkle"] {
        let id = r.particle_type(n, false);
        r.register_particle_provider(id, Star);
    }
    let steam = r.particle_type("steam", false);
    r.register_particle_provider(steam, Steam);
    steam
}
