//! 烟花火箭（FireworkRocketEntity）：自己往上窜，连在滑翔的人身上时推着人走（推力在 Player::glide 里），到点炸开。

use crate::collide::raycast;
use crate::item::{FireworkRef, Stack};
use crate::level::{Event, Kind, kind};
use crate::place::Edits;
use glam::{DVec3, IVec3};

#[derive(Clone, Debug, PartialEq)]
pub struct Rocket {
    pub pos: DVec3,
    pub old: DVec3,
    pub vel: DVec3,
    pub firework: FireworkRef,
    pub life: u32,
    pub lifetime: u32,
    /// 连在哪个玩家身上（实体编号，0 = 没连着）。
    pub rider: u32,
    /// 发射器斜着打出来的：直着飞。
    pub angled: bool,
}

impl crate::level::Level {
    /// `rider` = 连在哪个玩家身上（实体编号，0 = 不连）。
    pub fn launch(&mut self, pos: DVec3, vel: Option<DVec3>, s: &Stack, rider: u32) {
        let mut g = |k: f64| (self.float() as f64 - self.float() as f64) * k;
        let up = DVec3::new(g(0.0023 * 6.0), 0.05, g(0.0023 * 6.0));
        let lifetime = 10 * (1 + s.firework().flight as u32) + self.int(6) as u32 + self.int(7) as u32;
        self.rockets.push(Rocket { pos, old: pos, vel: vel.unwrap_or(up), firework: s.firework_ref().clone(), life: 0, lifetime, rider, angled: vel.is_some() });
    }
}

impl Edits<'_> {
    pub(crate) fn tick_rockets(&mut self) {
        let mut list = std::mem::take(&mut self.lv.rockets);
        list.retain_mut(|r| self.fly(r));
        list.append(&mut self.lv.rockets);
        self.lv.rockets = list;
    }

    fn fly(&mut self, r: &mut Rocket) -> bool {
        let stars = !r.firework.get().bursts.is_empty();
        r.old = r.pos;
        if r.life == 0 {
            self.lv.events.push(Event::Sound { pos: r.pos, name: "entity.firework_rocket.launch".into(), volume: 3.0, pitch: 1.0 });
        }
        let mut hit = false;
        if r.rider != 0 {
            // 切到旁观、退出就没有了
            let Some(b) = self.lv.bodies.iter().find(|b| b.id == r.rider) else { return false };
            let to = b.bbox.center().with_y(b.bbox.min.y + 0.3);
            (r.vel, r.pos) = (to - r.pos, to);
            if r.life == 0 {
                (r.old, r.vel) = (r.pos, DVec3::ZERO);
            }
        } else {
            let c = r.pos.floor().as_ivec3();
            if !self.loaded_at(c) {
                return true;
            }
            if !r.angled {
                r.vel = DVec3::new(r.vel.x * 1.15, r.vel.y + 0.04, r.vel.z * 1.15);
            }
            let to = r.pos + r.vel;
            let wall = raycast(self, r.pos, to);
            if let Some(p) = self.lv.border.bounds().clip(r.pos, wall.unwrap_or(to)).or(wall) {
                r.pos = p - r.vel.normalize_or_zero() * 0.05;
                hit = stars; // 没有星的撞墙就停着，到点消失
                r.vel = DVec3::ZERO;
            } else {
                r.pos = to;
            }
            let (a, b) = (r.old, r.pos);
            hit |= r.life > 1 && self.lv.bodies.iter().any(|x| x.living && x.bbox.inflate(DVec3::splat(0.3)).intersects_segment(a, b));
        }
        let vel = DVec3::new(0.0, -r.vel.y * 0.5, 0.0);
        self.lv.events.push(Event::Trail { pos: r.pos, vel });
        r.life += 1;
        if r.life <= r.lifetime && !hit {
            return true;
        }
        self.lv.events.push(Event::Firework { pos: r.pos, vel: r.vel, firework: r.firework.clone() });
        if !stars {
            return false;
        }
        // dealExplosionDamage：5 格以内、看得见的
        let power = 5.0 + r.firework.get().bursts.len() as f32 * 2.0;
        let (at, n) = (r.pos, self.lv.bodies.len());
        for body in 0..n {
            let b = self.lv.bodies[body];
            let d = (b.bbox.center().with_y(b.bbox.min.y)).distance(at);
            let own = r.rider != 0 && b.id == r.rider;
            if !b.living || d > 5.0 {
                continue;
            }
            let seen = own || [0.0, 0.5].iter().any(|k| {
                let to = b.bbox.center().with_y(b.bbox.min.y + (b.bbox.max.y - b.bbox.min.y) * k + 0.05);
                raycast(self, at, to).is_none()
            });
            if seen {
                let damage = if own { power } else { power * ((5.0 - d) / 5.0).sqrt() as f32 };
                self.lv.events.push(Event::Burst { body, damage, at });
            }
        }
        false
    }

    /// 发射器射烟花。
    pub(crate) fn shoot_rocket(&mut self, p: IVec3, f: usize, s: &Stack) {
        let v = crate::place::vec(f).as_dvec3();
        debug_assert!(kind(self.get(p)) == Kind::Dispenser);
        self.lv.launch(p.as_dvec3() + 0.5 + v * 0.7, Some(v * 0.5), s, 0);
    }
}
