//! 子弹打中谁、榴弹和火箭怎么飞（HitScan、SlowProjectile、GenericThrowableProjectile、TopDownAttackTrajectory）。

use glam::{DQuat, DVec3, IVec3};

use sim::collide::{BlockHit, cast};
use sim::mob::{Kind, Mob, Mobs};
use std::f64::consts::FRAC_PI_2;
use world::blocks::reg;
use world::{AIR, BlockId};

use super::data::Shot;
use super::effects::{Effects, trail};
use super::motion::{rand, rand_look};
use crate::interact::EditWorld;
use crate::options::{SND_BLOCK, SND_PLAYER};

/// 打枪要碰到的外面的东西。
pub struct Field<'a, W> {
    pub w: &'a mut W,
    pub lv: &'a mut sim::level::Level,
    pub mobs: &'a mut Mobs,
    pub fx: &'a mut crate::fx::Fx,
    pub ride: Option<u32>,
    pub eye: DVec3,
    /// 子弹最远飞多远（看得见的范围）。
    pub reach: f64,
}

pub struct Hit {
    pub at: DVec3,
    pub mob: Option<usize>,
    pub block: Option<BlockHit>,
    /// 一路打碎的玻璃。
    pub broken: Vec<IVec3>,
}

/// 子弹能打碎的。
fn fragile(id: BlockId) -> bool {
    let n = reg().block(id).name;
    n == "glass" || n.ends_with("_stained_glass") || n.ends_with("glass_pane")
}

fn at_mob(mobs: &Mobs, ride: Option<u32>, from: DVec3, to: DVec3, fat: f64, max: f64) -> Option<(usize, f64)> {
    let reach = (to - from).length() + 4.0;
    let near = |m: &Mob| m.alive() && Some(m.id) != ride && m.pos.distance_squared(from) < reach * reach;
    let hits = mobs.list.iter().enumerate().filter(|(_, m)| near(m));
    hits.filter_map(|(i, m)| m.bbox().inflate(DVec3::splat(fat)).ray(from, to).map(|k| (i, k))).filter(|h| h.1 < max).min_by(|a, b| a.1.total_cmp(&b.1))
}

/// 一条线打过去。bullet：是子弹（穿过树叶、打碎玻璃）。
pub fn trace<W: EditWorld>(f: &Field<W>, from: DVec3, dir: DVec3, range: f64, bullet: bool) -> Hit {
    let to = from + dir * range;
    let mut broken: Vec<(IVec3, f64)> = Vec::new();
    let mut wall = None;
    for _ in 0..64 {
        let gone = |p: IVec3, id: BlockId| bullet && (reg().tag(id, "leaves") || broken.iter().any(|b| b.0 == p));
        let Some(h) = cast(&*f.w, from, to, gone) else { break };
        let far = h.point.distance(from);
        if bullet && fragile(f.w.block(h.pos.x, h.pos.y, h.pos.z)) {
            broken.push((h.pos, far));
            continue;
        }
        wall = Some((h, far));
        break;
    }
    let stop = wall.as_ref().map_or(1.0, |w| w.1 / range);
    let mob = at_mob(f.mobs, f.ride, from, to, 0.3, stop);
    let end = mob.map_or(stop, |m| m.1) * range;
    broken.retain(|b| b.1 < end);
    Hit { at: from + dir * end, mob: mob.map(|m| m.0), block: if mob.is_none() { wall.map(|w| w.0) } else { None }, broken: broken.into_iter().map(|b| b.0).collect() }
}

/// 打偏一点。
pub fn scatter(dir: DVec3, k: f64) -> DVec3 {
    (dir + DVec3::new(rand() - 0.5, rand() - 0.5, rand() - 0.5) * 2.0 * k).normalize()
}

fn headshot(m: &Mob, at: DVec3) -> bool {
    let (b, h) = (m.bbox(), m.height());
    // 眼睛大概在身高的 85 %
    let eye = h * 0.85;
    let top = b.max.y + h * 0.1 + if m.baby() { 0.5 } else { 0.0 };
    let lo = DVec3::new(b.min.x - 0.301, b.min.y + eye - h * 0.12, b.min.z - 0.301);
    let hi = DVec3::new(b.max.x + 0.301, top, b.max.z + 0.301);
    at.cmpge(lo).all() && at.cmple(hi).all()
}

