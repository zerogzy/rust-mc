//! 子弹打中谁、榴弹和火箭怎么飞（HitScan、SlowProjectile、GenericThrowableProjectile、TopDownAttackTrajectory）。

use glam::{DQuat, DVec3, IVec3};
use modapi::combat::{Aabb, BlockHit, Blocks, Edits, Mobs, Players, cast, fluid_height, fluid_of, is_player};
use modapi::player::Player;
use modapi::{AIR, BlockId, Cmd, Identifier, Mob, reg};
use std::f64::consts::FRAC_PI_2;

use super::data::{Shot, full};
use super::net::{Flying, Tell};

/// 打枪要碰到的外面的东西。
pub struct Field<'f, 'a> {
    pub w: &'f mut Edits<'a>,
    pub mobs: &'f mut Mobs,
    pub ride: Option<u32>,
    /// 开枪的人；他自己打不着自己。
    pub me: u32,
    pub players: &'f mut dyn Players,
    /// 发生的事怎么表现。
    pub out: &'f mut Vec<Tell>,
    pub cmds: &'f mut Vec<Cmd>,
}

impl Field<'_, '_> {
    /// 离 `from` 不到 `reach` 的动物和别的玩家。
    fn near(&self, from: DVec3, reach: f64) -> Vec<Body> {
        in_sight(self.mobs, self.ride, &*self.players, self.me, from, reach)
    }
    /// 活着的动物或玩家现在在哪。
    fn place(&self, id: u32) -> Option<DVec3> {
        place(self.mobs, &*self.players, id)
    }
    pub fn alive(&self, id: u32) -> bool {
        self.mobs.get(id).is_some_and(|m| m.alive()) || self.players.get(id).is_some()
    }
    /// 中弹：不管刚才有没有挨过打。
    fn shoot(&mut self, id: u32, damage: f32, from: DVec3) {
        if is_player(id) {
            self.players.shoot(self.me, id, &*self.w, self.mobs, from, damage);
        } else if let Some(i) = self.mobs.list.iter().position(|m| m.id == id) {
            self.mobs.shoot(&*self.w, i, damage, from);
        }
    }
    /// 枪自己的声音。
    fn sound(&mut self, sound: &str, pos: DVec3, volume: f32) {
        self.out.push(Tell::Sound { name: full(sound), pos: pos.into(), volume });
    }
    fn burst(&mut self, name: &str, pos: DVec3, size: f32) {
        self.out.push(Tell::Burst { name: name.into(), pos: pos.into(), size });
    }
    fn smoke(&mut self, pos: DVec3) {
        if let Ok(id) = Identifier::parse("minecraft:smoke") {
            self.cmds.push(Cmd::send_particles(id, pos, 5, DVec3::ZERO, 0.0));
        }
    }
}

/// 一只动物或一个玩家打得到的地方。命中只看交进来的这份，不去 `Mobs` 里取：联机打动物，交的是倒回去那一刻的。
#[derive(Clone, Debug)]
pub struct Body {
    /// 实体编号，是不是玩家看 [`is_player`]。
    pub id: u32,
    pub bbox: Aabb,
    pub height: f64,
    /// 眼睛离脚多高。
    pub eye: f64,
    pub baby: bool,
}

/// 离 `from` 不到 `reach` 的动物现在在哪（骑着的不算）。
pub fn bodies(mobs: &[Mob], ride: Option<u32>, from: DVec3, reach: f64) -> Vec<Body> {
    let reach = reach + 4.0;
    let near = mobs.iter().filter(|m| m.alive() && Some(m.id) != ride && m.pos.distance_squared(from) < reach * reach);
    // 眼睛大概在身高的 85 %
    near.map(|m| Body { id: m.id, bbox: m.bbox(), height: m.height(), eye: m.height() * 0.85, baby: m.baby() }).collect()
}

