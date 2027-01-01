//! 烟花炸开的样子（FireworkParticles）：一支火箭的几颗星隔两刻一颗地炸，闪光、火花、拖尾、变色、闪烁。

use glam::DVec3;
use sim::item::{Burst, FireworkRef};

use crate::entities::{Kind, Particle, World};
use crate::options::SND_NEUTRAL;
use crate::sound::Sounds;

pub struct Show {
    pos: DVec3,
    vel: DVec3,
    firework: FireworkRef,
    life: u32,
}

pub const TRAIL: u8 = 1;
pub const TWINKLE: u8 = 2;

const STAR: [[f64; 2]; 6] = [[0.0, 1.0], [0.3455, 0.309], [0.9511, 0.309], [0.379_591_84, -0.126_530_61], [0.612_244_9, -0.804_081_63], [0.0, -0.359_183_67]];
const FACE: [[f64; 2]; 12] =
    [[0.0, 0.2], [0.2, 0.2], [0.2, 0.6], [0.6, 0.6], [0.6, 0.2], [0.2, 0.2], [0.2, 0.0], [0.4, 0.0], [0.4, -0.6], [0.2, -0.6], [0.2, -0.4], [0.0, -0.4]];

fn rgb(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0)
}

impl Show {
    pub fn new(pos: DVec3, vel: DVec3, firework: FireworkRef) -> Self {
        Self { pos, vel, firework, life: 0 }
    }

    /// 一刻。返回 false = 放完了。
    pub fn tick(&mut self, w: &mut World, snd: &mut Sounds, ear: DVec3) -> bool {
        let firework = self.firework.clone();
        let list = &firework.get().bursts;
        let n = list.len() as u32;
        let far = if self.pos.distance_squared(ear) >= 256.0 { "_far" } else { "" };
        let pitch = |s: &mut Sounds| 0.95 + s.rand() * 0.1;
        if n == 0 {
            // 没有星：冒一小团
            w.puff("smoke", self.pos, DVec3::splat(0.1), 4);
            return false;
        }
        if self.life == 0 {
            let large = n >= 3 || list.iter().any(|b| b.shape == 1);
            let p = pitch(snd);
            snd.play(SND_NEUTRAL, &format!("entity.firework_rocket.{}{far}", if large { "large_blast" } else { "blast" }), Some(self.pos.as_vec3()), 20.0, p);
        }
        if self.life % 2 == 0
            && let Some(b) = list.get(self.life as usize / 2)
        {
            self.burst(w, b);
        }
        self.life += 1;
        let twinkle = list.iter().any(|b| b.twinkle);
        if self.life <= n * 2 - 1 + if twinkle { 15 } else { 0 } {
            return true;
        }
        if twinkle {
            let p = 0.9 + snd.rand() * 0.15;
            snd.play(SND_NEUTRAL, &format!("entity.firework_rocket.twinkle{far}"), Some(self.pos.as_vec3()), 20.0, p);
        }
        false
    }

    fn burst(&self, w: &mut World, b: &Burst) {
        let mut put = |w: &mut World, v: DVec3| {
            let pick = |w: &mut World, l: &[u32]| l.get((w.rng.f() * l.len() as f32) as usize).map(|&c| rgb(c));
            let color = pick(w, &b.colors).unwrap_or([0.1; 3]);
            let fade = pick(w, &b.fade);
            let mut p = w.make(Kind::Star, self.pos, v, color);
            (p.fade, p.fx) = (fade.unwrap_or(color), if b.trail { TRAIL } else { 0 } | if b.twinkle { TWINKLE } else { 0 });
            w.add(p);
        };
        match b.shape {
            0 => ball(w, 0.25, 2, &mut put),
            1 => ball(w, 0.5, 4, &mut put),
            2 => outline(w, &STAR, false, &mut put),
            3 => outline(w, &FACE, true, &mut put),
            _ => {
                let (ox, oz) = (gauss(w) * 0.05, gauss(w) * 0.05);
                for _ in 0..70 {
                    let v = DVec3::new(self.vel.x * 0.5 + gauss(w) * 0.15 + ox, self.vel.y * 0.5 + w.rng.d() * 0.5, self.vel.z * 0.5 + gauss(w) * 0.15 + oz);
                    put(w, v);
                }
            }
        }
        let color = b.colors.first().map_or([1.0; 3], |&c| rgb(c));
        let p = w.make(Kind::Flash, self.pos, DVec3::ZERO, color);
        w.add(p);
    }
}

fn gauss(w: &mut World) -> f64 {
    let (a, b) = (w.rng.d().max(1e-9), w.rng.d());
    (-2.0 * a.ln()).sqrt() * (b * std::f64::consts::TAU).cos()
}

fn ball(w: &mut World, speed: f64, n: i32, put: &mut impl FnMut(&mut World, DVec3)) {
    for y in -n..=n {
        for x in -n..=n {
            for z in -n..=n {
                // 只要外面一层
                if y.abs() != n && x.abs() != n && z.abs() != n {
                    continue;
                }
                let mut j = |v: i32| v as f64 + (w.rng.d() - w.rng.d()) * 0.5;
                let v = DVec3::new(j(x), j(y), j(z));
                let len = v.length() / speed + gauss(w) * 0.05;
                put(w, v / len);
            }
        }
    }
}

fn outline(w: &mut World, c: &[[f64; 2]], flat: bool, put: &mut impl FnMut(&mut World, DVec3)) {
    use std::f64::consts::PI;
    const SPEED: f64 = 0.5;
    put(w, DVec3::new(c[0][0] * SPEED, c[0][1] * SPEED, 0.0));
    let base = w.rng.d() * PI;
    for step in 0..3 {
        let (sin, cos) = (base + step as f64 * PI * if flat { 0.034 } else { 0.34 }).sin_cos();
        for e in c.windows(2) {
            for k in 1..=4 {
                let t = k as f64 * 0.25;
                let (x, y) = ((e[0][0] + (e[1][0] - e[0][0]) * t) * SPEED, (e[0][1] + (e[1][1] - e[0][1]) * t) * SPEED);
                for flip in [-1.0, 1.0] {
                    put(w, DVec3::new(x * cos * flip, y, x * sin * flip));
                }
            }
        }
    }
}

/// 火花的一刻（SparkParticle.tick 里和移动无关的部分）。拖尾时返回新冒出来的一颗。
pub fn age(p: &mut Particle) -> Option<Particle> {
    if p.age > p.lifetime / 2 {
        for (c, to) in p.color.iter_mut().zip(p.fade) {
            *c += (to - *c) * 0.2;
        }
    }
    (p.fx & TRAIL != 0 && p.age < p.lifetime / 2 && (p.age + p.lifetime) % 2 == 0).then(|| {
        let mut q = p.clone();
        (q.old, q.delta, q.age, q.fx) = (p.pos, DVec3::ZERO, p.lifetime / 2, p.fx & !TRAIL);
        q
    })
}
