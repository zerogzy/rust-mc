//! 拿在一只手里的枪：状态机、骨骼动画、程序动画合在一起。

use geo::{Controller, Loop, Play, Rigged, Stage, State, Transition};
use glam::{DVec3, Mat4, Quat, Vec3};
use sim::item::Stack;
use std::sync::Arc;
use world::BlockId;

use super::data::{Shell, pick};
use super::look::{self, Look};
use super::motion::{Climb, Kick, Rumble, Shake, Slide, Spin, Sway, rand};
use super::stack::{self, Build};
use super::state::{Env, Ev, Machine, St};
use super::walk::{self, At, Foot, Walk};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ctl {
    Walk,
    /// 第几步换弹。
    Reload(usize),
    Fire,
    Wind,
    Rest,
    Draw,
    Hide,
    Inspect,
    Idle,
    Mode,
}

const fn tr(from: &'static str, to: &'static str, ticks: f64) -> Transition {
    Transition { from: Some(from), to, ticks, reset: false }
}

static WALKS: [Transition; 10] = [
    tr("animation.model.standing", "animation.model.walking", 2.0),
    tr("animation.model.standing", "animation.model.walking_backwards", 2.0),
    tr("animation.model.standing", "animation.model.runningstart", 2.0),
    tr("animation.model.walking", "animation.model.runningstart", 2.0),
    tr("animation.model.runningstart", "animation.model.running", 2.0),
    tr("animation.model.runningstart", "animation.model.runningend", 3.0),
    tr("animation.model.running", "animation.model.runningend", 2.0),
    tr("animation.model.runningend", "animation.model.walking", 3.0),
    tr("animation.model.runningend", "animation.model.standing", 3.0),
    tr("animation.model.runningend", "animation.model.runningstart", 2.0),
];

/// 弹出来的弹壳，坐标在枪的模型里（每刻走一步）。
pub struct Casing {
    pub shell: &'static Shell,
    pub pos: [DVec3; 2],
    pub turn: [Quat; 2],
    vel: DVec3,
    spin: Vec3,
    pub age: u32,
}

const CASING_LIFE: u32 = 30;

impl Casing {
    fn new(shell: &'static Shell) -> Self {
        let about = |v: f64, k: f64| v + (rand() * 2.0 - 1.0) * k;
        let (base, vary) = match &shell.model {
            m if m.contains("shotgun") => ([10.0, 8.0, 18.0], [4.0, 5.0, 7.0]),
            m if m.contains("pistol") => ([18.0, 26.0, 34.0], [8.0, 10.0, 12.0]),
            _ => ([24.0, 20.0, 40.0], [10.0, 10.0, 14.0]),
        };
        let spin = std::array::from_fn(|i| (about(base[i], vary[i]).max(0.0) * if rand() < 0.5 { 1.0 } else { -1.0 }).to_radians() as f32);
        let vel = DVec3::new(about(1.1, 0.15), about(0.35, 0.1) * shell.lift as f64, 0.0) * 0.14;
        let turn = Quat::from_rotation_y(std::f32::consts::PI);
        Self { shell, pos: [DVec3::ZERO; 2], turn: [turn; 2], vel, spin: Vec3::from(spin), age: 0 }
    }
    fn tick(&mut self) -> bool {
        (self.pos[0], self.turn[0]) = (self.pos[1], self.turn[1]);
        self.age += 1;
        self.pos[1] += self.vel;
        self.vel.y -= 0.004;
        let s = self.spin;
        self.turn[1] = (Quat::from_rotation_z(s.z) * Quat::from_rotation_y(s.y) * Quat::from_rotation_x(s.x) * self.turn[1]).normalize();
        self.spin *= 0.96;
        self.age < CASING_LIFE
    }
    pub fn matrix(&self, pt: f32) -> Mat4 {
        let p = ((self.age as f32 + pt) / CASING_LIFE as f32).clamp(0.0, 1.0);
        let k = if p <= 0.92 { 1.0 } else { (1.0 - (p - 0.92) / 0.08).clamp(0.0, 1.0) };
        let at = self.pos[0].lerp(self.pos[1], pt as f64).as_vec3();
        Mat4::from_scale_rotation_translation(Vec3::splat(k), self.turn[0].slerp(self.turn[1], pt), at)
    }
}