/// 编号是 `id` 的玩家现在在哪；离 `from` 超过 `reach` 的没有。
pub fn person(id: u32, p: &Player, from: DVec3, reach: f64) -> Option<Body> {
    let (reach, bbox) = (reach + 4.0, p.bbox());
    (p.pos.distance_squared(from) < reach * reach).then(|| Body { id, height: bbox.max.y - bbox.min.y, bbox, eye: p.eye_height_target() as f64, baby: false })
}

/// 离 `from` 不到 `reach`、编号是 `me` 的人打得到的动物和别的玩家。
pub fn in_sight(mobs: &Mobs, ride: Option<u32>, players: &dyn Players, me: u32, from: DVec3, reach: f64) -> Vec<Body> {
    let mut v = bodies(&mobs.list, ride, from, reach);
    players.each(&mut |id, p| v.extend(person(id, p, from, reach).filter(|_| id != me)));
    v
}

/// 活着的动物或别的玩家现在在哪。
pub fn place(mobs: &Mobs, players: &dyn Players, id: u32) -> Option<DVec3> {
    if is_player(id) { players.get(id).map(|p| p.pos) } else { mobs.get(id).map(|m| m.pos) }
}

pub struct Hit {
    pub at: DVec3,
    pub mob: Option<u32>,
    pub block: Option<BlockHit>,
    /// 一路打碎的玻璃。
    pub broken: Vec<IVec3>,
}

/// 子弹能打碎的。
fn fragile(id: BlockId) -> bool {
    let n = reg().block(id).name;
    n == "glass" || n.ends_with("_stained_glass") || n.ends_with("glass_pane")
}

/// 线碰到的头一只动物：编号、在线上的几分之几。
fn at_mob(bodies: &[Body], from: DVec3, to: DVec3, fat: f64, max: f64) -> Option<(u32, f64)> {
    let hits = bodies.iter().filter_map(|b| b.bbox.inflate(DVec3::splat(fat)).ray(from, to).map(|k| (b.id, k)));
    hits.filter(|h| h.1 < max).min_by(|a, b| a.1.total_cmp(&b.1))
}

/// 一条线打过去。bullet：是子弹（穿过树叶、打碎玻璃）。
pub fn trace(w: &impl Blocks, bodies: &[Body], from: DVec3, dir: DVec3, range: f64, bullet: bool) -> Hit {
    let to = from + dir * range;
    let mut broken: Vec<(IVec3, f64)> = Vec::new();
    let mut wall = None;
    for _ in 0..64 {
        let gone = |p: IVec3, id: BlockId| bullet && (reg().tag(id, "leaves") || broken.iter().any(|b| b.0 == p));
        let Some(h) = cast(w, from, to, gone) else { break };
        let far = h.point.distance(from);
        if bullet && fragile(w.block(h.pos.x, h.pos.y, h.pos.z)) {
            broken.push((h.pos, far));
            continue;
        }
        wall = Some((h, far));
        break;
    }
    let stop = wall.as_ref().map_or(1.0, |w| w.1 / range);
    let mob = at_mob(bodies, from, to, 0.3, stop);
    let end = mob.map_or(stop, |m| m.1) * range;
    broken.retain(|b| b.1 < end);
    Hit { at: from + dir * end, mob: mob.map(|m| m.0), block: if mob.is_none() { wall.map(|w| w.0) } else { None }, broken: broken.into_iter().map(|b| b.0).collect() }
}

fn headshot(m: &Body, at: DVec3) -> bool {
    let (b, h, eye) = (m.bbox, m.height, m.eye);
    let top = b.max.y + h * 0.1 + if m.baby { 0.5 } else { 0.0 };
    let lo = DVec3::new(b.min.x - 0.301, b.min.y + eye - h * 0.12, b.min.z - 0.301);
    let hi = DVec3::new(b.max.x + 0.301, top, b.max.z + 0.301);
    at.cmpge(lo).all() && at.cmple(hi).all()
}

