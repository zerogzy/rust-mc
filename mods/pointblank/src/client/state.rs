//! 一把拿在手里的枪在干什么（GunClientState 的状态机）。
//! 原版每种状态都分“刚进入”和“等时间到”两个，这里合成一个：`since` 起等 `ms` 毫秒。

use crate::data::{Clip, Ctx, Fire, Phase, pick};
use crate::stack::Build;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum St {
    /// 刚闲下来。
    Ready,
    Idle,
    Draw,
    Hiding,
    Hidden,
    Inspect,
    /// 换射击模式。
    Switch,
    /// 换弹：准备、装、收尾。
    Prep,
    Load,
    Done,
    /// 开枪：准备（转管）、打、收尾。
    Wind,
    Shoot,
    Rest,
}

impl St {
    pub fn idle(self) -> bool {
        matches!(self, St::Ready | St::Idle)
    }
    pub fn reloading(self) -> bool {
        matches!(self, St::Prep | St::Load | St::Done)
    }
    pub fn firing(self) -> bool {
        matches!(self, St::Wind | St::Shoot | St::Rest)
    }
    pub fn hiding(self) -> bool {
        matches!(self, St::Hiding | St::Hidden)
    }
    pub fn phase(self) -> Option<Phase> {
        match self {
            St::Prep => Some(Phase::Preparing),
            St::Load => Some(Phase::Reloading),
            St::Done => Some(Phase::Completing),
            _ => None,
        }
    }
}

/// 状态变化时通知外面。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ev {
    Draw,
    Hide,
    Inspect,
    Idle,
    Prep,
    /// 装进去几发。
    Load(u32),
    Done,
    Wind,
    Fire,
    Rest,
    /// 开始、结束一串射击。
    Begin,
    End,
}

/// 每一步要看的外面的情况。
pub struct Env<'a> {
    pub now: f64,
    pub b: &'a Build,
    /// 身上还有多少能装的弹药（创造模式是无限）。
    pub spare: u32,
    /// 还拿在手里。
    pub held: bool,
    pub sprinting: bool,
    /// 正在放跑步动作的开头。
    pub running: bool,
    /// 收枪动作多长。
    pub hide_ms: f64,
}

pub struct Machine {
    pub st: St,
    pub since: f64,
    ms: f64,
    pub shots: u32,
    pub trigger: bool,
    pub aiming: bool,
    pub ammo: u32,
    /// 换弹第几轮。
    pub round: i32,
    left: u32,
    /// 装完再收枪。
    hide_after: bool,
    /// 收枪动作从上一个姿势过渡几刻。
    pub hide_ticks: f64,
    /// 屏幕上的提示：哪句、到什么时候。
    pub say: Option<(Say, f64)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Say {
    Reloading,
    Preparing,
    Completing,
    FreeHand,
}

impl Say {
    pub fn key(self) -> &'static str {
        match self {
            Say::Reloading => "message.pointblank.reloading",
            Say::Preparing => "message.pointblank.preparing",
            Say::Completing => "message.pointblank.completing",
            Say::FreeHand => "message.pointblank.reload_requires_free_offhand",
        }
    }
}

impl Machine {
    pub fn new(now: f64) -> Self {
        Self {
            st: St::Ready,
            since: now,
            ms: 0.0,
            shots: 0,
            trigger: false,
            aiming: false,
            ammo: 0,
            round: 0,
            left: 0,
            hide_after: false,
            hide_ticks: 0.0,
            say: None,
        }
    }

