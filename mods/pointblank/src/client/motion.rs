//! 程序动画：枪身后坐、镜头上抬、晃动、惯性、瞄准过渡、枪管转动。
//! 时间都用毫秒（f64），由外面给 now，公式和常数照 Point Blank 的 *AnimationController。

use std::cell::Cell;
use std::f64::consts::{FRAC_PI_2, PI, SQRT_2};

use crate::data::{Climb as Rise, Gun};
use super::state::St;

thread_local!(static SEED: Cell<u64> = const { Cell::new(0x9E37_79B9_7F4A_7C15) });
thread_local!(static LOOK: Cell<u64> = const { Cell::new(0xD1B5_4A32_D192_ED03) });

/// 0..1 的随机数。
pub fn rand() -> f64 {
    SEED.with(next)
}

/// 只影响好看的（火花、弹道转多少）：另取一串，画多画少不影响子弹往哪偏。
pub fn rand_look() -> f64 {
    LOOK.with(next)
}

fn next(s: &Cell<u64>) -> f64 {
    let mut x = s.get();
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    s.set(x);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

/// 从头定种子（逐刻对照的测试用）。
#[doc(hidden)]
pub fn reseed(s: u64) {
    SEED.with(|c| c.set(s.max(1)));
    LOOK.with(|c| c.set(s.max(1)));
}

/// 上下浮动 k/2。
fn about(v: f64, k: f64) -> f64 {
    v + (rand() - 0.5) * v * k
}

/// 越来越弱、越来越快的正弦。
#[derive(Clone, Copy, Default)]
struct Osc([f64; 4]);

impl Osc {
    fn new(a0: f64, decay: f64, freq: f64, inc: f64, random: f64) -> Self {
        Self([about(a0, random), about(decay, random), about(freq, random), about(inc, 0.01)])
    }
    fn at(&self, progress: f64) -> f64 {
        let [a, d, w, b] = self.0;
        let t = progress * 10.0;
        a * (-d * t).exp() * ((w + b * t) * t).sin()
    }
}

/// 计时：从什么时候开始、多久。
#[derive(Clone, Copy)]
struct Run {
    start: f64,
    ms: f64,
    done: bool,
}

impl Run {
    fn idle(ms: f64) -> Self {
        Self { start: 0.0, ms, done: true }
    }
    fn go(&mut self, now: f64) {
        (self.start, self.done) = (now, false);
    }
    /// 走到几分之几；走完那一次也返回 1。
    fn at(&mut self, now: f64) -> Option<f64> {
        if self.done {
            return None;
        }
        let p = ((now - self.start) / self.ms).min(1.0);
        self.done = p >= 1.0;
        Some(p)
    }
}

/// 一套位移 + 转动（pitch、yaw、roll，弧度；直接当四元数的 xyz 用）。
#[derive(Clone, Copy, Default, Debug)]
pub struct Off {
    pub pos: [f64; 3],
    pub rot: [f64; 3],
}

impl Off {
    /// 原版拿没归一化的 (pitch, yaw, roll, 1) 当四元数，mulPose 时会归一化。
    pub fn matrix(&self, k: f64) -> glam::Mat4 {
        let [x, y, z] = self.rot.map(|v| (v * k) as f32);
        let p = self.pos.map(|v| (v * k) as f32);
        glam::Mat4::from_rotation_translation(glam::Quat::from_xyzw(x, y, z, 1.0).normalize(), p.into())
    }
}

/// 手持的轻微晃动（GunRandomizingAnimationController）。
pub struct Sway {
    amp: f64,
    cur: f64,
    theta: f64,
    run: Run,
    idle: bool,
    forward: bool,
    from: Off,
    to: Off,
    pub off: Off,
}

const MID: f64 = 1.0 - SQRT_2 / 2.0;

impl Sway {
    pub fn new(amp: f64, now: f64) -> Self {
        let mut s = Self { amp, cur: amp, theta: 0.0, run: Run::idle(2500.0), idle: true, forward: true, from: Off::default(), to: Off::default(), off: Off::default() };
        s.reset(now, true, true, 2500.0, amp);
        s
    }

    fn reset(&mut self, now: f64, idle: bool, forward: bool, ms: f64, radius: f64) {
        (self.idle, self.forward, self.run.ms) = (idle, forward, ms);
        let theta = self.theta + FRAC_PI_2 + rand() * PI;
        self.from = self.off;
        let a = self.cur;
        let away = |v: f64, k: f64| -(if v < 0.0 { -1.0 } else { 1.0 }) * rand() * a * k;
        let [p, y, r] = self.off.rot;
        self.to = Off { rot: [away(p, 0.5), away(y, 0.5), away(r, 1.0)], pos: [a * theta.cos(), a * theta.sin(), rand() * a] };
        self.theta = theta;
        self.cur = if idle { radius * 0.5 } else { radius };
        if forward {
            self.run.go(now);
        }
    }

    pub fn frame(&mut self, now: f64, aiming: bool) {
        let Some(p) = self.run.at(now) else {
            let a = if aiming { self.cur } else { self.amp };
            return self.reset(now, true, true, 2500.0, a);
        };
        if self.run.done {
            let a = if aiming { self.cur } else { self.amp };
            return self.reset(now, true, true, 2500.0, a);
        }
        if !self.idle && self.forward && p > MID {
            self.reset(now, false, false, self.run.ms, self.cur);
        }
        let k = 0.5 - 0.5 * (PI * p).cos();
        for i in 0..3 {
            self.off.pos[i] = self.from.pos[i] + (self.to.pos[i] - self.from.pos[i]) * k;
            self.off.rot[i] = self.from.rot[i] + (self.to.rot[i] - self.from.rot[i]) * k;
        }
    }

    pub fn fire(&mut self, now: f64, shots: u32, aiming: bool) {
        let a = if aiming { 0.5 } else { 1.0 };
        self.reset(now, false, true, 250.0, a * self.amp + (shots as f64 * 0.001).min(0.01));
    }

    /// 每 5 毫秒。
    pub fn step(&mut self, aiming: bool) {
        if aiming {
            self.cur *= 0.99;
        }
    }
}

/// 在一个范围里平滑乱走（SmoothRandomizer）。
struct Wander {
    range: f64,
    cycle: f64,
    start: f64,
    p: [f64; 4],
}

impl Wander {
    fn new(range: f64, cycle: f64, now: f64) -> Self {
        let r = || (rand() * 2.0 - 1.0) * range;
        Self { range, cycle, start: now, p: [r(), r(), r(), r()] }
    }
    fn sample(&mut self, now: f64) -> f64 {
        let n = ((now - self.start) / self.cycle).floor();
        if n >= 1.0 {
            self.start += n * self.cycle;
            let r = || (rand() * 2.0 - 1.0) * self.range;
            let from = if n > 1.0 { r() } else { self.p[3] };
            self.p = [from, r(), r(), r()];
        }
        let t = (now - self.start) / self.cycle;
        let o = 1.0 - t;
        o * o * o * self.p[0] + 3.0 * o * o * t * self.p[1] + 3.0 * o * t * t * self.p[2] + t * t * t * self.p[3]
    }
}

/// 枪身后坐（GunRecoilAnimationController）。
pub struct Kick {
    amp: f64,
    pitch: f64,
    rise: Rise,
    osc: Osc,
    run: Run,
    noise: [Wander; 3],
    cached: [f64; 3],
    /// 瞄准时减弱的弹簧：位置、速度、上次时刻。
    spring: (f64, f64, f64),
    /// 连发累积的：俯仰、左右、上下、前后。
    held: [f64; 4],
    last: f64,
    aim_since: f64,
    shots: u32,
    pub off: Off,
}

impl Kick {
    pub fn new(g: &Gun, now: f64) -> Self {
        let [amp, pitch, ms] = g.kick;
        Self {
            amp,
            pitch,
            rise: g.climb,
            osc: Osc::default(),
            run: Run::idle(ms),
            noise: [Wander::new(0.25, 350.0, now), Wander::new(0.018, 180.0, now), Wander::new(0.05, 420.0, now)],
            cached: [0.0; 3],
            spring: (1.0, 0.0, now),
            held: [0.0; 4],
            last: 0.0,
            aim_since: 0.0,
            shots: 0,
            off: Off::default(),
        }
    }

    pub fn start(&mut self) {
        self.shots = 0;
    }

    pub fn aim(&mut self, now: f64, on: bool) {
        self.aim_since = if on && !self.rise.on_aim { now } else { 0.0 };
    }

    pub fn fire(&mut self, now: f64, aiming: bool, modifier: f64) {
        self.osc = Osc::new(self.amp, 0.8, 1.0, 0.05, 0.1);
        self.run.go(now);
        self.shots += 1;
        for (c, n) in self.cached.iter_mut().zip(&mut self.noise) {
            *c = n.sample(now);
        }
        let rapid = 1.0 + (self.shots as f64 * 0.08).min(0.5);
        let half = if aiming { 0.5 } else { 1.0 };
        self.osc.0[0] *= half * modifier * rapid;
        let r = self.rise;
        if !aiming || r.on_aim {
            let cap = |v: f64, inc: f64, cap: f64| if inc > 0.0 { v.min(cap) } else if inc < 0.0 { v.max(cap) } else { v };
            let k = rapid * half;
            self.held = [
                cap(self.held[0] + r.pitch * k, r.pitch, r.pitch_cap),
                (self.held[1] + self.cached[1] * r.yaw * rapid).clamp(-0.08, 0.08),
                cap(self.held[2] + r.y * k, r.y, r.y_cap),
                cap(self.held[3] + r.z * k, r.z, r.z_cap),
            ];
        }
        self.last = now;
    }

    pub fn frame(&mut self, now: f64, aiming: bool) {
        let p = self.run.at(now);
        let since = now - self.last;
        let mut keep = 1.0;
        if since > 100.0 {
            keep *= 1.0 - ((since - 100.0) / self.rise.decay).min(1.0);
        }
        if aiming && !self.rise.on_aim && self.aim_since > 0.0 {
            let q = ((now - self.aim_since) / self.rise.decay).min(1.0);
            keep *= 1.0 - q * q;
        }
        self.held = self.held.map(|v| v * keep);
        let [up, side, y, z] = self.held;
        let r = self.rise;
        let only = |inc: f64, v: f64| if inc != 0.0 { v } else { 0.0 };
        let Some(p) = p.filter(|_| !self.run.done) else {
            self.off = Off { pos: [0.0, only(r.y, y), only(r.z, z)], rot: [only(r.pitch, up), only(r.yaw, side), 0.0] };
            return;
        };
        let (x, v, t) = &mut self.spring;
        let dt = ((now - *t) / 1000.0).min(0.1);
        *t = now;
        if dt > 0.0 {
            *v += (-15.0 * (*x - if aiming { 0.4 } else { 1.0 }) - 8.0 * *v) * dt;
            *x += *v * dt;
        }
        let calm = *x;
        let core = self.osc.at(p);
        let env = (p * PI).sin();
        let drift = self.cached[0] * env * calm;
        let wobble = self.cached[1] * env * env * calm;
        self.off.pos = [drift * 0.03, if r.y == 0.0 { self.cached[2] * env * 0.3 * 0.015 } else { -0.025 * env * calm + y }, core + z];
        self.off.rot = [core * 0.03 * self.pitch + wobble * 0.15 + up, wobble * 0.5 + side, core * 0.015 + drift * 0.05];
    }
}

/// 起跳时枪往下沉（GunJumpAnimationController）。
pub struct Leap {
    osc: Osc,
    run: Run,
    side: [f64; 2],
    pub off: Off,
}

impl Default for Leap {
    fn default() -> Self {
        Self { osc: Osc::default(), run: Run::idle(2000.0), side: [1.0; 2], off: Off::default() }
    }
}

impl Leap {
    pub fn jump(&mut self, now: f64, aiming: bool) {
        self.osc = Osc::new(0.3, 0.8, 1.3, 0.05, 0.8);
        self.side = [rand(), rand()].map(|r| if r < 0.5 { -1.0 } else { 1.0 });
        if aiming {
            self.osc.0[0] *= 0.5;
        }
        self.run.go(now);
    }
    pub fn frame(&mut self, now: f64) {
        if let Some(p) = self.run.at(now).filter(|_| !self.run.done) {
            let o = self.osc.at(p);
            self.off = Off { pos: [-o * 0.05, -o * 0.3, o * 0.01], rot: [-o * 0.12, o * 0.05 * self.side[1], o * 0.08 * self.side[0]] };
        }
    }
}

/// 开枪时镜头左右抖（ViewShakeAnimationController）：roll、yaw（度）。
pub struct Shake {
    amp: [f64; 2],
    speed: f64,
    run: Run,
    p: f64,
    pub roll: f64,
    pub yaw: f64,
}

impl Default for Shake {
    fn default() -> Self {
        Self { amp: [0.0; 2], speed: 1.0, run: Run::idle(400.0), p: 1.0, roll: 0.0, yaw: 0.0 }
    }
}

impl Shake {
    pub fn fire(&mut self, now: f64, (amp, speed, ms): (f64, f64, f64)) {
        self.amp = std::array::from_fn(|_| amp * (1.0 + rand()) * if rand() > 0.5 { -1.0 } else { 1.0 });
        (self.speed, self.run.ms, self.p) = (speed, ms, 0.0);
        self.run.go(now);
    }
    pub fn step(&mut self) {
        let k = (1.0 - self.p).powf(0.1);
        self.amp = self.amp.map(|a| a * k);
    }
    pub fn frame(&mut self, now: f64) {
        match self.run.at(now) {
            Some(p) if !self.run.done => {
                self.p = p;
                let s = (p * self.speed * PI).sin();
                (self.roll, self.yaw) = (-self.amp[0] * s, -self.amp[1] * s);
            }
            _ => (self.roll, self.yaw, self.p) = (0.0, 0.0, 1.0),
        }
    }
}

/// 爆炸、换弹时镜头歪一下（ViewShakeAnimationController2）。
pub struct Rumble {
    osc: Osc,
    run: Run,
    pub roll: f64,
}

impl Default for Rumble {
    fn default() -> Self {
        Self { osc: Osc::default(), run: Run::idle(500.0), roll: 0.0 }
    }
}

impl Rumble {
    pub fn go(&mut self, now: f64, amp: f64, decay: f64, freq: f64, inc: f64, ms: f64) {
        (self.osc, self.run.ms) = (Osc::new(amp, decay, freq, inc, 0.1), ms);
        self.run.go(now);
    }
    pub fn frame(&mut self, now: f64) {
        self.roll = match self.run.at(now) {
            Some(p) if !self.run.done => self.osc.at(p) * 10.0,
            _ => 0.0,
        };
    }
}

/// 转头时枪跟不上（InertiaController）。
pub struct Lean {
    tilt: f64,
    smooth: f64,
    max: f64,
    max_roll: f64,
    old: Option<[f64; 2]>,
    target: [f64; 2],
    modifier: f32,
    ease: Ease,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
}

impl Lean {
    pub fn new(tilt: f64, smooth: f64, max: f64, max_roll: f64) -> Self {
        Self { tilt, smooth, max, max_roll, old: None, target: [0.0; 2], modifier: 1.0, ease: Ease::new(1000.0), yaw: 0.0, pitch: 0.0, roll: 0.0 }
    }
    pub fn reset(&mut self) {
        let fresh = Self::new(self.tilt, self.smooth, self.max, self.max_roll);
        *self = fresh;
    }
    pub fn modify(&mut self, now: f64, m: f32) {
        if m < self.modifier {
            self.ease.jump(m);
        }
        let _ = now;
        self.modifier = m;
    }
    /// 每 5 毫秒：玩家现在朝哪（度）。
    pub fn step(&mut self, now: f64, dt: f64, look: [f64; 2], aiming: bool) {
        let dt = (dt / 1000.0).max(1e-4);
        let old = self.old.replace(look).unwrap_or(look);
        let k = self.tilt * self.ease.to(now, self.modifier) as f64 * if aiming { 0.2 } else { 1.0 };
        let mut lerp = [(self.smooth * dt).clamp(0.0, 1.0); 2];
        for i in 0..2 {
            let d = (look[i] - old[i] + 180.0).rem_euclid(360.0) - 180.0;
            let speed = d / dt;
            if speed.abs() >= 0.01 {
                self.target[i] = speed * k;
            } else {
                self.target[i] *= 0.01;
                lerp[i] = (lerp[i] * 90.0).clamp(0.0, 1.0);
            }
            self.target[i] = self.target[i].clamp(-self.max, self.max);
        }
        let go = |v: f64, i: usize, max: f64| (v + (self.target[i] - v) * lerp[i]).clamp(-max, max);
        (self.yaw, self.pitch, self.roll) = (go(self.yaw, 0, self.max), go(self.pitch, 1, self.max), go(self.roll, 0, self.max_roll));
    }
}

/// 匀速走到新的目标值（RealtimeLinearEaser）。
#[derive(Clone, Copy)]
pub struct Ease {
    ms: f64,
    start: f64,
    from: f32,
    cur: f32,
    to: f32,
}

impl Ease {
    pub fn new(ms: f64) -> Self {
        Self { ms, start: 0.0, from: f32::NAN, cur: f32::NAN, to: f32::NAN }
    }
    pub fn jump(&mut self, v: f32) {
        (self.from, self.cur, self.to) = (v, v, v);
    }
    pub fn to(&mut self, now: f64, v: f32) -> f32 {
        if v != self.to {
            self.to = v;
            if self.cur.is_nan() {
                self.cur = v;
            }
            (self.start, self.from) = (now, self.cur);
        }
        self.cur = self.from + (self.to - self.from) * (((now - self.start) / self.ms).clamp(0.0, 1.0) as f32);
        self.cur
    }
}

/// 来回走的过渡：瞄准、双持分开（BiDirectionalInterpolator）。
#[derive(Clone, Copy)]
pub struct Slide {
    ms: f64,
    start: f64,
    on: bool,
    done: bool,
    p: f64,
    pub value: f64,
}

impl Slide {
    pub fn new(ms: f64) -> Self {
        Self { ms, start: 0.0, on: false, done: true, p: 1.0, value: 0.0 }
    }
    pub fn set(&mut self, now: f64, on: bool) {
        if on == self.on {
            return;
        }
        self.on = on;
        self.start = if self.done { now } else { now - self.ms * (1.0 - self.p) };
        self.done = false;
        self.frame(now);
    }
    pub fn frame(&mut self, now: f64) {
        if self.done {
            return;
        }
        let t = (now - self.start) / self.ms;
        let t = if t < 0.5 { 4.0 * t * t * t } else { (t - 1.0) * (2.0 * t - 2.0) * (2.0 * t - 2.0) + 1.0 };
        self.p = t.clamp(0.0, 1.0);
        self.value = if self.on { self.p } else { 1.0 - self.p };
        self.done = self.p >= 1.0;
    }
}

/// 开枪把视角往上顶，再慢慢收回来（PlayerRecoilController）。角度：度。
#[derive(Default)]
pub struct Climb {
    amp: f64,
    real: f64,
    phase: Phase,
    start: f64,
    ms: f64,
    p: f64,
    back: f64,
    first: f64,
    begin: f64,
    /// 一共顶了多少（俯仰 ≤ 0、左右 ≥ 0）、上次看到的朝向。
    sum: [f64; 2],
    seen: [f64; 2],
    had: bool,
}

#[derive(Default, PartialEq, Clone, Copy)]
enum Phase {
    #[default]
    Idle,
    Up,
    Back,
}

const UP: f64 = MID / 7.0;

fn ret(p: f64) -> f64 {
    1.0 - (1.0 - p).powf(2.35)
}

impl Climb {
    pub fn new(amp: f64) -> Self {
        Self { amp, back: 1.0, ..Self::default() }
    }

    fn offset(&self, p: f64) -> f64 {
        if p <= UP { p / UP } else { 1.0 - self.back * ret(((p - UP) / (1.0 - UP)).clamp(0.0, 1.0)) }
    }

    pub fn fire(&mut self, now: f64, shots: u32, aiming: bool, modifier: f64, look: [f64; 2]) {
        (self.phase, self.start, self.ms, self.p) = (Phase::Up, now, 700.0, 0.0);
        self.begin = look[0];
        self.real = self.amp * if aiming { 0.5 } else { 1.0 } * modifier;
        if shots <= 1 || self.begin > self.first {
            (self.first, self.sum, self.seen, self.had) = (self.begin, [0.0; 2], look, false);
        }
        if shots > 1 && (self.begin - self.first).abs() < 20.0 {
            (self.back, self.had) = (0.1, true);
        } else {
            self.back = 1.0;
        }
    }

    /// 松开扳机：马上往回收。
    pub fn release(&mut self, now: f64) {
        if self.phase != Phase::Up || self.p >= 1.0 || self.sum[0] >= 0.0 && self.sum[1] <= 0.0 {
            return;
        }
        let a = (self.sum[0].abs() / self.real.max(1e-6)).min(1.0);
        let b = (self.sum[1] / (self.real * 0.18).max(1e-6)).min(1.0);
        (self.phase, self.start, self.p) = (Phase::Back, now, 0.0);
        self.ms = ((700.0 * (1.0 - MID)).max(300.0) * (0.9 + 0.1 * a.max(b).sqrt())).max(300.0);
    }

    /// 每帧：look = [俯仰, 左右]，直接改。
    pub fn frame(&mut self, now: f64, look: &mut [f64; 2]) {
        if self.phase == Phase::Idle {
            return;
        }
        self.sum[0] = (self.sum[0] + (look[0] - self.seen[0]).abs()).min(0.0);
        self.sum[1] = (self.sum[1] - (look[1] - self.seen[1]).abs()).max(0.0);
        self.seen = *look;
        let mut old = self.p;
        self.p = ((now - self.start) / self.ms).min(1.0);
        if self.phase == Phase::Up && self.p >= 1.0 {
            if !self.had || self.sum[0] >= 0.0 && self.sum[1] <= 0.0 {
                (self.phase, self.sum) = (Phase::Idle, [0.0; 2]);
            } else {
                (self.phase, self.start, self.ms, self.p) = (Phase::Back, now, 1400.0, 0.0);
                old = 0.0;
            }
        }
        if self.phase == Phase::Back {
            let (a, b) = (ret(old), ret(self.p));
            let k = (b - a) / (1.0 - a).max(1e-6);
            for i in 0..2 {
                let d = -self.sum[i] * k;
                look[i] += d;
                self.sum[i] += d;
            }
            self.sum = [self.sum[0].min(0.0), self.sum[1].max(0.0)];
            if self.p >= 1.0 || self.sum == [0.0; 2] {
                (self.phase, self.sum) = (Phase::Idle, [0.0; 2]);
            }
        } else if self.phase == Phase::Up || old < 1.0 {
            let d = (self.offset(self.p) - self.offset(old)) * self.real;
            let pitch = look[0] - d;
            if pitch < self.begin || d >= 0.0 {
                self.sum[0] = (self.sum[0] + pitch - look[0]).min(0.0);
                look[0] = pitch;
            }
            look[1] += d * 0.18;
            self.sum[1] = (self.sum[1] + d * 0.18).max(0.0);
        }
        self.seen = *look;
    }
}

/// 转管（RotationAnimationController）。
pub struct Spin {
    pub bone: String,
    rps: f64,
    up: f64,
    down: f64,
    phase: u8,
    start: f64,
    v: f64,
    sum: f64,
}

impl Spin {
    pub fn new(g: &Gun) -> Option<Self> {
        let (bone, rps, up, down) = g.spin.clone()?;
        Some(Self { bone, rps, up, down, phase: 0, start: 0.0, v: 0.0, sum: 0.0 })
    }
    fn at(&self, now: f64) -> (f64, f64) {
        let t = (now - self.start) / 1000.0;
        if matches!(self.phase, 1 | 2) {
            let m = ((1.0 - self.v) / self.up).max(0.0).min(t);
            (self.v * m + 0.5 * self.up * m * m + (t - m), (self.v + self.up * t).min(1.0))
        } else {
            let m = (self.v / self.down).min(t);
            (self.v * m - 0.5 * self.down * m * m, (self.v - self.down * t).max(0.0))
        }
    }
    pub fn step(&mut self, now: f64, s: St) {
        let phase = match s {
            St::Wind => 1,
            St::Shoot => 2,
            St::Rest => 3,
            _ => 0,
        };
        if phase != self.phase {
            let (d, v) = self.at(now);
            (self.sum, self.v, self.start, self.phase) = (self.sum + d, v, now, phase);
        }
    }
    /// 转了多少（弧度，顺时针）。
    pub fn angle(&self, now: f64) -> f32 {
        (-self.rps * (self.sum + self.at(now).0) * std::f64::consts::TAU).rem_euclid(std::f64::consts::TAU) as f32
    }
}