/// 同一只动物隔几刻才再响一声中弹。
const HIT_SOUND: u64 = 2;

/// 一发子弹的后果：打碎玻璃，打中的动物（按编号找现在的那只）掉血。eye = 从哪打的；heard：每只动物上次响是第几刻。
pub fn strike(f: &mut Field, bodies: &[Body], hit: &Hit, damage: f64, eye: DVec3, tick: u64, heard: &mut Vec<(u32, u64)>) {
    for &p in &hit.broken {
        let id = f.w.get(p);
        if id != AIR {
            f.w.destroy(p, id, None, true);
        }
    }
    if hit.block.is_some() {
        f.smoke(hit.at);
    }
    let Some(body) = hit.mob.and_then(|id| bodies.iter().find(|b| b.id == id)) else { return };
    let id = body.id;
    let mob = f.mobs.list.iter().position(|m| m.id == id && m.alive());
    let (pos, size, gore) = match (mob, f.players.get(id)) {
        (Some(i), _) => (f.mobs.list[i].pos, f.mobs.list[i].bbox(), f.mobs.list[i].kind.struck().is_none()),
        (None, Some(p)) => (p.pos, p.bbox(), true),
        (None, None) => return,
    };
    let head = headshot(body, hit.at);
    let far = hit.at.distance(eye);
    let damage = damage * if head { 3.0 } else { 1.0 } * (1.0 - (far / 200.0 * 0.5).powi(6)).clamp(0.0, 1.0);
    heard.retain(|h| tick.saturating_sub(h.1) <= HIT_SOUND);
    if gore && !heard.iter().any(|h| h.0 == id) {
        heard.push((id, tick));
        f.sound(if head { "hit_headshot" } else if damage < 15.0 { "hit_light" } else { "hit_heavy" }, pos, 3.0);
    }
    f.shoot(id, damage as f32, eye);
    if gore {
        f.burst("blood", hit.at, damage as f32);
        if !f.alive(id) {
            let s = size.max - size.min;
            f.burst("blood_mist", size.center(), ((s.x + s.y + s.z) / 3.0) as f32);
        }
    }
}

fn blast(f: &mut Field, at: DVec3, s: &'static Shot) {
    f.w.explode_by(at, s.power, s.volume.max(4.01), f.me);
    for b in &s.blasts {
        f.burst(b, at, 1.0);
    }
    if s.power > 0.0 {
        f.out.push(Tell::Rumble { pos: at.into(), power: s.power });
    }
}

/// 在天上飞的榴弹、火箭、手雷。
#[derive(Clone)]
pub struct Missile {
    pub id: u32,
    pub item: &'static str,
    shot: &'static Shot,
    pub pos: [DVec3; 2],
    pub vel: DVec3,
    target: Option<u32>,
    dive: Option<Box<Dive>>,
    age: u32,
    /// 上一刻留烟的位置和速度。
    smoke: Option<(DVec3, DVec3)>,
    /// 打它的人和他骑着的，不炸。
    by: (u32, Option<u32>),
}

impl Missile {
    /// to：准星指着的那点（要锁定的话是目标）。
    pub fn new(id: u32, item: &'static str, shot: &'static Shot, at: DVec3, dir: DVec3, to: DVec3, target: Option<u32>, by: (u32, Option<u32>)) -> Self {
        let dive = if shot.top_down && target.is_some() { Dive::new(at, to, shot.speed) } else { None };
        Self { id, item, shot, pos: [at; 2], vel: dir.normalize_or_zero() * shot.speed * 0.05, target, dive: dive.map(Box::new), age: 0, smoke: None, by }
    }

    pub fn flying(&self) -> Flying {
        Flying { id: self.id, item: self.item.into(), pos: self.pos.map(Into::into), vel: self.vel.into(), burning: self.burning() }
    }

