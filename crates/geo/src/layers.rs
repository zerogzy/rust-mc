//! 一件会动的东西：模型 + 几个控制器 + 当前姿势（AnimationProcessor）。
//! `tick` 是 GeckoLib 原来的做法（后面的控制器盖住前面的）；
//! `tick_layers` 是枪的做法：开火/换弹/待机里挑一个，走路那层叠加上去，收枪时走路让位。

use crate::anim::{AnimSet, Event};
use crate::control::{Controller, Play, Point, State};
use crate::{Model, Pose};
use glam::{Mat4, Vec3};
use std::sync::Arc;

/// 没动作管的骨头多少刻回到原位。
const RESET: f64 = 5.0;
const HIDE: &str = "hide_controller";

#[derive(Clone, Copy)]
struct Snap {
    /// 转、挪、缩放是不是正在动；停下来的时刻。
    moving: [bool; 3],
    since: [f64; 3],
}

/// 一根骨头这一帧的和。
pub type Points = [Option<Vec3>; 3];

#[derive(Default)]
struct Hide {
    held: Vec<Point>,
    /// 收枪开始时的姿势（从走路接过来）、收枪动作自己的第一帧。
    from: Vec<Pose>,
    first: Vec<Points>,
    last: Option<State>,
}

pub struct Rigged {
    pub model: Arc<Model>,
    pub set: Arc<AnimSet>,
    pub controllers: Vec<Controller>,
    /// 这一帧的姿势，和 model.bones 一一对应。改了 pose 再调 matrices 就能加程序动画。
    pub pose: Vec<Pose>,
    old: Vec<Pose>,
    snaps: Vec<Snap>,
    first: bool,
    hide: Hide,
    sums: Vec<(Points, Option<State>, bool)>,
    walks: Vec<Points>,
}

impl Rigged {
    pub fn new(model: Arc<Model>, set: Arc<AnimSet>, controllers: Vec<Controller>) -> Self {
        let pose: Vec<Pose> = model.bones.iter().map(|b| Pose::rest(b.rot)).collect();
        let n = pose.len();
        Self { model, set, controllers, old: pose.clone(), pose, snaps: vec![Snap { moving: [false; 3], since: [0.0; 3] }; n], first: true, hide: Hide::default(), sums: Vec::new(), walks: Vec::new() }
    }

    pub fn controller(&mut self, name: &str) -> Option<&mut Controller> {
        self.controllers.iter_mut().find(|c| c.name == name)
    }

    /// 原版做法。handle 的第一个参数是第几个控制器。
    pub fn tick(&mut self, now: f64, mut handle: impl FnMut(usize, &mut Controller, &AnimSet) -> Play, events: &mut Vec<Event>) {
        let n = self.pose.len();
        let mut done = vec![[false; 3]; n];
        for (i, c) in self.controllers.iter_mut().enumerate() {
            c.process(&self.set, &self.model, &self.old, now, self.first, |c, s| handle(i, c, s), events);
            for p in &c.points {
                let b = p.bone as usize;
                let rest = self.model.bones[b].rot;
                write(&mut self.pose[b], &mut self.old[b], &mut self.snaps[b], &mut done[b], [p.rot.map(|r| r + rest), p.pos, p.scale]);
            }
        }
        self.settle(now, &done);
    }