/// 一发子弹的后果。heard：每只动物上次响是什么时候。
pub fn strike<W: EditWorld>(f: &mut Field<W>, fx: &mut Effects, now: f64, hit: &Hit, damage: f64, heard: &mut Vec<(u32, f64)>) {
    if !hit.broken.is_empty() {
        crate::interact::edit(f.w, f.lv, |e| {
            for &p in &hit.broken {
                let id = e.get(p);
                if id != AIR {
                    e.destroy(p, id, None, true);
                }
            }
        });
    }
    if hit.block.is_some() {
        f.fx.world.puff("smoke", hit.at, DVec3::ZERO, 5);
    }
    let (Some(i), from) = (hit.mob, f.eye) else { return };
    let m = &f.mobs.list[i];
    let head = headshot(m, hit.at);
    let far = hit.at.distance(from);
    let damage = damage * if head { 3.0 } else { 1.0 } * (1.0 - (far / 200.0 * 0.5).powi(6)).clamp(0.0, 1.0);
    let (id, pos, size, gore) = (m.id, m.pos, m.bbox(), m.kind != Kind::Scarecrow);
    heard.retain(|h| now - h.1 <= 100.0);
    if gore && !heard.iter().any(|h| h.0 == id) {
        heard.push((id, now));
        let name = if head { "guns.hit_headshot" } else if damage < 15.0 { "guns.hit_light" } else { "guns.hit_heavy" };
        f.fx.sounds.play(SND_PLAYER, name, Some(pos.as_vec3()), 3.0, 1.0);
    }
    f.mobs.shoot(&crate::interact::Sight(&*f.w), i, damage as f32, from);
    if gore {
        fx.burst(now, "blood", hit.at, damage as f32);
        if f.mobs.get(id).is_none_or(|m| !m.alive()) {
            let s = size.max - size.min;
            fx.burst(now, "blood_mist", size.center(), ((s.x + s.y + s.z) / 3.0) as f32);
        }
    }
}

/// 炸。返回给镜头用的：(在哪, 威力)。
fn blast<W: EditWorld>(f: &mut Field<W>, fx: &mut Effects, now: f64, at: DVec3, s: &Shot) -> (DVec3, f32) {
    crate::interact::edit(f.w, f.lv, |e| e.explode_loud(at, s.power, s.volume.max(4.01)));
    for b in &s.blasts {
        fx.burst(now, b, at, 1.0);
    }
    (at, s.power)
}

/// 在天上飞的榴弹、火箭、手雷。
pub struct Missile {
    pub item: &'static str,
    shot: &'static Shot,
    pub pos: [DVec3; 2],
    pub vel: DVec3,
    target: Option<u32>,
    dive: Option<Box<Dive>>,
    age: u32,
    pub roll: f32,
    /// 上一刻留烟的位置和速度。
    smoke: Option<(DVec3, DVec3)>,
}

impl Missile {
    /// to：准星指着的那点（要锁定的话是目标）。
    pub fn new(item: &'static str, shot: &'static Shot, at: DVec3, dir: DVec3, to: DVec3, target: Option<u32>) -> Self {
        let dive = if shot.top_down && target.is_some() { Dive::new(at, to, shot.speed) } else { None };
        Self { item, shot, pos: [at; 2], vel: dir.normalize_or_zero() * shot.speed * 0.05, target, dive: dive.map(Box::new), age: 0, roll: (rand_look() * 360.0) as f32, smoke: None }
    }

    /// 屁股后面该有火吗。
    pub fn burning(&self) -> bool {
        self.shot.trails.iter().any(|t| t == "rocket_exhaust_plume") && self.dive.as_ref().is_none_or(|d| d.phase != Leg::Launch)
    }

