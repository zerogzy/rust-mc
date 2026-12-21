//! 动画控制器（AnimationController）：放哪段、放到哪、换动作时怎么过渡。
//! `Controller::blended` 是枪用的那种：自己记一份姿势，过渡按“从哪段到哪段”分别设。

use crate::anim::{Anim, AnimSet, Event, Loop};
use crate::ease::Ease;
use crate::{Model, Pose};
use glam::Vec3;
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Transitioning,
    Paused,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    Continue,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    pub name: Arc<str>,
    pub looped: Loop,
}

impl Stage {
    pub fn new(name: &str, looped: Loop) -> Self {
        Self { name: name.into(), looped }
    }
}

/// 从 from（None = 随便哪段）换到 to 要过渡几刻；reset：过渡完从头放，否则接着走过的时间放。
#[derive(Clone, Copy, Debug)]
pub struct Transition {
    pub from: Option<&'static str>,
    pub to: &'static str,
    pub ticks: f64,
    pub reset: bool,
}

struct Blend {
    /// 自己这层的姿势。
    top: Vec<Pose>,
    table: &'static [Transition],
    default: (f64, bool),
    previous: Option<Arc<Anim>>,
    reset: bool,
    progress: f64,
    speed: f32,
    /// 变速用 0.4 秒慢慢变过去：起始值、目标、开始时刻。
    ramp: Option<(f32, f32, f64)>,
}

/// 控制器这一帧给一根骨头的值。
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub bone: u16,
    pub rot: Option<Vec3>,
    pub pos: Option<Vec3>,
    pub scale: Option<Vec3>,
}

pub struct Controller {
    pub name: String,
    pub state: State,
    /// 过渡几刻。
    pub transition: f64,
    pub ease: Option<Ease>,
    pub speed: f64,
    queue: VecDeque<(Arc<Anim>, Loop)>,
    raw: Vec<Stage>,
    triggered: Option<Vec<Stage>>,
    current: Option<(Arc<Anim>, Loop)>,
    starts: Vec<Option<Pose>>,
    fired: Vec<bool>,
    reload: bool,
    reset_tick: bool,
    started: bool,
    stopped: bool,
    offset: f64,
    polled: f64,
    blend: Option<Box<Blend>>,
    pub(crate) points: Vec<Point>,
}

/// 去掉双持后缀，过渡表只写基本名字。
fn base(name: &str) -> &str {
    name.strip_suffix("_dwleft").or_else(|| name.strip_suffix("_dwright")).unwrap_or(name)
}

impl Controller {
    pub fn new(name: &str, transition: f64) -> Self {
        Self {
            name: name.into(),
            state: State::Stopped,
            transition,
            ease: None,
            speed: 1.0,
            queue: VecDeque::new(),
            raw: Vec::new(),
            triggered: None,
            current: None,
            starts: Vec::new(),
            fired: Vec::new(),
            reload: false,
            reset_tick: false,
            started: false,
            stopped: true,
            offset: 0.0,
            polled: -1.0,
            blend: None,
            points: Vec::new(),
        }
    }

    pub fn blended(name: &str, ticks: f64, reset: bool, table: &'static [Transition]) -> Self {
        let b = Blend { top: Vec::new(), table, default: (ticks, reset), previous: None, reset: true, progress: 0.0, speed: 1.0, ramp: None };
        Self { blend: Some(Box::new(b)), ..Self::new(name, ticks) }
    }

    pub fn is_blended(&self) -> bool {
        self.blend.is_some()
    }
    pub fn current(&self) -> Option<&Arc<Anim>> {
        self.current.as_ref().map(|c| &c.0)
    }
    pub fn raw(&self) -> &[Stage] {
        &self.raw
    }
    /// 放到几分之几（只有混合的那种记）。
    pub fn progress(&self) -> f64 {
        self.blend.as_ref().map_or(0.0, |b| b.progress)
    }
    pub fn finished(&self) -> bool {
        !self.raw.is_empty() && self.state == State::Stopped
    }
    /// 下一次 set 就算是同一段也重新开始。
    pub fn restart(&mut self) {
        self.reload = true;
    }
    pub fn stop(&mut self) {
        self.state = State::Stopped;
    }
    pub fn clear(&mut self) {
        if let Some(b) = &mut self.blend {
            b.top.clear();
        }
        self.queue.clear();
        self.raw.clear();
        self.current = None;
        self.triggered = None;
    }

