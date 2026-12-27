//! 第一人称走、跑、跳时枪的动作（FirstPersonWalkingAnimationHandler 的状态机）。

use crate::geo::{Controller, State};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum At {
    None,
    Air,
    AirSprint,
    Stand,
    Walk,
    Back,
    Left,
    Right,
    Aim,
    Prepare,
    Run,
    Complete,
}

impl At {
    pub fn clip(self) -> &'static str {
        match self {
            At::None | At::Stand => "animation.model.standing",
            At::Air => "animation.model.off_ground",
            At::AirSprint => "animation.model.off_ground_sprinting",
            At::Walk => "animation.model.walking",
            At::Back => "animation.model.walking_backwards",
            At::Left => "animation.model.walking_left",
            At::Right => "animation.model.walking_right",
            At::Aim => "animation.model.walking_aiming",
            At::Prepare => "animation.model.runningstart",
            At::Run => "animation.model.running",
            At::Complete => "animation.model.runningend",
        }
    }
}

/// 这一帧脚下的情况。
#[derive(Clone, Copy, Default, Debug)]
pub struct Foot {
    pub first: bool,
    pub ground: bool,
    /// 想跑。
    pub sprint: bool,
    pub moving: bool,
    /// 蹲着、趴着。
    pub slow: bool,
    pub fwd: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub aiming: bool,
    pub reloading: bool,
    pub firing: bool,
    pub drawing: bool,
    /// 动作放多快（在水里、蹲着慢）。
    pub speed: f64,
}

pub struct Walk {
    pub at: At,
    since: f64,
}

/// 现在放的那段叫什么（去掉双持后缀）；停了就是空。
fn playing(c: &Controller) -> &str {
    if c.state == State::Stopped {
        return "";
    }
    let n = c.raw().first().map_or("", |s| &*s.name);
    n.strip_suffix("_dwleft").or_else(|| n.strip_suffix("_dwright")).unwrap_or(n)
}

/// 正在放跑步动作的开头：这时开不了枪。
pub fn rushing(c: &Controller) -> bool {
    [At::Prepare, At::Run, At::Complete].iter().any(|a| a.clip() == playing(c)) && (0.0..0.25).contains(&c.progress())
}

impl Walk {
    pub fn new(now: f64) -> Self {
        Self { at: At::None, since: now }
    }

    fn next(&self, f: &Foot, now: f64, c: &Controller) -> Option<At> {
        use At::*;
        let s = self.at;
        let done = |a: At| playing(c) != a.clip();
        let (ended, calm) = (done(Complete), !f.sprint || f.slow);
        let go = |from: &[At], ok: bool, to: At| (ok && from.contains(&s)).then_some(to);
        if s == None {
            return (f.first && !f.drawing && now - self.since > 100.0).then_some(Stand);
        }
        if !f.first && s != Aim {
            return Some(None);
        }
        let side = f.moving && f.ground && calm && !f.aiming;
        let end = f.moving && calm && !f.aiming && ended;
        go(&[Stand, Walk, Back, Left, Right], !f.ground && !f.sprint, Air)
            .or(go(&[Complete], end && !f.ground && f.fwd, Air))
            .or(go(&[Run], !f.reloading && !f.ground && f.sprint, AirSprint))
            .or(go(&[Prepare], !f.reloading && f.sprint && !f.ground && !f.slow && done(Prepare), AirSprint))
            .or(go(&[Stand, Walk, Back, Left, Right], f.moving && f.ground && !f.sprint && f.aiming, Aim))
            .or(go(&[Complete], f.moving && f.ground && !f.sprint && f.aiming && ended, Aim))
            .or(go(&[Air, Stand, Aim, Back, Left, Right], f.moving && f.ground && !f.sprint && f.fwd && !f.aiming, Walk))
            .or(go(&[Complete], end && f.ground && f.fwd, Walk))
            .or(go(&[Air, Stand, Walk, Aim, Left, Right], side && f.back, Back))
            .or(go(&[Complete], end && f.back, Back))
            .or(go(&[Air, Stand, Walk, Aim, Back, Right], side && f.left, Left))
            .or(go(&[Complete], end && f.ground && f.left, Left))
            .or(go(&[Air, Stand, Walk, Aim, Back, Left], side && !f.sprint && f.right, Right))
            .or(go(&[Complete], end && f.ground && f.right, Right))
            .or(go(&[Air, Walk, Aim, Back, Left, Right], f.ground && !f.sprint && !f.moving, Stand))
            .or(go(&[Complete], f.ground && !f.sprint && !f.moving && ended, Stand))
            .or(go(&[Air, Stand, Walk, Aim, Back, Left, Right, Complete], !f.reloading && f.sprint && !f.slow && !f.firing, Prepare))
            .or(go(&[AirSprint], !f.reloading && f.ground, Run))
            .or(go(&[Prepare], !f.reloading && f.sprint && f.ground && !f.slow && done(Prepare), Run))
            .or(go(&[Prepare, Run, AirSprint], calm, Complete))
    }

    /// 走到该在的状态；返回 true = 换过动作了。
    pub fn update(&mut self, f: &Foot, now: f64, c: &Controller) -> bool {
        let old = self.at;
        for _ in 0..12 {
            match self.next(f, now, c) {
                Some(n) => self.at = n,
                None => break,
            }
        }
        self.at != old
    }
}
