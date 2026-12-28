//! 香薰的小粒子和大粒子，龙头滴的水和岩浆。大小、速度照各自的 Particle 类。

use modapi::client::particle::{ParticleCtx, ParticleProvider, ParticleRegistrar, ParticleTick, Sprite, SpriteParticle};
use modapi::{DVec3, Identifier, Registrar};

/// IncenseParticle：往上慢慢飘，不碰撞，最后四分之一淡掉。
struct Small;

impl ParticleProvider for Small {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let v = c.vel;
        let mut p = SpriteParticle::new(c);
        p.vel = v;
        p.quad_size = 0.15 + p.random.next_float() * 0.05;
        p.lifetime = 40 + p.random.next_int(20);
        (p.has_physics, p.translucent, p.alpha) = (false, true, 0.8);
        p.pick_sprite(c.sprites);
        p
    }

    fn tick(&self, p: &mut SpriteParticle, _: &mut ParticleTick) {
        if !p.grow_older() {
            return;
        }
        p.vel.x += (p.random.next_float() as f64 - 0.5) * 0.001;
        p.vel.z += (p.random.next_float() as f64 - 0.5) * 0.001;
        p.vel.y += 0.04 * 0.002;
        p.pos += p.vel;
        p.vel.x *= 0.95;
        p.vel.z *= 0.95;
        let done = p.age as f32 / p.lifetime as f32;
        p.alpha = if done > 0.75 { 0.8 * (1.0 - (done - 0.75) * 4.0) } else { 0.8 };
    }
}

/// IncenseSuspendedParticle、ButterflyIncenseLargeParticle、原版的孢子花：慢慢往下沉。
struct Drift {
    color: [f32; 3],
    /// 每 5 刻换一张。
    flaps: bool,
}

impl ParticleProvider for Drift {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let mut p = SpriteParticle::with_speed(c, DVec3::new(0.0, -0.8, 0.0));
        p.pos.y -= 0.125;
        p.old = p.pos;
        p.quad_size *= p.random.next_float() * 0.6 + 0.6;
        p.lifetime = 500 + p.random.next_int(501);
        (p.size, p.has_physics, p.friction, p.gravity, p.color) = ([0.01, 0.01], false, 1.0, 0.01, self.color);
        if !self.flaps {
            p.pick_sprite(c.sprites);
        }
        p
    }

    fn tick(&self, p: &mut SpriteParticle, t: &mut ParticleTick) {
        p.tick(t.level);
        if self.flaps {
            p.sprite = Sprite::At((p.age / 5 % 3) as usize);
        }
    }
}

/// FireflyIncenseLargeParticle：到处晃，一闪一闪，自己发光。
struct Firefly;

impl ParticleProvider for Firefly {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let v = c.vel;
        let mut p = SpriteParticle::new(c);
        p.vel = v;
        p.lifetime = 60 + p.random.next_int(40);
        p.quad_size = 0.08 + p.random.next_float() * 0.04;
        p.data[0] = 0.3 + p.random.next_float() as f64 * 0.4;
        (p.has_physics, p.translucent, p.alpha) = (false, true, 0.9);
        p
    }

    fn tick(&self, p: &mut SpriteParticle, _: &mut ParticleTick) {
        if !p.grow_older() {
            return;
        }
        let mut d = |k: f64| (p.random.next_float() as f64 - 0.5) * k;
        p.vel += DVec3::new(d(0.002), d(0.0005), d(0.002));
        let done = p.age as f32 / p.lifetime as f32;
        let fade = if done > 0.8 { 1.0 - (done - 0.8) * 5.0 } else { 1.0 };
        p.alpha = 0.9 * fade * ((p.age as f64 * p.data[0]).sin() as f32 * 0.4 + 0.6);
        p.pos += p.vel;
        p.vel.x *= 0.96;
        p.vel.z *= 0.96;
    }

    fn light(&self, _: &SpriteParticle, _: f32, _: [f32; 2]) -> [f32; 2] {
        [1.0, 1.0]
    }
}

/// CherryParticle：越落越往一边飘，转着落，落地或者撞墙就没。`data` 是往哪边飘、转速、转速的加速度。
struct Petal(f32);