    /// 插播一段，放完回到平时那段。
    pub fn trigger(&mut self, stages: Vec<Stage>) {
        self.triggered = Some(stages);
        if self.state == State::Stopped {
            (self.state, self.reset_tick, self.started) = (State::Transitioning, true, true);
        }
    }

    /// setAnimation：换成这段；已经在放就不动。
    pub fn set(&mut self, set: &AnimSet, stages: &[Stage]) {
        if stages.is_empty() {
            return self.stop();
        }
        if !self.reload && self.raw == stages {
            return;
        }
        let mut queue = VecDeque::with_capacity(stages.len());
        for s in stages {
            match set.get(&s.name) {
                Some(a) => queue.push_back((a.clone(), s.looped)),
                None => return self.stop(),
            }
        }
        self.queue = queue;
        self.raw.clear();
        self.raw.extend_from_slice(stages);
        (self.reset_tick, self.state, self.started, self.reload) = (true, State::Transitioning, true, false);
        self.pick();
    }

    /// 按“从哪段到哪段”定过渡。
    fn pick(&mut self) {
        let Some(b) = &mut self.blend else { return };
        let mut t = b.default;
        if let Some((a, _)) = &self.current {
            let to = base(&a.name);
            let from = b.previous.as_ref().map(|p| base(&p.name));
            if let Some(d) = b.table.iter().find(|d| d.to == to && d.from == from) {
                t = (d.ticks, d.reset);
            }
        }
        (self.transition, b.reset) = t;
    }

    fn adjust(&mut self, now: f64) -> f64 {
        if !self.reset_tick {
            let speed = match &mut self.blend {
                None => self.speed,
                Some(b) => {
                    let target = self.speed as f32;
                    match b.ramp {
                        Some((_, to, _)) if to == target => {}
                        None => b.speed = target,
                        _ => {}
                    }
                    if b.ramp.is_none_or(|r| r.1 != target) {
                        b.ramp = Some((b.speed, target, now));
                    }
                    let (from, to, since) = b.ramp.unwrap();
                    b.speed = from + (to - from) * ((now - since) / 8.0).clamp(0.0, 1.0) as f32;
                    b.speed as f64
                }
            };
            return speed * (now - self.offset).max(0.0);
        }
        if self.state != State::Stopped {
            self.offset = now;
        }
        self.reset_tick = false;
        0.0
    }

    /// 走到 now 刻。snaps 是所有控制器合起来的上一帧姿势；handle 决定放不放、放哪段；events 收到点的声音帧。
    pub fn process(&mut self, set: &AnimSet, model: &Model, snaps: &[Pose], now: f64, first: bool, mut handle: impl FnMut(&mut Self, &AnimSet) -> Play, events: &mut Vec<Event>) {
        self.points.clear();
        if let Some(b) = &mut self.blend {
            if first {
                b.top.clear();
            }
            if b.top.len() != model.bones.len() {
                b.top = model.bones.iter().map(|b| Pose::rest(b.rot)).collect();
            }
        }
        self.step(set, model, snaps, now, first, &mut handle, events);
        if let Some(b) = &mut self.blend {
            for p in &self.points {
                let t = &mut b.top[p.bone as usize];
                if let Some(r) = p.rot {
                    t.rot = r + model.bones[p.bone as usize].rot;
                }
                if let Some(v) = p.pos {
                    t.pos = v;
                }
                if let Some(v) = p.scale {
                    t.scale = v;
                }
            }
        }
    }