    /// 走一刻。返回 Some = 炸了。
    pub fn tick<W: EditWorld>(&mut self, f: &mut Field<W>, fx: &mut Effects, now: f64) -> Option<(DVec3, f32)> {
        self.age += 1;
        if self.shot.ricochet {
            return self.bounce(f, fx, now);
        }
        let (from, to);
        if let Some(d) = &mut self.dive {
            if d.tick() {
                f.fx.sounds.play(SND_PLAYER, "guns.ignite", Some(d.end.as_vec3()), 4.0, 1.0);
            }
            if let Some(m) = self.target.and_then(|t| f.mobs.get(t)) {
                d.aim(m.pos);
            }
            if d.phase == Leg::Over {
                return Some(blast(f, fx, now, d.end, self.shot));
            }
            (from, to, self.vel) = (d.start, d.end, d.vel);
        } else {
            self.vel.y -= self.shot.gravity;
            (from, to) = (self.pos[1], self.pos[1] + self.vel);
        }
        if !f.w.open(to) {
            return Some((to, 0.0));
        }
        let wall = cast(&*f.w, from, to, |_, _| false);
        let k = wall.as_ref().map_or(1.0, |h| h.point.distance(from) / (to - from).length());
        if let Some((i, _)) = at_mob(f.mobs, f.ride, from, to, 1.0, k) {
            let at = f.mobs.list[i].pos;
            return Some(blast(f, fx, now, at, self.shot));
        }
        if let Some(h) = wall {
            f.fx.world.puff("smoke", h.point, DVec3::ZERO, 5);
            return Some(blast(f, fx, now, h.point, self.shot));
        }
        self.pos = [from, to];
        if self.age > 200 {
            return Some(blast(f, fx, now, to, self.shot));
        }
        let back = (to - self.vel.normalize_or_zero() * 2.0, self.vel);
        if let (Some(kind), Some(old)) = (self.shot.trails.iter().find_map(|t| trail(t)), self.smoke) {
            fx.puff(now, kind, old, back);
        }
        self.smoke = Some(back);
        None
    }

    /// 手雷：碰到东西弹开，到时间炸。
    fn bounce<W: EditWorld>(&mut self, f: &mut Field<W>, fx: &mut Effects, now: f64) -> Option<(DVec3, f32)> {
        let (from, g) = (self.pos[1], self.shot.gravity);
        let to = from + self.vel;
        let wall = cast(&*f.w, from, to, |_, _| false);
        let k = wall.as_ref().map_or(1.0, |h| h.point.distance(from) / (to - from).length().max(1e-9));
        let mut turn = |n: IVec3, v: DVec3| {
            let mut v = DVec3::new(v.x * if n.x != 0 { -0.5 } else { 0.7 }, v.y * if n.y != 0 { -0.2 } else { 0.7 }, v.z * if n.z != 0 { -0.5 } else { 0.7 });
            if n.y != 0 && v.y < g {
                v.y = 0.0;
            }
            self.vel = v;
        };
        let v = to - from;
        if let Some((i, _)) = at_mob(f.mobs, f.ride, from, to, 0.3, k) {
            if v.length_squared() > 0.01 {
                f.mobs.shoot(&crate::interact::Sight(&*f.w), i, 0.5, from);
            }
            let a = v.abs();
            let axis = if a.x >= a.y && a.x >= a.z { IVec3::X } else if a.y >= a.z { IVec3::Y } else { IVec3::Z };
            turn(axis, v);
            self.vel *= DVec3::new(0.3, 1.0, 0.3);
        } else if let Some(h) = wall {
            if v.length_squared() > 0.01 {
                let b = reg().block(f.w.block(h.pos.x, h.pos.y, h.pos.z));
                f.fx.sounds.play(SND_BLOCK, b.sounds[1], Some(h.point.as_vec3()), 1.0, 1.0);
            }
            turn(h.normal, v);
        }
        self.pos = [from, from + self.vel];
        let wet = crate::interact::fluid_at(&*f.w, self.pos[1]).is_some();
        self.vel *= if wet { 0.8 } else { 0.99 };
        self.vel.y -= g;
        (self.age as f64 * 50.0 >= self.shot.life).then(|| blast(f, fx, now, self.pos[1], self.shot))
    }
}

/// 攻顶弹道走到哪一段。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Leg {
    Launch,
    Climb,
    Turn,
    Descend,
    Over,
}

