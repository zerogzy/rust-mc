//! 世界里的特效：曳光、爆炸、碎屑、血、烟迹（EffectRegistry 的那张表）。
//! 时间是枪的钟（毫秒）；粒子每秒走 20 步，画的时候插值。

use glam::{Quat, Vec4};
use modapi::client::models::QuadVertex as FxVertex;
use modapi::{DVec3, Mat4, Vec3};

use super::look::{Paint, texture};
use super::motion::rand_look;

/// 贴图里第 i 格（从左到右、从上到下）：u0 v0 u1 v1。
pub fn cell(rows: u32, cols: u32, i: u32) -> [f32; 4] {
    let (c, r) = ((i % cols) as f32 / cols as f32, (i / cols) as f32 / rows as f32);
    [c, r, c + 1.0 / cols as f32, r + 1.0 / rows as f32]
}

/// 播一遍的序列帧；播完了就没有了。
pub fn once(rows: u32, cols: u32, fps: f64, ms: f64) -> Option<[f32; 4]> {
    let i = (ms / 1000.0 * fps) as u32;
    (i < rows * cols).then(|| cell(rows, cols, i))
}

pub fn ease_out(v: f32, p: f32) -> f32 {
    v * (p * std::f32::consts::FRAC_PI_2).cos()
}

/// 一开始猛地出来、后半截慢慢没。
fn swell(p: f32) -> f32 {
    use std::f32::consts::FRAC_PI_2;
    if p < 0.01 {
        (p / 0.01 * FRAC_PI_2).sin()
    } else if p > 0.5 {
        ((p - 0.5) / 0.5 * FRAC_PI_2).cos()
    } else {
        1.0
    }
}

struct Kind {
    texture: &'static str,
    sheet: (u32, u32),
    /// 0 = 随机挑一格不动。
    fps: f64,
    ms: f64,
    size: f32,
    add: bool,
    glow: bool,
    fade: bool,
    turns: f32,
    gravity: f64,
}

static KINDS: [(&str, Kind); 5] = [
    ("explosion", Kind { texture: "explosion_new", sheet: (9, 9), fps: 60.0, ms: 1350.0, size: 6.0, add: true, glow: true, fade: false, turns: 0.0, gravity: 0.0 }),
    ("explosion_big", Kind { texture: "explosion_new", sheet: (9, 9), fps: 60.0, ms: 1400.0, size: 9.0, add: true, glow: true, fade: false, turns: 0.0, gravity: 0.0 }),
    ("debris", Kind { texture: "dirt3x3", sheet: (3, 3), fps: 0.0, ms: 1000.0, size: 0.2, add: true, glow: false, fade: true, turns: 0.5, gravity: 10.0 }),
    ("blood", Kind { texture: "blood", sheet: (2, 2), fps: 0.0, ms: 2000.0, size: 0.15, add: false, glow: false, fade: true, turns: 0.0, gravity: 2.0 }),
    ("blood_mist", Kind { texture: "blood2", sheet: (1, 1), fps: 0.0, ms: 3000.0, size: 1.0, add: false, glow: false, fade: true, turns: 0.01, gravity: 0.01 }),
];

struct Spark {
    kind: &'static Kind,
    pos: [DVec3; 2],
    vel: DVec3,
    born: f64,
    roll: f32,
    cell: u32,
    size: f32,
}

struct Streak {
    from: DVec3,
    to: DVec3,
    born: f64,
    roll: f32,
    ms: f64,
    turns: f32,
    /// 条、正面的宽。
    blade: f32,
    face: f32,
}

/// 烟迹的一小段：这一刻的位置和速度、上一刻的。
struct Puff {
    at: [(DVec3, DVec3); 2],
    born: f64,
    width: f32,
    alpha: f32,
    fresh: bool,
}

/// 从哪看：世界（相对相机）→ 裁剪空间，加上相机的三个方向。
pub struct Eye {
    pub pos: DVec3,
    pub clip: Mat4,
    pub q: Quat,
}

#[derive(Default)]
pub struct Effects {
    sparks: Vec<Spark>,
    streaks: Vec<Streak>,
    puffs: Vec<Puff>,
}

fn gauss() -> f64 {
    (-2.0 * rand_look().max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * rand_look()).cos()
}

fn around(r: f64, cos: f64) -> DVec3 {
    let (t, s) = (std::f64::consts::TAU * rand_look(), (1.0 - cos * cos).max(0.0).sqrt());
    DVec3::new(r * s * t.cos(), r * cos, r * s * t.sin())
}

/// 弹道尾迹：宽、浓。
pub fn trail(name: &str) -> Option<(f32, f32)> {
    Some(match name {
        "chem_trail" => (0.8, 1.0),
        "grenade_trail" => (0.4, 0.4),
        "javelin_trail" => (1.2, 1.0),
        _ => return None,
    })
}