    fn burning(&self) -> bool {
        self.shot.trails.iter().any(|t| t == "rocket_exhaust_plume") && self.dive.as_ref().is_none_or(|d| d.phase != Leg::Launch)
    }

    /// 走一刻。返回 false = 没了（炸了，或者飞出加载的范围）。
    pub fn tick(&mut self, f: &mut Field) -> bool {
        (f.me, f.ride) = self.by;
        self.age += 1;
        if self.shot.ricochet {
            return self.bounce(f);
        }
        let (from, to);
        if let Some(d) = &mut self.dive {
            if d.tick() {
                f.sound("ignite", d.end, 4.0);
            }
            if let Some(at) = self.target.and_then(|t| f.place(t)) {
                d.aim(at);
            }
            if d.phase == Leg::Over {
                blast(f, d.end, self.shot);
                return false;
            }
            (from, to, self.vel) = (d.start, d.end, d.vel);
        } else {
            self.vel.y -= self.shot.gravity;
            (from, to) = (self.pos[1], self.pos[1] + self.vel);
        }
        if !f.w.open(to) {
            return false;
        }
        let wall = cast(&*f.w, from, to, |_, _| false);
        let k = wall.as_ref().map_or(1.0, |h| h.point.distance(from) / (to - from).length());
        if let Some(at) = at_mob(&f.near(from, (to - from).length()), from, to, 1.0, k).and_then(|h| f.place(h.0)) {
            blast(f, at, self.shot);
            return false;
        }
        if let Some(h) = wall {
            f.smoke(h.point);
            blast(f, h.point, self.shot);
            return false;
        }
        self.pos = [from, to];
        if self.age > 200 {
            blast(f, to, self.shot);
            return false;
        }
        let back = (to - self.vel.normalize_or_zero() * 2.0, self.vel);
        if let Some(old) = self.smoke.filter(|_| !self.shot.trails.is_empty()) {
            // 画面只放认得的头一种，见 `client::effects::trail`
            for trail in &self.shot.trails {
                f.out.push(Tell::Smoke { trail: trail.clone(), from: [old.0.into(), old.1.into()], to: [back.0.into(), back.1.into()] });
            }
        }
        self.smoke = Some(back);
        true
    }

    /// 手雷：碰到东西弹开，到时间炸。
    fn bounce(&mut self, f: &mut Field) -> bool {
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
        if let Some((id, _)) = at_mob(&f.near(from, v.length()), from, to, 0.3, k) {
            if v.length_squared() > 0.01 {
                f.shoot(id, 0.5, from);
            }
            let a = v.abs();
            let axis = if a.x >= a.y && a.x >= a.z { IVec3::X } else if a.y >= a.z { IVec3::Y } else { IVec3::Z };
            turn(axis, v);
            self.vel *= DVec3::new(0.3, 1.0, 0.3);
        } else if let Some(h) = wall {
            if v.length_squared() > 0.01 {
                let b = reg().block(f.w.block(h.pos.x, h.pos.y, h.pos.z));
                if let Ok(name) = Identifier::parse(b.sounds[1]) {
                    f.cmds.push(Cmd::PlaySound { name, pos: h.point, volume: 1.0, pitch: 1.0 });
                }
            }
            turn(h.normal, v);
        }
        self.pos = [from, from + self.vel];
        let wet = wet(f.w, self.pos[1]);
        self.vel *= if wet { 0.8 } else { 0.99 };
        self.vel.y -= g;
        if self.age as f64 * 50.0 < self.shot.life {
            return true;
        }
        blast(f, self.pos[1], self.shot);
        false
    }
}

/// 这一点在水里、岩浆里。
fn wet(w: &Edits, p: DVec3) -> bool {
    let c = p.floor().as_ivec3();
    let get = |q: IVec3| w.get(q);
    fluid_of(get(c)).is_some() && p.y < c.y as f64 + fluid_height(&get, c) as f64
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
#[derive(Clone)]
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