    pub fn ctx<'a>(&self, b: &'a Build) -> Ctx<'a> {
        Ctx { root: b, item: b, ammo: self.ammo.min(i32::MAX as u32) as i32, round: self.round, hands: true }
    }

    /// 现在该显示的提示。
    pub fn saying(&self, now: f64) -> Option<Say> {
        let (s, until) = self.say?;
        let ok = match s {
            Say::Reloading => self.st.reloading(),
            Say::Preparing => self.st == St::Wind,
            Say::Completing => self.st == St::Rest,
            Say::FreeHand => true,
        };
        (ok && now < until).then_some(s)
    }

    fn enter(&mut self, e: &Env, to: St, out: &mut Vec<Ev>) {
        let from = self.st;
        let (b, gun) = (e.b, e.b.gun());
        let ms = |c: Option<&Clip>| c.and_then(|c| c.ms).unwrap_or(0.0);
        (self.st, self.since) = (to, e.now);
        let c = self.ctx(b);
        self.ms = match to {
            St::Draw => ms(pick(&gun.draw, &c)),
            St::Inspect => ms(pick(&gun.inspect, &c)),
            St::Hiding => e.hide_ms,
            St::Shoot => {
                let rpm = b.mode().map_or(0.0, |m| m.rpm);
                60_000.0 / if rpm > 0.0 { rpm } else { gun.rpm }
            }
            St::Wind => b.mode().and_then(|m| pick(&m.prepare_clips, &c)).map_or(gun.prepare_ms, |c| c.ms.unwrap_or(0.0)),
            St::Rest => b.mode().and_then(|m| pick(&m.complete_clips, &c)).map_or(gun.complete_ms, |c| c.ms.unwrap_or(0.0)),
            St::Idle if !gun.idle.is_empty() => ms(pick(&gun.idle, &c)),
            St::Idle => f64::INFINITY,
            _ => 0.0,
        };
        let say = |s, ms| Some((s, e.now + ms));
        match to {
            St::Ready => (self.hide_after, self.shots) = (false, 0),
            St::Idle => {
                self.shots = 0;
                out.push(Ev::Idle);
            }
            St::Draw => out.push(Ev::Draw),
            St::Hiding => {
                self.hide_ticks = if from == St::Done { 1.0 } else { 0.0 };
                (self.hide_after, self.trigger, self.aiming) = (false, false, false);
                out.push(Ev::Hide);
            }
            St::Inspect => out.push(Ev::Inspect),
            St::Prep => {
                self.hide_after = false;
                self.round = self.ammo as i32 - 1;
                self.left = e.spare.min(b.capacity().saturating_sub(self.ammo));
                self.say = say(Say::Reloading, 10_000.0);
                self.ms = step_again(b, self, Phase::Preparing);
                out.push(Ev::Prep);
            }
            St::Load => {
                self.round += 1;
                let n = self.left.min(gun.per_round);
                self.left -= n;
                self.ammo += n;
                self.ms = step_again(b, self, Phase::Reloading);
                out.push(Ev::Load(n));
            }
            St::Done => {
                self.round = 0;
                self.ms = step_again(b, self, Phase::Completing);
                out.push(Ev::Done);
            }
            St::Wind => {
                self.say = say(Say::Preparing, 3500.0);
                out.push(Ev::Wind);
            }
            St::Shoot => {
                if !b.endless() {
                    self.ammo = self.ammo.saturating_sub(1);
                }
                self.shots += 1;
                out.push(Ev::Fire);
            }
            St::Rest => {
                self.say = say(Say::Completing, 3500.0);
                out.push(Ev::Rest);
            }
            _ => {}
        }
        match (from.firing(), to.firing()) {
            (false, true) => out.push(Ev::Begin),
            (true, false) => out.push(Ev::End),
            _ => {}
        }
    }

    /// 时间到了就往下走。
    pub fn update(&mut self, e: &Env, out: &mut Vec<Ev>) {
        if !e.held {
            self.aiming = false;
        }
        for _ in 0..8 {
            let over = e.now - self.since > self.ms;
            let next = match self.st {
                St::Ready if over => St::Idle,
                St::Idle if over => St::Idle,
                St::Draw | St::Inspect | St::Switch | St::Rest if over => St::Ready,
                St::Hiding if over => St::Hidden,
                St::Prep if over => St::Load,
                St::Load if over => if self.left > 0 { St::Load } else { St::Done },
                St::Done if over => if self.hide_after { St::Hiding } else { St::Ready },
                St::Wind if !self.trigger => St::Ready,
                St::Wind if over => St::Shoot,
                St::Shoot if over => {
                    let m = e.b.mode();
                    let burst = m.map_or(0, |m| if m.burst > 0 { m.burst } else { e.b.gun().burst });
                    let more = match m.map(|m| m.fire) {
                        Some(Fire::Auto) => true,
                        Some(Fire::Burst) => self.shots < burst,
                        _ => false,
                    };
                    if more && self.ammo > 0 && self.trigger && e.held { St::Shoot } else { St::Rest }
                }
                _ => break,
            };
            self.enter(e, next, out);
        }
    }

    fn go(&mut self, e: &Env, to: St, out: &mut Vec<Ev>) -> bool {
        self.enter(e, to, out);
        self.update(e, out);
        true
    }

    pub fn draw(&mut self, e: &Env, out: &mut Vec<Ev>) -> bool {
        (self.st.idle() || self.st.hiding()) && self.go(e, St::Draw, out)
    }

    pub fn inspect(&mut self, e: &Env, out: &mut Vec<Ev>) -> bool {
        self.st.idle() && self.go(e, St::Inspect, out)
    }

    /// 能换射击模式就进入（换成哪种由外面改）。
    pub fn switch(&mut self, e: &Env, out: &mut Vec<Ev>) -> bool {
        if !self.st.idle() {
            return false;
        }
        self.enter(e, St::Switch, out);
        true
    }

    pub fn reload(&mut self, e: &Env, out: &mut Vec<Ev>) -> bool {
        self.st.idle() && !e.b.endless() && e.spare.min(e.b.capacity().saturating_sub(self.ammo)) > 0 && self.go(e, St::Prep, out)
    }

    /// 扣扳机。
    pub fn fire(&mut self, e: &Env, out: &mut Vec<Ev>) -> bool {
        self.trigger = true;
        let ok = self.st.idle() || self.st == St::Inspect;
        ok && self.ammo > 0 && !e.sprinting && !e.running && self.go(e, St::Wind, out)
    }

    /// 换下去之前先收枪。true = 收了，或者等装完再收。
    pub fn stow(&mut self, e: &Env, out: &mut Vec<Ev>) -> bool {
        match self.st {
            St::Hiding | St::Hidden => true,
            St::Load | St::Done => {
                self.hide_after = true;
                true
            }
            St::Wind | St::Shoot | St::Rest => false,
            _ => self.go(e, St::Hiding, out),
        }
    }

    /// 又换回来了。
    pub fn unstow(&mut self, e: &Env, out: &mut Vec<Ev>) {
        self.hide_after = false;
        if self.st.hiding() {
            self.go(e, St::Ready, out);
        }
    }
}