/// 标枪导弹：先软发射，爬升，转头，从上往下扎。
struct Dive {
    target: DVec3,
    dir: DVec3,
    /// 平飞速度、现在的速度、爬升后段的速度（格/刻）。
    top: f64,
    speed: f64,
    cruise: f64,
    climb_ticks: i32,
    dive_ticks: i32,
    climb: DVec3,
    summit: DVec3,
    vel: DVec3,
    start: DVec3,
    end: DVec3,
    axis: Option<DVec3>,
    phase: Leg,
    fix: Option<DVec3>,
    bend: f64,
    bends: i32,
    straight: i32,
    slow: f64,
    accel: f64,
}

const SOFT: f64 = 0.5;

/// 改一下除数，让它正好除尽。
fn even(a: f64, b: f64) -> f64 {
    a / (a / b).round()
}

fn level(from: DVec3, to: DVec3) -> DVec3 {
    DVec3::Y.cross((to - from).cross(DVec3::Y)).normalize_or_zero()
}

fn spin(v: DVec3, axis: DVec3, angle: f64) -> DVec3 {
    DQuat::from_axis_angle(axis.normalize_or(DVec3::X), angle) * v
}

impl Dive {
    fn curve() -> f64 {
        15f64.to_radians()
    }

    /// 太近或者角度不对就飞不了（改走直线）。
    fn new(from: DVec3, target: DVec3, speed: f64) -> Option<Self> {
        let line = target - from;
        if line.length() < 25.0 {
            return None;
        }
        let dir = line.normalize();
        if dir.dot(DVec3::NEG_Y) > 10f64.to_degrees().cos() {
            return None;
        }
        let base = from + dir * 5.0;
        let top = speed * 0.05;
        let radius = top * 0.75 * 0.5 / (Self::curve() * 0.5).sin();
        let pivot = target - level(base, target) * (radius / 30f64.to_radians().tan()) + DVec3::Y * radius;
        let up = pivot - base;
        let alpha = -(radius / up.length()).asin();
        let tilt = up.normalize().dot(level(base, pivot)).clamp(-1.0, 1.0).acos();
        let launch = tilt.abs() + alpha.abs();
        if !(launch <= FRAC_PI_2) {
            return None;
        }
        let climb = spin(up, up.cross(DVec3::Y), -alpha) * alpha.cos();
        // 软发射：先直着出来，再一点点抬头
        let mut bend = 20f64.to_radians();
        if bend > launch {
            bend = launch / 10.0;
        }
        let bend = even(launch, bend);
        let r = SOFT * 0.5 / (bend * 0.5).sin();
        let bends = (launch / bend).round();
        let turn = 2.0 * r * (bend * (bends - 1.0) * 0.5).sin() * 0.5 / (bend * bends * 0.5).cos();
        let run = 5.0 - turn;
        let straight = (run / SOFT).round() as i32;
        Some(Self {
            target,
            dir,
            top,
            speed: top,
            cruise: top,
            climb_ticks: 0,
            dive_ticks: 0,
            climb,
            summit: base + climb,
            vel: dir * SOFT,
            start: from,
            end: from,
            axis: None,
            phase: Leg::Launch,
            fix: None,
            bend,
            bends: bends as i32,
            straight,
            slow: if straight > 0 { even(run, SOFT) } else { SOFT },
            accel: 0.25,
        })
    }

    /// 走一刻；返回 true = 主发动机刚点着。
    fn tick(&mut self) -> bool {
        let old = self.phase;
        match self.phase {
            Leg::Launch => self.launch(),
            Leg::Climb => self.rise(),
            Leg::Turn => self.turn(),
            Leg::Descend => self.fall(),
            Leg::Over => {}
        }
        (self.start, self.end) = (self.end, self.end + self.vel);
        if self.phase != Leg::Over
            && let Some(t) = self.fix.take()
        {
            let now = self.vel.cross(DVec3::Y).normalize_or_zero();
            let new = (t - self.end).cross(DVec3::Y).normalize_or_zero();
            self.vel = spin(self.vel, DVec3::Y, now.dot(new).abs().min(1.0).acos());
            self.target = t;
        }
        old == Leg::Launch && self.phase != Leg::Launch
    }