    /// 枪的做法。events 里带着是第几个控制器放的。
    pub fn tick_layers(&mut self, now: f64, mut handle: impl FnMut(usize, &mut Controller, &AnimSet) -> Play, events: &mut Vec<(usize, Event)>) {
        let mut heard = Vec::new();
        let n = self.pose.len();
        self.sums.clear();
        self.sums.resize(n, ([None; 3], None, false));
        self.walks.clear();
        self.walks.resize(n, [None; 3]);
        let (mut hide_state, mut hide_ticks, mut walking) = (State::Stopped, 0.0, false);
        let mut hiding = false;
        for (i, c) in self.controllers.iter_mut().enumerate() {
            c.process(&self.set, &self.model, &self.old, now, self.first, |c, s| handle(i, c, s), &mut heard);
            events.extend(heard.drain(..).map(|e| (i, e)));
            let is_hide = c.name == HIDE;
            let owns = is_hide && c.state != State::Stopped;
            if is_hide {
                (hide_state, hide_ticks) = (c.state, c.transition);
                if owns && (matches!(self.hide.last, None | Some(State::Stopped)) || self.hide.last == Some(State::Paused) && c.state != State::Paused) {
                    self.hide.held.clear();
                }
            }
            let walk = c.is_blended();
            let name = c.current().map(|a| a.name.clone());
            if walk {
                let name = name.as_deref().unwrap_or("");
                walking = c.state == State::Transitioning || c.state != State::Stopped && !name.is_empty() && !name.starts_with("animation.model.standing");
            }
            let paired = walk && name.is_some_and(|n| n.ends_with("_dwleft") || n.ends_with("_dwright"));
            for p in &c.points {
                let b = p.bone as usize;
                let v = [p.rot, p.pos, p.scale];
                if v == [None; 3] || paired && ["leftarm", "rightarm"].contains(&self.model.bones[b].name.to_ascii_lowercase().as_str()) {
                    continue;
                }
                if walk {
                    self.walks[b] = v;
                    continue;
                }
                if owns {
                    hiding = true;
                    self.hide.held.retain(|h| h.bone != p.bone);
                    self.hide.held.push(*p);
                }
                let s = &mut self.sums[b];
                let better = match s.1 {
                    None => true,
                    Some(_) if s.2 => false,
                    Some(State::Running) => owns,
                    Some(State::Transitioning) => owns || c.state == State::Running,
                    Some(_) => owns || matches!(c.state, State::Running | State::Transitioning),
                };
                if better {
                    *s = (v, Some(c.state), owns);
                }
            }
        }
        match hide_state {
            State::Paused => {
                for p in &self.hide.held {
                    hiding = true;
                    self.sums[p.bone as usize] = ([p.rot, p.pos, p.scale], Some(State::Paused), true);
                }
            }
            State::Stopped => {
                self.hide.held.clear();
                self.hide.from.clear();
            }
            _ => {}
        }
        if !matches!(hide_state, State::Stopped | State::Paused) && !matches!(self.hide.last, Some(State::Running | State::Transitioning)) {
            self.hide.from.clear();
            if hide_ticks <= 0.0 && walking {
                self.hide.from.extend_from_slice(&self.old);
                self.hide.first = vec![[None; 3]; n];
            }
        }
        self.hide.last = Some(hide_state);
        let mut done = vec![[false; 3]; n];
        for b in 0..n {
            let (sum, _, owned) = self.sums[b];
            let walk = if hiding { [None; 3] } else { self.walks[b] };
            let mut v: Points = std::array::from_fn(|k| match (sum[k], walk[k]) {
                (Some(a), Some(b)) => Some(a + b),
                (a, b) => a.or(b),
            });
            if let Some(r) = &mut v[0] {
                *r += self.model.bones[b].rot;
            }
            // 从走路直接收枪：动作的第一帧对到当前姿势上。
            if owned && let Some(f) = self.hide.from.get(b) {
                for (k, from) in [f.rot, f.pos, f.scale].into_iter().enumerate() {
                    if let Some(x) = &mut v[k] {
                        let first = *self.hide.first[b][k].get_or_insert(*x);
                        *x = from + *x - first;
                    }
                }
            }
            write(&mut self.pose[b], &mut self.old[b], &mut self.snaps[b], &mut done[b], v);
        }
        self.settle(now, &done);
    }

    /// 没人管的骨头慢慢回原位。
    fn settle(&mut self, now: f64, done: &[[bool; 3]]) {
        for (i, d) in done.iter().enumerate() {
            let (s, old, p) = (&mut self.snaps[i], &mut self.old[i], &mut self.pose[i]);
            let rest = Pose::rest(self.model.bones[i].rot);
            for k in 0..3 {
                if d[k] {
                    continue;
                }
                if s.moving[k] {
                    (s.moving[k], s.since[k]) = (false, now);
                }
                let mut t = ((now - s.since[k]) / RESET).min(1.0) as f32;
                let (was, goal, out) = match k {
                    0 => (&mut old.rot, rest.rot, &mut p.rot),
                    1 => (&mut old.pos, rest.pos, &mut p.pos),
                    _ => (&mut old.scale, rest.scale, &mut p.scale),
                };
                // 正好转满整圈的直接算回到原位，不倒着转回来。
                if k == 0 && t == 0.0 {
                    for j in 0..3 {
                        if was[j] != goal[j] && whole(was[j]) {
                            was[j] = goal[j];
                            t = 1.0;
                        }
                    }
                }
                *out = *was + (goal - *was) * t;
                if t >= 1.0 {
                    *was = *out;
                }
            }
        }
        self.first = false;
    }

    /// 每根骨头的模型矩阵（含父骨头）。
    pub fn matrices(&self, out: &mut Vec<Mat4>) {
        let at = out.len();
        for (b, p) in self.model.bones.iter().zip(&self.pose) {
            let m = p.matrix(b.pivot);
            out.push(b.parent.map_or(m, |i| out[at + i as usize] * m));
        }
    }
}

fn write(pose: &mut Pose, old: &mut Pose, s: &mut Snap, done: &mut [bool; 3], v: Points) {
    for (k, v) in v.into_iter().enumerate() {
        let Some(v) = v else { continue };
        match k {
            0 => (pose.rot, old.rot) = (v, v),
            1 => (pose.pos, old.pos) = (v, v),
            _ => (pose.scale, old.scale) = (v, v),
        }
        (s.moving[k], done[k]) = (true, true);
    }
}

fn whole(r: f32) -> bool {
    let n = (r / std::f32::consts::TAU).abs();
    let part = 1.0 - n.fract();
    part == 1.0 || part < 0.026 * n
}