impl Effects {
    /// 爆炸、碎屑、血。scale：伤害（血）或者身子多大（血雾）。
    pub fn burst(&mut self, now: f64, name: &str, pos: DVec3, scale: f32) {
        let Some((_, kind)) = KINDS.iter().find(|k| k.0 == name) else { return };
        let count = match name {
            "debris" => 10,
            "blood" => (50.0 * scale / 20.0).clamp(0.0, 50.0).round() as u32,
            "blood_mist" => 1 + (rand_look() * 9.0) as u32,
            _ => 1,
        };
        for _ in 0..count {
            if self.sparks.len() > 500 {
                self.sparks.remove(0);
            }
            let vel = match name {
                "debris" => around(((gauss() * 0.5 + 0.25) * 3.0).clamp(0.25, 2.0), rand_look()),
                "blood" => around(((gauss() * 0.5 + 0.25) * 0.3).clamp(0.25, 2.0), rand_look()),
                "blood_mist" => around(0.03, 2.0 * rand_look() - 1.0),
                _ => DVec3::ZERO,
            };
            let size = if name == "blood_mist" { (scale / 1.5).clamp(0.0, 1.0) } else { kind.size };
            let cells = kind.sheet.0 * kind.sheet.1;
            self.sparks.push(Spark { kind, pos: [pos; 2], vel, born: now, roll: (rand_look() * 360.0) as f32, cell: (rand_look() * cells as f64) as u32, size });
        }
    }

    /// 子弹划过去的光。
    pub fn tracer(&mut self, now: f64, name: &str, from: DVec3, to: DVec3) {
        let (ms, turns, blade, face) = match name {
            "tracer" => (200.0, 3.0, 0.2, 0.1),
            "tracer_025" => (200.0, 3.0, 0.1, 0.05),
            "tracerminigun" => (100.0, 0.0, 0.3, 0.3),
            _ => return,
        };
        self.streaks.push(Streak { from, to, born: now, roll: (rand_look() * 360.0) as f32, ms, turns, blade, face });
    }

    /// 弹丸这一刻走过的一段；old = 上一刻的位置和速度。
    pub fn puff(&mut self, now: f64, (width, alpha): (f32, f32), old: (DVec3, DVec3), new: (DVec3, DVec3)) {
        self.puffs.push(Puff { at: [old, new], born: now, width, alpha, fresh: true });
    }

    pub fn tick(&mut self, now: f64) {
        self.sparks.retain(|s| now - s.born < s.kind.ms);
        self.streaks.retain(|s| now - s.born < s.ms);
        self.puffs.retain(|p| now - p.born < 1500.0);
        for s in &mut self.sparks {
            s.pos[0] = s.pos[1];
            s.vel.y -= 0.04 * s.kind.gravity;
            s.pos[1] += s.vel;
            s.vel *= 0.96;
        }
        for p in &mut self.puffs {
            p.fresh = now - p.born < 25.0;
        }
    }