impl ParticleProvider for Petal {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let mut p = SpriteParticle::new(c);
        let r = &mut p.random;
        let size = if r.next_float() < 0.5 { 0.05 } else { 0.075 } * self.0;
        p.data = [(r.next_float() as f64 * 60.0).to_radians(), (r.next_float() as f64 - 0.5) * 0.1, (r.next_float() as f64 - 0.5) * 0.002];
        (p.lifetime, p.quad_size, p.size) = (300, size, [size, size]);
        p.pick_sprite(c.sprites);
        p
    }

    fn tick(&self, p: &mut SpriteParticle, t: &mut ParticleTick) {
        if !p.grow_older() {
            return;
        }
        let f = ((p.age as f64 / 300.0).min(1.0)).powf(1.25) * 2.0 * 0.0025;
        let [side, spin, more] = p.data;
        p.vel += DVec3::new(side.cos() * f, -7.5e-4, side.sin() * f);
        p.data[1] = spin + more / 20.0;
        p.roll += (p.data[1] / 20.0) as f32;
        p.move_by(p.vel, t.level);
        if p.on_ground || p.age > 1 && (p.vel.x == 0.0 || p.vel.z == 0.0) {
            p.removed = true;
        }
    }
}

/// TapDripParticle：挂在龙头下 18 刻，每刻往下掉一滴。
struct Drip {
    color: [f32; 3],
    lava: bool,
    drop: Identifier,
}

impl ParticleProvider for Drip {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let mut p = SpriteParticle::new(c);
        (p.size, p.gravity, p.lifetime, p.color) = ([0.01, 0.01], 0.06 * 0.02, 18, self.color);
        p
    }

    fn tick(&self, p: &mut SpriteParticle, t: &mut ParticleTick) {
        if !p.grow_older() {
            return;
        }
        t.add_particle(self.drop, p.pos, p.vel);
        p.vel.y -= p.gravity as f64;
        p.move_by(p.vel, t.level);
        p.vel *= 0.02 * 0.98;
    }

    fn light(&self, _: &SpriteParticle, _: f32, world: [f32; 2]) -> [f32; 2] {
        if self.lava { [1.0, 1.0] } else { world }
    }
}

/// 掉下来的一滴（DripParticle.FallAndLandParticle）：落地就没。
struct Fall {
    color: [f32; 3],
    lava: bool,
}

impl ParticleProvider for Fall {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let mut p = SpriteParticle::new(c);
        p.lifetime = (64.0 / (p.random.next_float() * 0.8 + 0.2)) as i32;
        (p.size, p.gravity, p.color) = ([0.01, 0.01], 0.06, self.color);
        p
    }

    fn tick(&self, p: &mut SpriteParticle, t: &mut ParticleTick) {
        if !p.grow_older() {
            return;
        }
        p.vel.y -= p.gravity as f64;
        p.move_by(p.vel, t.level);
        p.vel *= 0.98;
        p.removed |= p.on_ground;
    }

    fn light(&self, _: &SpriteParticle, _: f32, world: [f32; 2]) -> [f32; 2] {
        if self.lava { [1.0, 1.0] } else { world }
    }
}

pub fn register(r: &mut Registrar) {
    for name in crate::decor::SCENTS {
        let id = r.particle_type(&format!("{name}_incense"), false);
        r.register_particle_provider(id, Small);
        let id = r.particle_type(&format!("{name}_incense_large"), false);
        match name {
            "spore" => r.register_particle_provider(id, Drift { color: [0.32, 0.5, 0.22], flaps: false }),
            "catnip" => r.register_particle_provider(id, Drift { color: [1.0; 3], flaps: false }),
            "butterfly" => r.register_particle_provider(id, Drift { color: [1.0; 3], flaps: true }),
            "firefly" => r.register_particle_provider(id, Firefly),
            "ginkgo" => r.register_particle_provider(id, Petal(1.5)),
            _ => r.register_particle_provider(id, Petal(1.0)),
        }
    }
    const WATER: [f32; 3] = [0.2, 0.3, 1.0];
    for (name, color, hang, lava) in [("water", WATER, WATER, false), ("lava", [1.0, 0.285_714_3, 0.083_333_336], [1.0; 3], true)] {
        let drop = r.particle_type(&format!("{name}_tap_fall"), false);
        r.register_particle_provider(drop, Fall { color, lava });
        let id = r.particle_type(&format!("{name}_tap_drip"), false);
        r.register_particle_provider(id, Drip { color: hang, lava, drop });
    }
}
