//! 拴绳（Leashable）：绳子一头在动物身上，另一头在人手里、栅栏上或别的动物身上。
//! 绳结不是单独的东西：哪根栅栏上拴着动物，哪根就有结。

use super::{Act, Env, Kind, Land, Mob, Mobs, PLAYER, Used, flag};
use crate::collide::{Aabb, Blocks};
use crate::level::View;
use glam::{DVec3, IVec3};
use world::blocks::reg;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tie {
    /// 哪个玩家手里（实体编号）。
    Hand(u32),
    /// 哪根栅栏。
    Post(IVec3),
    /// 哪只动物。
    Mob(u32),
}

#[allow(non_upper_case_globals)]
impl Tie {
    /// 0 号玩家手里。
    pub const Player: Self = Self::Hand(PLAYER);
}

/// 绷紧、绷断的长度。
const TIGHT: f64 = 6.0;
const SNAP: f64 = 12.0;
/// 一次能把多远以内牵着的动物拴过去。
const NEAR: f64 = 7.0;

/// 绳结在栅栏上的位置。
pub fn knot(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.375, 0.5)
}

pub fn knot_box(p: IVec3) -> Aabb {
    Aabb::at_feet(knot(p), 0.375, 0.5)
}

impl Mob {
    /// 绳子系在身上哪（相对脚底，身体朝向 yaw）。
    pub fn collar(&self, yaw: f32) -> DVec3 {
        let (h, w) = (self.height(), self.width());
        let own = super::types::get(self.kind).and_then(|t| t.builder.class.leash_height);
        let (y, z) = match own {
            Some(of_eye) => (self.eye_height() * of_eye, w * 0.4),
            None if self.kind == Kind::Bee => (h * 0.5, w * 0.2),
            None => (h * 0.85, w * 0.4),
        };
        let a = yaw.to_radians() as f64;
        DVec3::new(-a.sin() * z, y, a.cos() * z)
    }
}