    pub fn draw(&self, now: f64, pt: f32, eye: &Eye, paint: &mut Paint, light: impl Fn(DVec3) -> f32) {
        let (right, up, fwd) = (eye.q * Vec3::X, eye.q * Vec3::Y, eye.q * Vec3::NEG_Z);
        let vert = |p: Vec3, u: f32, v: f32, c: [f32; 4]| FxVertex { pos: (eye.clip * Vec4::new(p.x, p.y, p.z, 1.0)).to_array(), uv: [u, v, 0.0, 0.0], color: c, flags: 1 };
        // 烟在最下面，再是血和碎屑，最后是发光的
        if !self.puffs.is_empty() {
            let mut quads = Vec::new();
            for p in &self.puffs {
                let k = ((now - p.born) / 1500.0).clamp(0.0, 1.0) as f32;
                let b = light(p.at[1].0);
                let c = [b, b, b, ease_out(p.alpha, k)];
                let side = |v: DVec3| fwd.cross(v.as_vec3()).try_normalize().unwrap_or(right) * p.width * 0.5;
                let [(a, av), (z, zv)] = p.at;
                let (a, z) = ((a + av - eye.pos).as_vec3(), (z + zv * if p.fresh { pt as f64 } else { 1.0 } - eye.pos).as_vec3());
                let (sa, sz) = (side(av), side(zv));
                quads.extend([vert(z + sz, 1.0, 1.0, c), vert(z - sz, 1.0, 0.0, c), vert(a - sa, 0.0, 0.0, c), vert(a + sa, 0.0, 1.0, c)]);
            }
            paint.fx(texture("pointblank:textures/effect/chem_trail.png"), None, false, &quads);
        }
        for add in [false, true] {
            for s in self.sparks.iter().filter(|s| s.kind.add == add) {
                let ms = now - s.born;
                let k = s.kind;
                let uv = if k.fps > 0.0 { once(k.sheet.0, k.sheet.1, k.fps, ms) } else { Some(cell(k.sheet.0, k.sheet.1, s.cell)) };
                let Some([u0, v0, u1, v1]) = uv else { continue };
                let p = (ms / k.ms).clamp(0.0, 1.0) as f32;
                let b = if k.glow { 1.0 } else { light(s.pos[1]) };
                let c = [b, b, b, if k.fade { swell(p) } else { 1.0 }];
                let at = (s.pos[0].lerp(s.pos[1], pt as f64) - eye.pos).as_vec3();
                let (sin, cos) = (-(s.roll + k.turns * 360.0 * p)).to_radians().sin_cos();
                let (x, y) = ((right * cos + up * sin) * s.size, (up * cos - right * sin) * s.size);
                let quad = [vert(at - x - y, u1, v1, c), vert(at - x + y, u1, v0, c), vert(at + x + y, u0, v0, c), vert(at + x - y, u0, v1, c)];
                paint.fx(texture(&format!("pointblank:textures/effect/{}.png", k.texture)), None, add, &quad);
            }
        }
        let mut quads = Vec::new();
        for s in &self.streaks {
            let (a, d) = ((s.from - eye.pos).as_vec3(), (s.to - s.from).as_vec3());
            let len = d.length();
            let t = (now - s.born) as f32 / 1000.0;
            let start = (300.0 * t).clamp(0.0, len);
            let end = (start + (len * 0.5).clamp(0.1, 10.0)).clamp(1.0, len.max(1.0));
            let mid = start + (end - start) * 0.5;
            if len < 1e-3 || mid >= len {
                continue;
            }
            let dir = d / len;
            let roll = s.roll + s.turns * 360.0 * (t * 1000.0 / s.ms as f32);
            beam(&mut quads, a + dir * mid, dir, (end - start) * 0.5, s.blade, roll, 2, &vert);
            let (at, w) = (a + dir * mid, s.face * 0.5);
            let (x, y) = (right * w, up * w);
            for _ in 0..2 {
                let c = [1.0; 4];
                quads.extend([vert(at - x - y, 1.0, 1.0, c), vert(at - x + y, 1.0, 0.0, c), vert(at + x + y, 0.75, 0.0, c), vert(at + x - y, 0.75, 1.0, c)]);
            }
        }
        if !quads.is_empty() {
            paint.fx(texture("pointblank:textures/effect/tracers2.png"), None, true, &quads);
        }
    }

    /// 火箭屁股后面的火：从喷口往后 1.3 格。
    pub fn plume(&self, paint: &mut Paint, eye: &Eye, nozzle: DVec3, back: Vec3, roll: f32) {
        let vert = |p: Vec3, u: f32, v: f32, c: [f32; 4]| FxVertex { pos: (eye.clip * Vec4::new(p.x, p.y, p.z, 1.0)).to_array(), uv: [u, v, 0.0, 0.0], color: c, flags: 1 };
        let at = (nozzle - eye.pos).as_vec3();
        let mut quads = Vec::new();
        beam(&mut quads, at + back * 0.65, back, 0.65, 0.7, roll, 1, &vert);
        let q = Quat::from_rotation_arc(Vec3::NEG_Z, back) * Quat::from_rotation_z(-roll.to_radians());
        let (x, y) = (q * Vec3::X * 0.35, q * Vec3::Y * 0.35);
        let (m, c) = (at + back * 0.65, [1.0; 4]);
        quads.extend([vert(m + x - y, 1.0, 1.0, c), vert(m - x - y, 0.75, 1.0, c), vert(m - x + y, 0.75, 0.0, c), vert(m + x + y, 1.0, 0.0, c)]);
        paint.fx(texture("pointblank:textures/effect/tracers2.png"), None, true, &quads);
    }
}

/// 两片交叉的光条（贴图左边四分之三），中心在 at。
#[allow(clippy::too_many_arguments)]
fn beam(out: &mut Vec<FxVertex>, at: Vec3, dir: Vec3, half: f32, width: f32, roll: f32, bright: u32, vert: &impl Fn(Vec3, f32, f32, [f32; 4]) -> FxVertex) {
    let q = Quat::from_rotation_arc(Vec3::NEG_Z, dir);
    for k in 0..2 {
        let w = q * Quat::from_rotation_z(roll.to_radians() + k as f32 * std::f32::consts::FRAC_PI_2) * Vec3::Y * width * 0.5;
        let (a, b, c) = (at - dir * half, at + dir * half, [1.0; 4]);
        for _ in 0..bright {
            out.extend([vert(b + w, 0.75, 1.0, c), vert(a + w, 0.0, 1.0, c), vert(a - w, 0.0, 0.0, c), vert(b - w, 0.75, 0.0, c)]);
        }
    }
}