    fn step(&mut self, set: &AnimSet, model: &Model, snaps: &[Pose], now: f64, first: bool, handle: &mut impl FnMut(&mut Self, &AnimSet) -> Play, events: &mut Vec<Event>) {
        let mut tick = self.adjust(now);
        if self.state == State::Transitioning && tick >= self.transition {
            self.reset_tick = self.blend.as_ref().is_none_or(|b| b.reset);
            self.state = State::Running;
            tick = self.adjust(now);
        }
        let play = self.decide(set, handle);
        if play == Play::Stop || (self.current.is_none() && self.queue.is_empty()) {
            (self.state, self.stopped) = (State::Stopped, true);
            return;
        }
        if self.started && (self.reset_tick || self.stopped) {
            self.stopped = false;
            tick = self.adjust(now);
            if self.current.is_none() {
                self.state = State::Transitioning;
            }
        } else if self.current.is_none() {
            (self.reset_tick, self.state, self.started, self.reload) = (true, State::Transitioning, true, false);
            tick = self.adjust(now);
        } else if self.state != State::Transitioning {
            self.state = State::Running;
        }
        if self.state == State::Running {
            self.run(model, snaps, tick, now, events);
        } else if self.state == State::Transitioning {
            if self.polled != now && (tick == 0.0 || first) {
                (self.started, self.polled) = (false, now);
                self.next(model, snaps);
                if self.current.is_none() {
                    return;
                }
            }
            let Some((a, _)) = self.current.clone() else { return };
            let (len, ease) = (self.transition, self.ease);
            let blend = self.blend.as_ref().map(|b| if b.reset { 0.0 } else { len });
            let t = if tick >= len { 1.0 } else { ease.unwrap_or(Ease::LINEAR).at(tick / len, None) as f32 };
            for k in &a.tracks {
                let Some(s) = self.starts.get(k.bone as usize).copied().flatten() else { continue };
                let goal = |keys: &crate::anim::Keys| match blend {
                    Some(at) => keys.at(at, ease),
                    None => keys.start(0.0),
                };
                let go = |keys: &crate::anim::Keys, from: Vec3| (!keys.is_empty()).then(|| from + (goal(keys) - from) * t);
                self.points.push(Point { bone: k.bone, rot: go(&k.rot, s.rot - model.bones[k.bone as usize].rot), pos: go(&k.pos, s.pos), scale: go(&k.scale, s.scale) });
            }
        }
        if let Some(b) = &mut self.blend {
            b.progress = self.current.as_ref().map_or(0.0, |c| (tick / c.0.len).clamp(0.0, 1.0));
        }
    }

    fn decide(&mut self, set: &AnimSet, handle: &mut impl FnMut(&mut Self, &AnimSet) -> Play) -> Play {
        if let Some(t) = self.triggered.take() {
            if self.raw != t {
                let old = self.current.take();
                if let Some(b) = &mut self.blend {
                    b.previous = old.map(|o| o.0);
                }
            }
            self.set(set, &t);
            if !self.finished() {
                self.triggered = Some(t);
                return Play::Continue;
            }
            self.reload = true;
        }
        handle(self, set)
    }

    /// 排队的下一段，记下过渡的起点。
    fn next(&mut self, model: &Model, snaps: &[Pose]) {
        self.current = self.queue.pop_front();
        self.fired.clear();
        let Some((a, _)) = &self.current else { return };
        let a = a.clone();
        self.pick();
        self.save(&a, model, snaps);
    }

    fn save(&mut self, a: &Anim, model: &Model, snaps: &[Pose]) {
        self.starts.resize(model.bones.len(), None);
        let from = self.blend.as_ref().map_or(snaps, |b| &b.top[..]);
        for k in &a.tracks {
            self.starts[k.bone as usize] = Some(from[k.bone as usize]);
        }
    }

    fn run(&mut self, model: &Model, snaps: &[Pose], mut tick: f64, now: f64, events: &mut Vec<Event>) {
        let (mut a, how) = self.current.clone().unwrap();
        if tick >= a.len {
            let how = if how == Loop::Default { a.looped } else { how };
            match how {
                Loop::Hold => self.state = State::Paused,
                Loop::Loop => {
                    self.reset_tick = true;
                    tick = self.adjust(now);
                    self.fired.clear();
                }
                _ => {
                    self.fired.clear();
                    if self.queue.is_empty() {
                        self.state = State::Stopped;
                        if self.blend.is_none() {
                            return;
                        }
                        tick = a.len;
                    } else {
                        (self.state, self.reset_tick) = (State::Transitioning, true);
                        tick = self.adjust(now);
                        let old = std::mem::replace(&mut self.current, self.queue.pop_front());
                        a = self.current.as_ref().unwrap().0.clone();
                        if let Some(b) = &mut self.blend {
                            b.previous = old.map(|o| o.0);
                            self.pick();
                            self.save(&a, model, snaps);
                        }
                    }
                }
            }
        }
        for k in &a.tracks {
            let go = |keys: &crate::anim::Keys| (!keys.is_empty()).then(|| keys.at(tick, self.ease));
            self.points.push(Point { bone: k.bone, rot: go(&k.rot), pos: go(&k.pos), scale: go(&k.scale) });
        }
        let at = tick + self.transition;
        self.fired.resize(a.events.len(), false);
        for (e, done) in a.events.iter().zip(&mut self.fired) {
            if at >= e.at && !*done {
                *done = true;
                events.push(e.clone());
            }
        }
        if let Some(b) = &mut self.blend {
            b.progress = (tick / a.len).clamp(0.0, 1.0);
        }
    }
}