impl Mobs {
    /// 准星指着的绳结：(哪根栅栏, 多远)。
    pub fn pick_knot(&self, from: DVec3, dir: DVec3, range: f64) -> Option<(IVec3, f64)> {
        let posts = self.list.iter().filter_map(|m| match m.leash {
            Some(Tie::Post(p)) if m.alive() && knot(p).distance_squared(from) < (range + 2.0) * (range + 2.0) => Some(p),
            _ => None,
        });
        posts.filter_map(|p| Some((p, knot_box(p).ray(from, from + dir * range)? * range))).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// 把 who 牵着的都换成拴在 to 上（离 at 近的才行）。
    fn pass(&mut self, who: u32, at: DVec3, to: Tie, skip: u32) -> bool {
        let mut any = false;
        for m in &mut self.list {
            if m.leash == Some(Tie::Hand(who)) && m.alive() && m.id != skip && (m.pos - at).abs().max_element() < NEAR {
                m.leash = Some(to);
                any = true;
            }
        }
        any
    }

    /// 玩家 who 右键栅栏：他牵着的拴上去。
    pub fn tie(&mut self, p: IVec3, who: u32) -> bool {
        let any = self.pass(who, knot(p), Tie::Post(p), 0);
        if any {
            self.out.cry(knot(p), "item.lead.tied", 1.0, 1.0);
        }
        any
    }

    /// 玩家 who 右键绳结：他牵着的拴上去；没牵着就把拴在这的解下来牵走。
    pub fn use_knot(&mut self, p: IVec3, who: u32, sneaking: bool) -> bool {
        if self.tie(p, who) {
            return true;
        }
        if sneaking {
            return false;
        }
        for m in self.list.iter_mut().filter(|m| m.leash == Some(Tie::Post(p))) {
            m.leash = Some(Tie::Hand(who));
        }
        self.out.cry(knot(p), "item.lead.tied", 1.0, 1.0);
        true
    }

    /// 打掉绳结、剪断：拴在 to 上的全松开。
    pub fn cut(&mut self, to: Tie, drop: bool) -> bool {
        let list: Vec<usize> = (0..self.list.len()).filter(|&i| self.list[i].leash == Some(to)).collect();
        for &i in &list {
            self.untie(i, drop, "item.lead.untied");
        }
        !list.is_empty()
    }

    fn untie(&mut self, i: usize, drop: bool, sound: &'static str) {
        let m = &mut self.list[i];
        m.leash = None;
        let p = m.pos + DVec3::Y * 0.3;
        self.out.cry(p, sound, 1.0, 1.0);
        if drop {
            self.out.drop(p, "lead", 1);
        }
    }

    /// 右键点动物时和绳子有关的那部分（Entity.interact）。
    pub(super) fn touch_leash(&mut self, i: usize, h: &str, env: &Env) -> Used {
        let m = &self.list[i];
        let (id, pos, leash) = (m.id, m.pos, m.leash);
        if env.sneaking && !m.baby() && self.pass(env.who, pos, Tie::Mob(id), id) {
            self.out.cry(pos, "item.lead.tied", 1.0, 1.0);
            return Used::Done;
        }
        if h == "shears" {
            let mut any = self.cut(Tie::Mob(id), true);
            if leash.is_some() {
                self.untie(i, true, "item.shears.snip");
                any = true;
            }
            if any {
                return Used::Wear;
            }
        }
        if leash == Some(Tie::Hand(env.who)) {
            // 牵着也能喂
            if self.list[i].kind.spec().food.contains(&h) {
                return Used::Pass;
            }
            self.untie(i, env.prey, "item.lead.untied");
            return Used::Done;
        }
        // 别人牵着的抢不过来
        let ties = super::types::get(self.list[i].kind).is_none_or(|t| t.builder.class.can_be_leashed);
        if h == "lead" && ties && self.list[i].target == 0 && !matches!(leash, Some(Tie::Hand(_))) {
            if leash.is_some() {
                self.untie(i, true, "item.lead.untied");
            }
            let m = &mut self.list[i];
            m.leash = Some(Tie::Hand(env.who));
            m.set(flag::KEEP, true);
            self.out.cry(pos, "item.lead.tied", 1.0, 1.0);
            return Used::Spend;
        }
        Used::Pass
    }

    /// 每刻：太远绷断、绷紧了拽过来、近的跟着走（m 正拿在手里）。
    pub(super) fn pull(&mut self, w: &Land<impl View>, m: &mut Mob) {
        let Some(tie) = m.leash else { return };
        if !m.alive() {
            return;
        }
        let hold = match tie {
            Tie::Hand(who) => self.player(who).filter(|p| p.seen).map(|p| p.pos + DVec3::Y),
            Tie::Post(p) => reg().tag(w.block(p.x, p.y, p.z), "fences").then(|| knot(p) + DVec3::Y * 0.2),
            Tie::Mob(id) => self.get(id).filter(|o| o.alive()).map(|o| o.pos + DVec3::Y * o.height() * 0.5),
        };
        let mid = m.pos + DVec3::Y * m.height() * 0.5;
        let Some(d) = hold.map(|h| h - mid).filter(|d| d.length() <= SNAP) else {
            m.leash = None;
            self.out.cry(m.pos, "item.lead.break", 1.0, 1.0);
            self.out.drop(m.pos + DVec3::Y * 0.3, "lead", 1);
            return;
        };
        let far = d.length();
        if far > TIGHT {
            let n = d / far;
            let k = if m.vel.dot(n) > 0.0 { 0.3 } else { 1.0 };
            m.vel += n * (far - TIGHT) * k * 0.3 * DVec3::new(0.8, 0.5, 0.8);
            m.fall *= 0.5;
            if d.y > 2.0 {
                m.on_ground = false;
            }
        }
        // 牵着的跟着走，留两格；拴着的走远了自己回来
        if !matches!(tie, Tie::Hand(_)) && far < 5.0 || m.parked() || m.act == Act::Flee || m.act == Act::Fight || m.ride.is_some() {
            return;
        }
        let flat = d.with_y(0.0).length();
        if flat > 3.0 && ((self.tick + m.id as u64) % 5 == 0 || m.goal.is_none()) {
            m.act = Act::Follow;
            let to = m.pos + d.with_y(0.0) * (1.0 - 2.0 / flat);
            if m.kind == Kind::Bee {
                (m.goal, m.pace) = (Some(to + DVec3::Y * d.y.max(0.0)), 1.2);
            } else {
                self.go(w, m, DVec3::new(to.x, m.pos.y + d.y.clamp(-3.0, 3.0), to.z), 1.2, true);
            }
        }
    }
}