    fn aim(&mut self, t: DVec3) {
        if t.distance_squared(self.target) >= 0.001 && !matches!(self.phase, Leg::Launch | Leg::Turn) {
            self.fix = Some(t);
        }
    }

    fn launch(&mut self) {
        if self.straight > 0 {
            self.vel = self.dir * self.slow;
            self.straight -= 1;
        } else if self.bends > 0 {
            self.vel = spin(self.vel.normalize() * SOFT, self.dir.cross(DVec3::Y), self.bend);
            self.bends -= 1;
        } else {
            self.climb = self.summit - self.end;
            let far = self.climb.length();
            self.accel = even(self.top - SOFT, self.accel);
            let mut n = ((self.top - SOFT) / self.accel).round();
            let run = (self.top + SOFT - self.accel) * 0.5 * n;
            if run > far {
                n = ((-SOFT + (SOFT * SOFT + 2.0 * self.accel * far).sqrt()) / self.accel).round();
            }
            let rest = far - run;
            self.cruise = self.top;
            self.climb_ticks = n as i32;
            if rest > self.top {
                self.cruise = even(rest, self.top);
                self.climb_ticks += (rest / self.cruise).round() as i32;
            }
            (self.speed, self.phase) = (SOFT, Leg::Climb);
            self.rise();
        }
    }

    fn rise(&mut self) {
        self.vel = self.climb.normalize_or(DVec3::Y) * self.speed;
        self.climb_ticks -= 1;
        if self.climb_ticks < 0 {
            self.phase = Leg::Turn;
            self.turn();
        } else if self.speed < self.top - self.accel {
            self.speed += self.accel;
        } else {
            self.speed = self.cruise;
        }
    }

    fn turn(&mut self) {
        self.speed = self.top * 0.75;
        let to = self.target - self.start;
        let v = self.vel.normalize();
        self.vel = v * self.speed;
        let like = to.normalize().dot(v).clamp(-1.0, 1.0);
        let side = to.cross(DVec3::NEG_Y);
        match self.axis {
            Some(a) if side.dot(a) > 0.0 && like < std::f64::consts::FRAC_1_SQRT_2 => self.axis = Some(side),
            None => self.axis = Some(side),
            _ => {}
        }
        if like.acos() < Self::curve() {
            let to = self.target - self.end;
            self.phase = Leg::Descend;
            self.speed = even(to.length(), self.speed);
            self.dive_ticks = (to.length() / self.speed).round() as i32;
            self.vel = to.normalize() * self.speed;
            self.fall();
        } else {
            self.vel = spin(self.vel, self.axis.unwrap(), Self::curve());
        }
    }

    fn fall(&mut self) {
        self.dive_ticks -= 1;
        if self.speed < self.top {
            self.speed += self.accel;
        }
        let (a, b, far) = (self.target - self.start, self.target - self.end, self.vel.length_squared());
        let near = a.length_squared() < far && b.length_squared() < far && self.vel.cross(a).length() / far.sqrt() < 0.5;
        if self.dive_ticks < -5 || near {
            self.phase = Leg::Over;
        } else {
            self.vel = b.normalize_or(DVec3::NEG_Y) * self.speed;
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javelin() {
        for to in [DVec3::new(60.0, -3.0, 12.0), DVec3::new(-200.0, 10.0, 80.0)] {
            let mut d = Dive::new(DVec3::ZERO, to, 50.0).unwrap();
            let (mut top, mut n, mut near) = (0f64, 0, f64::MAX);
            while d.phase != Leg::Over && n < 400 {
                d.tick();
                top = top.max(d.end.y);
                // 每刻走过的那一段离目标最近多少
                let v = d.end - d.start;
                let k = ((to - d.start).dot(v) / v.length_squared()).clamp(0.0, 1.0);
                near = near.min((d.start + v * k).distance(to));
                n += 1;
            }
            assert!(near < 1.0, "{near} {} {n}", d.end);
            // 照原版：转弯圆心在目标上方一个半径，所以最高点 = 目标 + 两个半径
            let peak = to.y + 50.0 * 0.05 * 0.75 / (Dive::curve() * 0.5).sin();
            assert!((top - peak).abs() < 1.5, "{top} {peak}");
        }
    }
}