fn step_again(b: &Build, m: &Machine, p: Phase) -> f64 {
    let c = m.ctx(b);
    b.gun().steps.iter().find(|s| s.phase == p && s.when.test(&c)).map_or(0.0, |s| s.ms)
}

#[cfg(test)]
mod tests {
    use crate::data::named;
    use crate::stack::{change, fresh};
    use super::*;

    fn run(m: &mut Machine, b: &Build, t: &mut f64, ms: f64, spare: u32) -> Vec<Ev> {
        let mut out = Vec::new();
        let end = *t + ms;
        while *t < end {
            *t += 5.0;
            m.update(&Env { now: *t, b, spare, held: true, sprinting: false, running: false, hide_ms: 400.0 }, &mut out);
        }
        out
    }

    #[test]
    fn shooting() {
        crate::testkit::install();
        let id = named("ak47").unwrap().id;
        let mut s = modapi::Stack::new(id, 1);
        change(&mut s, |b| {
            b.mode = "AUTOMATIC".into();
        });
        let b = crate::stack::build(&s);
        assert_eq!(b.mode().unwrap().fire, Fire::Auto);
        let (mut m, mut t) = (Machine::new(0.0), 0.0);
        let env = |t: f64| Env { now: t, b: &b, spare: 100, held: true, sprinting: false, running: false, hide_ms: 400.0 };
        let mut out = Vec::new();
        // 空枪打不响；先换弹
        assert!(!m.fire(&env(t), &mut out));
        m.trigger = false;
        assert!(m.reload(&env(t), &mut out));
        out.extend(run(&mut m, &b, &mut t, 1000.0, 100));
        assert_eq!(m.st, St::Load);
        assert!(out.contains(&Ev::Load(30)));
        run(&mut m, &b, &mut t, 2000.0, 100);
        assert_eq!((m.st, m.ammo), (St::Idle, 30));
        // 600 发/分：一秒约 10 发
        assert!(m.fire(&env(t), &mut out));
        let n = run(&mut m, &b, &mut t, 1000.0, 100).iter().filter(|e| **e == Ev::Fire).count();
        assert!((8..=10).contains(&n), "{n}");
        // 打的时候不能收枪，松开后能
        assert!(!m.stow(&env(t), &mut out));
        m.trigger = false;
        run(&mut m, &b, &mut t, 200.0, 100);
        assert!(m.stow(&env(t), &mut out));
        run(&mut m, &b, &mut t, 450.0, 100);
        assert_eq!(m.st, St::Hidden);
        // 一发一发装的：霰弹枪
        let g = fresh(named("m870").map_or(id, |d| d.id));
        if g.gun().per_round < 100 {
            let mut m = Machine::new(t);
            let mut out = Vec::new();
            m.reload(&Env { now: t, b: &g, spare: 3, held: true, sprinting: false, running: false, hide_ms: 0.0 }, &mut out);
            out.extend(run(&mut m, &g, &mut t, 15_000.0, 3));
            assert_eq!(out.iter().filter(|e| matches!(e, Ev::Load(_))).count() as u32, 3u32.div_ceil(g.gun().per_round));
            assert_eq!(m.ammo, 3);
        }
    }
}