/// 播放列表里等着的一段：动作、循环、过渡几刻。
type Next = Option<(String, Loop, Option<f64>)>;

pub struct Held {
    pub id: BlockId,
    pub tag: u32,
    pub off: bool,
    pub b: Arc<Build>,
    pub look: Arc<Look>,
    pub m: Machine,
    pub rig: Rigged,
    ctls: Vec<Ctl>,
    todo: Vec<Next>,
    /// 双持时动作名的后缀。
    side: &'static str,
    pub walk: Walk,
    pub sway: Sway,
    pub kick: Kick,
    pub shake: Shake,
    pub climb: Climb,
    pub aim: Slide,
    pub spin: Option<Spin>,
    /// 换弹时镜头歪：正在歪的、还没到时候的（什么时候、多久、幅度、衰减）。
    pub rumble: Rumble,
    jolts: Vec<[f64; 4]>,
    pub casings: Vec<Casing>,
    /// 上一次开火是什么时候。
    pub fired: f64,
    pub shot: bool,
}

impl Held {
    pub fn new(s: &Stack, off: bool, now: f64) -> Option<Self> {
        let b = stack::build(s);
        let g = super::data::gun_of(s.id)?;
        let look = look::look(&g.name)?;
        let mut ctls = vec![Ctl::Walk];
        ctls.extend((0..g.steps.len()).map(Ctl::Reload));
        ctls.extend([Ctl::Fire, Ctl::Wind, Ctl::Rest, Ctl::Draw, Ctl::Hide, Ctl::Inspect, Ctl::Idle, Ctl::Mode]);
        let make = |c: &Ctl| match c {
            Ctl::Walk => Controller::blended("walking", 2.0, false, &WALKS),
            Ctl::Hide => Controller::new("hide_controller", 0.0),
            _ => Controller::new("", 0.0),
        };
        let rig = Rigged::new(look.model.clone(), look.anims.clone(), ctls.iter().map(make).collect());
        let mut m = Machine::new(now);
        m.ammo = b.loaded();
        Some(Self {
            id: s.id,
            tag: s.tag,
            off,
            look,
            m,
            rig,
            todo: vec![None; ctls.len()],
            ctls,
            side: "",
            walk: Walk::new(now),
            sway: Sway::new(g.sway, now),
            kick: Kick::new(g, now),
            shake: Shake::default(),
            climb: Climb::new(g.view_recoil),
            aim: Slide::new(400.0),
            spin: Spin::new(g),
            rumble: Rumble::default(),
            jolts: Vec::new(),
            casings: Vec::new(),
            fired: -1e9,
            shot: false,
            b,
        })
    }

    /// 枪还是那把，装的东西变了。
    pub fn refresh(&mut self, s: &Stack) {
        let mode = self.b.mode.clone();
        (self.tag, self.b) = (s.tag, stack::build(s));
        if self.b.mode != mode || self.m.ammo != self.b.loaded() {
            self.m.ammo = self.b.loaded();
        }
    }

    /// both：两只手都拿着枪。
    pub fn pair(&mut self, both: bool) {
        self.side = match (both && self.b.gun().dual, self.off) {
            (true, true) => "_dwleft",
            (true, false) => "_dwright",
            _ => "",
        };
    }

    /// 双持时优先用左右手专门的动作。
    fn clip(&self, name: &str) -> String {
        let own = format!("{name}{}", self.side);
        if self.look.anims.get(&own).is_some() { own } else { name.to_string() }
    }

    pub fn hide_ms(&self) -> f64 {
        self.look.anims.get(&self.clip("animation.model.hide")).map_or(400.0, |a| a.len * 50.0)
    }

    fn env(&self, now: f64, spare: u32, sprinting: bool) -> Env<'_> {
        Env { now, b: &self.b, spare, held: true, sprinting, running: walk::rushing(&self.rig.controllers[0]), hide_ms: self.hide_ms() }
    }

    /// 让状态机做一件事，顺带把动画和晃动排上；发生了什么放进 out。
    pub fn act<R>(&mut self, now: f64, spare: u32, sprinting: bool, look: [f64; 2], out: &mut Vec<Ev>, f: impl FnOnce(&mut Machine, &Env, &mut Vec<Ev>) -> R) -> R {
        let b = self.b.clone();
        let e = Env { b: &b, ..self.env(now, spare, sprinting) };
        let from = out.len();
        let r = f(&mut self.m, &Env { b: &b, ..e }, out);
        for i in from..out.len() {
            self.react(now, out[i], look);
        }
        r
    }

    fn play(&mut self, c: Ctl, name: &str, ticks: Option<f64>) {
        if let Some(i) = self.ctls.iter().position(|x| *x == c) {
            self.todo[i] = Some((self.clip(name), if c == Ctl::Idle { Loop::Loop } else { Loop::Hold }, ticks));
        }
    }

    fn react(&mut self, now: f64, ev: Ev, look: [f64; 2]) {
        let b = self.b.clone();
        let g = b.gun();
        let c = self.m.ctx(&b);
        let name = |list: &[super::data::Clip], or: &str| pick(list, &c).map_or(or, |x| x.name.as_str()).to_string();
        match ev {
            Ev::Draw => self.play(Ctl::Draw, &name(&g.draw, "animation.model.draw"), None),
            Ev::Hide => self.play(Ctl::Hide, "animation.model.hide", Some(self.m.hide_ticks)),
            Ev::Inspect => self.play(Ctl::Inspect, &name(&g.inspect, "animation.model.inspect"), None),
            Ev::Idle => {
                if !g.idle.is_empty() {
                    self.play(Ctl::Idle, &name(&g.idle, "animation.model.idle"), None);
                }
            }
            Ev::Prep | Ev::Load(_) | Ev::Done => {
                self.jolts.clear();
                for (i, s) in g.steps.iter().enumerate() {
                    if Some(s.phase) == self.m.st.phase() && s.when.test(&c) {
                        self.play(Ctl::Reload(i), &s.clip, None);
                        self.jolts.extend(s.shakes.iter().map(|k| [now + k[0], k[1], k[2], k[3]]));
                    }
                }
            }
            Ev::Wind => self.play(Ctl::Wind, &name(b.mode().map_or(&[], |m| &m.prepare_clips), "animation.model.preparefire"), None),
            Ev::Fire => {
                self.play(Ctl::Fire, &name(b.mode().map_or(&[], |m| &m.fire_clips), "animation.model.fire"), None);
                let (aiming, k) = (self.m.aiming, b.recoil());
                self.kick.fire(now, aiming, k);
                self.sway.fire(now, self.m.shots, aiming);
                self.climb.fire(now, self.m.shots, aiming, k, look);
                self.shake.fire(now, b.mode().and_then(|m| m.shake).unwrap_or(g.shake));
                (self.fired, self.shot) = (now, true);
                if let Some(s) = b.shell() {
                    self.casings.push(Casing::new(s));
                }
            }
            Ev::Rest => {
                self.play(Ctl::Rest, &name(b.mode().map_or(&[], |m| &m.complete_clips), "animation.model.completefire"), None);
                self.climb.release(now);
            }
            Ev::Begin => self.kick.start(),
            Ev::End => self.climb.release(now),
        }
    }

    /// 换了射击模式。
    pub fn mode_clip(&mut self) {
        self.play(Ctl::Mode, "animation.model.enablefiremode", None);
    }

    pub fn set_aim(&mut self, now: f64, on: bool) {
        if self.m.aiming != on {
            self.m.aiming = on;
            self.kick.aim(now, on);
        }
    }

    /// 每 5 毫秒。
    pub fn step(&mut self, now: f64, spare: u32, sprinting: bool, look: [f64; 2], out: &mut Vec<Ev>) {
        self.act(now, spare, sprinting, look, out, |m, e, o| m.update(e, o));
        self.sway.step(self.m.aiming);
        self.shake.step();
        if let Some(s) = &mut self.spin {
            s.step(now, self.m.st);
        }
    }

    /// 每刻（20 Hz）。
    pub fn tick(&mut self) {
        self.casings.retain_mut(Casing::tick);
    }

    /// 每帧：算好这一帧的姿势；听到的声音放进 heard（名字、音量）。look = 玩家的俯仰、左右，后坐直接改它。
    pub fn frame(&mut self, now: f64, foot: &Foot, look: &mut [f64; 2], heard: &mut Vec<(String, f32)>) {
        let aiming = self.m.aiming;
        self.aim.set(now, aiming);
        self.aim.frame(now);
        self.sway.frame(now, aiming);
        self.kick.frame(now, aiming);
        self.shake.frame(now);
        self.climb.frame(now, look);
        if let Some(i) = self.jolts.iter().position(|j| now >= j[0]) {
            let [_, ms, amp, decay] = self.jolts.swap_remove(i);
            if self.m.st.reloading() {
                self.rumble.go(now, amp, decay, 1.0, 0.05, ms);
            }
        }
        self.rumble.frame(now);
        self.walk.update(foot, now, &self.rig.controllers[0]);
        let walk = (self.walk.at != At::None).then(|| self.clip(self.walk.at.clip()));
        let set = self.look.anims.clone();
        let w = &mut self.rig.controllers[0];
        w.speed = foot.speed;
        match walk {
            Some(n) => w.set(&set, &[Stage::new(&n, Loop::Default)]),
            None => {
                w.restart();
                w.clear();
            }
        }
        let Self { rig, todo, ctls, m, b, .. } = self;
        let (st, g) = (m.st, b.gun());
        let (c, first) = (m.ctx(b), foot.first);
        let calm = !matches!(st, St::Switch | St::Draw | St::Inspect) && !st.reloading();
        let handle = |i: usize, k: &mut Controller, set: &geo::AnimSet| {
            if !first {
                return Play::Stop;
            }
            if ctls[i] == Ctl::Walk {
                return Play::Continue;
            }
            if let Some((name, how, ticks)) = todo[i].take() {
                if set.get(&name).is_some() {
                    if let Some(t) = ticks {
                        k.transition = t;
                    }
                    let same = k.current().is_some_and(|a| *a.name == *name) && how == Loop::Loop && k.state == State::Running;
                    if !same {
                        k.restart();
                        k.set(set, &[Stage::new(&name, how)]);
                    }
                } else {
                    k.restart();
                }
            }
            let live = matches!(k.state, State::Running | State::Transitioning);
            let on = match ctls[i] {
                Ctl::Walk => true,
                Ctl::Reload(n) => Some(g.steps[n].phase) == st.phase() && g.steps[n].when.test(&c),
                Ctl::Fire => st == St::Shoot || g.complete_ms == 0.0 && st.idle() && g.idle.is_empty() || calm && live,
                Ctl::Wind => st == St::Wind,
                Ctl::Rest => st == St::Rest,
                Ctl::Draw => st == St::Draw || live && !st.reloading() && !st.firing() && !matches!(st, St::Inspect | St::Switch),
                Ctl::Hide => st.hiding(),
                Ctl::Inspect => st == St::Inspect,
                Ctl::Idle => st == St::Idle && !g.idle.is_empty() || live && calm && !st.firing(),
                Ctl::Mode => st == St::Switch || live && !st.firing() && !st.reloading(),
            };
            if on { Play::Continue } else { Play::Stop }
        };
        let mut events = Vec::new();
        rig.tick_layers(now / 50.0, handle, &mut events);
        for (i, e) in events {
            if e.what == geo::What::Sound {
                let name = e.text.strip_prefix("pointblank:").unwrap_or(&e.text).to_string();
                heard.push((name, if ctls[i] == Ctl::Fire { g.fire_volume } else { 1.0 }));
            }
        }
    }

    /// `_camera_` 骨头这一帧转了多少（弧度）。
    pub fn camera(&self) -> Vec3 {
        self.look.camera.map_or(Vec3::ZERO, |b| self.rig.pose[b as usize].rot)
    }

    /// 每根骨头的矩阵，转管已经转好。
    pub fn bones(&mut self, now: f64) -> Vec<Mat4> {
        let mut out = Vec::new();
        let turn = self.spin.as_ref().and_then(|s| self.look.model.find(&s.bone).map(|b| (b as usize, s.angle(now))));
        if let Some((b, a)) = turn {
            self.rig.pose[b].rot.z += a;
        }
        self.rig.matrices(&mut out);
        if let Some((b, a)) = turn {
            self.rig.pose[b].rot.z -= a;
        }
        out
    }
}
