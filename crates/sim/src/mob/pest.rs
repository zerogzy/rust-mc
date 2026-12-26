//! 农夫琐事2 来捣乱的：老鼠翻箱子、啃庄稼；麻雀啄熟麦子；狐狸踩蛋。还有赶麻雀的稻草人。

use super::farm::{Nibble, beside, foot, nearest};
use super::{Act, Env, Event, Kind, Land, Mob, Mobs, flag, is_player, path};
use crate::collide::Blocks;
use crate::farm;
use crate::level::{self, View};
use crate::place::{base, num, with};
use glam::{DVec3, IVec3};
use world::AIR;
use world::blocks::reg;

/// 稻草人管多远。
const SCARE: f64 = 64.0;

impl Mobs {
    /// 最近的 kinds 里的一只（range 格内）在哪。
    fn closest(&self, m: &Mob, kinds: &[(Kind, f64)]) -> Option<DVec3> {
        let range = kinds.iter().fold(0.0, |a: f64, k| a.max(k.1));
        let (list, mut best) = (&self.list, (f64::MAX, None));
        self.grid.near(m.pos, range, |j| {
            let o = &list[j];
            let d = o.pos.distance_squared(m.pos);
            if o.alive() && d < best.0 && kinds.iter().any(|k| k.0 == o.kind && d < k.1 * k.1) {
                best = (d, Some(o.pos));
            }
        });
        best.1
    }

    pub(super) fn rat(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, step: u16, d2: f64) {
        // 躲猫、躲人
        let rival = self.rival(m);
        let foe = rival.as_ref().unwrap_or(env);
        let mut from = (foe.prey && foe.pos.distance_squared(m.pos) < 64.0).then_some((foe.pos, 1.55));
        if from.is_none() && (self.tick + m.id as u64) % 4 < step as u64 {
            from = self.closest(m, &[(Kind::Cat, 6.0)]).map(|p| (p, 1.5));
        }
        if m.scare > 0 || from.is_some() {
            self.quit(m);
            m.act = Act::Flee;
            if m.goal.is_none() {
                let pace = from.map_or(1.5, |f| f.1);
                self.wander(w, m, 12, pace, from.map(|f| f.0));
                m.set(flag::RUN, true);
            }
            return;
        }
        if m.act == Act::Flee && m.goal.is_none() {
            m.act = Act::Idle;
        }
        if m.care.spot.is_none() {
            match self.nibble(w, m, step, &farm::rat_food, (20, 20), 1.25, 1.2) {
                Nibble::None => {}
                _ => return,
            }
        }
        if self.forage_rat(w, m, step) {
            return;
        }
        if m.goal.is_none() && (m.wet || self.n(120) < step as u32) {
            m.act = Act::Stroll;
            self.wander(w, m, 10, 1.0, None);
        }
        self.gaze(env, m, step, d2);
    }

    /// 放下手头的事；箱子盖合上。
    fn quit(&mut self, m: &mut Mob) {
        if let Some(p) = m.care.spot.take()
            && std::mem::take(&mut m.care.back)
        {
            self.out.events.push(Event::Lid { pos: p, open: false });
        }
    }

    fn forage_rat(&mut self, w: &Land<impl View>, m: &mut Mob, step: u16) -> bool {
        // 规则 `mob_griefing` 关着：不偷、不啃
        if !self.world.griefing {
            return false;
        }
        m.care.seek = m.care.seek.saturating_sub(step);
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        let store = |id| matches!(level::kind(id), level::Kind::Chest | level::Kind::TrappedChest | level::Kind::Barrel);
        let crop = |p: IVec3| {
            let id = get(p);
            id != AIR
                && match reg().block(id).name {
                    "carrots" | "potatoes" => num(id, "age") >= 7,
                    "beetroots" => num(id, "age") >= 3,
                    "hay_block" | "melon" | "pumpkin" => true,
                    _ => false,
                }
        };
        let good = |s: &Self, p: IVec3| crop(p) || store(get(p)) && s.stores.contains(&p) && reg().collision(get(p + IVec3::Y)).is_empty();
        let Some(p) = m.care.spot else {
            if m.care.seek > 0 || !self.scan() {
                return false;
            }
            let found = nearest(m.cell(), 12, -2..=2, &|p| good(self, p));
            m.care.seek = if found.is_some() { 20 } else { 100 };
            (m.care.spot, m.care.way, m.care.back) = (found, 0, false);
            m.care.chew = self.between(150, 450) as u16;
            return false;
        };
        if !good(self, p) || m.care.way > 400 {
            self.quit(m);
            m.care.seek = 100;
            return false;
        }
        m.act = Act::Follow;
        let chest = store(get(p));
        let at = p.as_dvec3() + DVec3::new(0.5, if chest { 1.0 } else { 0.5 }, 0.5);
        if m.pos.distance_squared(at) > 1.5 {
            m.care.way += step;
            let to = if path::stands(w, m.kind, p) {
                Some(p)
            } else if chest {
                Some(p + IVec3::Y).filter(|q| path::stands(w, m.kind, *q))
            } else {
                beside(w, m.kind, m.pos, p, true)
            };
            match to {
                Some(q) => self.go(w, m, foot(q), 1.15, true),
                None => m.care.way = 999,
            }
            return true;
        }
        m.stop();
        let (yaw, pitch) = super::brain::facing(p.as_dvec3() + 0.5 - m.pos);
        self.face(m, yaw, pitch, step);
        if !m.care.back && chest && level::kind(get(p)) != level::Kind::Barrel {
            m.care.back = true;
            self.out.events.push(Event::Lid { pos: p, open: true });
        }
        m.care.chew = m.care.chew.saturating_sub(step);
        if m.care.chew == 0 {
            if chest {
                self.out.pilfer.push(p);
                self.stores.retain(|s| *s != p);
            } else {
                self.out.events.push(Event::Broke { pos: p, id: get(p) });
                self.out.blocks.push((p.to_array(), AIR));
            }
            let pitch = 0.9 + self.f() * 0.2;
            self.out.cry(m.pos, "entity.generic.eat", 0.8, pitch);
            self.quit(m);
            m.care.seek = 6000;
        }
        true
    }

    pub(super) fn sparrow(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, step: u16, d2: f64) {
        // 在天上：飞到了就落下来
        if m.has(flag::FLY) {
            if m.goal.is_none() {
                match m.care.perch.take() {
                    Some(p) => (m.goal, m.pace) = (Some(p), 1.3),
                    None => self.land(w, m),
                }
            }
            return;
        }
        // 稻草人、猫、狐狸
        let beat = (self.tick + m.id as u64) % 20 < step as u64;
        let crow = beat.then(|| {
            let near = self.scarers.iter().filter(|p| (**p - m.pos).abs().max_element() < SCARE);
            near.min_by(|a, b| a.distance_squared(m.pos).total_cmp(&b.distance_squared(m.pos))).copied()
        });
        if let Some(p) = crow.flatten() {
            return self.take_off(w, m, Some(p), 16.0, 1.4);
        }
        let foe = if m.scare > 0 { Some(if env.seen { env.pos } else { m.pos + m.vel }) } else { None };
        let foe = foe.or_else(|| if (self.tick + m.id as u64) % 4 < step as u64 { self.closest(m, &[(Kind::Cat, 7.0), (Kind::Fox, 9.0)]) } else { None });
        if let Some(p) = foe {
            m.scare = 0;
            return self.take_off(w, m, Some(p), 12.0, 2.2);
        }
        if self.peck_crop(w, env, m, step) {
            return;
        }
        if m.act == Act::Follow {
            m.act = Act::Idle;
        }
        if m.goal.is_none() {
            if m.wet || self.n(600) < step as u32 {
                return self.take_off(w, m, None, 10.0, 1.15);
            }
            if self.n(120) < step as u32 {
                m.act = Act::Stroll;
                self.wander(w, m, 6, 0.8, None);
            }
        }
        self.gaze(env, m, step, d2);
    }

    /// 飞起来：先到半空，再落到那边的地上。from = 要躲开的。
    fn take_off(&mut self, w: &Land<impl View>, m: &mut Mob, from: Option<DVec3>, range: f64, pace: f32) {
        self.unpeck(m);
        for _ in 0..6 {
            let a = match from {
                Some(p) => (m.pos.z - p.z).atan2(m.pos.x - p.x) + (self.f() as f64 - 0.5) * 1.6,
                None => self.f() as f64 * std::f64::consts::TAU,
            };
            let d = range * (0.6 + self.f() as f64 * 0.4);
            let to = m.pos + DVec3::new(a.cos(), 0.0, a.sin()) * d;
            if self.fly_to(w, m, to, pace) {
                return;
            }
        }
    }

    fn fly_to(&mut self, w: &Land<impl View>, m: &mut Mob, to: DVec3, pace: f32) -> bool {
        let (x, z) = (to.x.floor() as i32, to.z.floor() as i32);
        if !w.column_loaded(x, z) {
            return false;
        }
        let y = m.pos.y.floor() as i32;
        let Some(land) = (-10..=8).rev().map(|k| IVec3::new(x, y + k, z)).find(|p| path::stands(w, m.kind, *p)) else { return false };
        let up = (m.pos.distance(to) * 0.3).clamp(1.5, 4.5);
        let mid = (m.pos + foot(land)) * 0.5;
        let mid = mid.with_y(m.pos.y.max(land.y as f64) + up);
        let eye = m.pos + DVec3::Y * 0.4;
        if crate::collide::raycast(w, eye, mid).is_some() || crate::collide::raycast(w, mid, foot(land) + DVec3::Y * 0.3).is_some() {
            return false;
        }
        m.path.clear();
        (m.goal, m.pace) = (Some(mid), pace.clamp(0.9, 2.4));
        m.care.perch = Some(foot(land) + DVec3::Y * 0.05);
        m.vel.y = m.vel.y.max(0.25);
        m.set(flag::FLY, true);
        true
    }

    /// 没有要去的地方了：脚下不远就站住，高就往下飞。
    fn land(&mut self, w: &Land<impl View>, m: &mut Mob) {
        let c = m.cell();
        match (0..12).find(|k| !reg().collision(w.block(c.x, c.y - 1 - k, c.z)).is_empty()) {
            Some(k) if k > 1 => (m.goal, m.pace) = (Some(foot(c - IVec3::Y * k)), 1.0),
            Some(_) => m.set(flag::FLY, false),
            None => {
                let a = self.f() as f64 * std::f64::consts::TAU;
                (m.goal, m.pace) = (Some(m.pos + DVec3::new(a.cos() * 8.0, -3.0, a.sin() * 8.0)), 1.15);
            }
        }
    }

    fn unpeck(&mut self, m: &mut Mob) {
        (m.care.spot, m.peck) = (None, 0);
    }

    /// 啄熟了的小麦：掉一段，偶尔变成别的苗。
    fn peck_crop(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, step: u16) -> bool {
        if !self.world.griefing {
            return false;
        }
        m.care.seek = m.care.seek.saturating_sub(step);
        let ripe = |p: IVec3| {
            let id = w.block(p.x, p.y, p.z);
            id != AIR && reg().block(id).name == "wheat" && num(id, "age") >= 7 && level::kind(w.block(p.x, p.y - 1, p.z)) == level::Kind::Farmland
        };
        if env.night() {
            self.unpeck(m);
            return false;
        }
        let Some(p) = m.care.spot else {
            if m.care.seek > 0 || !self.scan() {
                return false;
            }
            m.care.spot = nearest(m.cell(), 12, -4..=2, &ripe);
            m.care.seek = if m.care.spot.is_some() { 100 } else { 40 };
            (m.care.way, m.care.chew) = (0, self.between(20, 60) as u16);
            return false;
        };
        if !ripe(p) || m.care.way >= 200 {
            self.unpeck(m);
            return false;
        }
        m.act = Act::Follow;
        m.care.way += step;
        let at = p.as_dvec3() + 0.5;
        if !m.on_ground || m.pos.distance_squared(at) > 2.25 {
            if m.on_ground && m.pos.distance_squared(at) > 16.0 {
                let keep = (m.care.spot, m.care.way);
                if self.fly_to(w, m, foot(p), 1.2) {
                    (m.care.spot, m.care.way) = keep;
                    return true;
                }
            }
            self.go(w, m, foot(p), 1.2, true);
            return true;
        }
        m.stop();
        let (yaw, pitch) = super::brain::facing(at - m.pos - DVec3::Y * 0.4);
        self.face(m, yaw, pitch, step);
        if m.peck == 0 {
            m.peck = 60;
        }
        m.care.chew = m.care.chew.saturating_sub(step);
        if m.care.chew > 0 {
            return true;
        }
        if self.f() < 0.05 {
            let stem = base(if self.n(2) == 0 { "pumpkin_stem" } else { "melon_stem" });
            self.out.blocks.push((p.to_array(), stem));
            self.out.events.push(Event::Puff { kind: "happy", pos: p.as_dvec3() + DVec3::new(0.5, 0.7, 0.5), spread: DVec3::new(0.25, 0.2, 0.25), count: 7 });
            self.out.cry(at, "block.note_block.chime", 0.5, 1.6);
        } else {
            let id = w.block(p.x, p.y, p.z);
            self.out.blocks.push((p.to_array(), with(id, "age", &(num(id, "age") - 1).to_string())));
        }
        self.out.events.push(Event::Tip { key: "farm.msg.first_sparrow_damage", pos: Some((p, 64.0)) });
        self.out.cry(m.pos, "entity.generic.eat", 0.6, 1.3);
        self.unpeck(m);
        m.care.seek = 100;
        true
    }

    /// 狐狸找地上的蛋踩。
    pub(super) fn raid_eggs(&mut self, w: &Land<impl View>, m: &mut Mob, step: u16) -> bool {
        if !self.world.griefing {
            return false;
        }
        let egg = |p: IVec3| level::kind(w.block(p.x, p.y, p.z)) == level::Kind::LaidEgg;
        let Some(p) = m.care.spot else {
            if (self.tick + m.id as u64) % 40 < step as u64 && self.scan() {
                m.care.spot = nearest(m.cell(), 8, -3..=3, &egg);
                m.care.way = 0;
            }
            return false;
        };
        m.care.way += step;
        if !egg(p) || m.care.way > 200 {
            m.care.spot = None;
            return false;
        }
        m.act = Act::Follow;
        if m.pos.distance_squared(foot(p)) > 2.25 {
            self.go(w, m, foot(p), 1.2, true);
        } else {
            self.out.crush.push(p);
            m.care.spot = None;
            m.stop();
        }
        true
    }

    /// 打稻草人：半秒内连打两下才散架（ArmorStand）。hard = 一下就散。
    pub fn hit_crow(&mut self, i: usize, by: u32, hard: bool, drop: bool) {
        let now = self.tick;
        let m = &mut self.list[i];
        if !hard && is_player(by) && (m.struck == 0 || now.saturating_sub(m.struck) > 5) {
            m.struck = now.max(1);
            let p = m.pos;
            return self.out.cry(p, "entity.armor_stand.hit", 0.3, 1.0);
        }
        (m.death, m.health) = (20, 0.0);
        let p = m.pos;
        self.out.cry(p, "entity.armor_stand.break", 1.0, 1.0);
        if let Some(id) = reg().item("hay_block") {
            self.out.events.push(Event::Bits { id, pos: p + DVec3::Y * 1.3, count: 10 });
        }
        if drop {
            self.out.drop(p + DVec3::Y, "scarecrow", 1);
        }
    }

    /// 老鼠只出在人家附近：箱子、木桶旁边的草地上。
    pub(super) fn infest(&mut self, v: &impl View) {
        if !self.world.spawn || self.tick % 1200 != 600 || self.homes.is_empty() || self.n(2) == 0 {
            return;
        }
        if self.list.iter().filter(|m| m.kind == Kind::Rat && m.alive()).count() >= 4 {
            return;
        }
        let k = self.n(self.homes.len() as u32) as usize;
        let h = self.homes[k];
        for _ in 0..1 + self.n(2) {
            let p = h + IVec3::new(self.n(17) as i32 - 8, 0, self.n(17) as i32 - 8);
            if !v.loaded(p.x >> 4, p.z >> 4) {
                continue;
            }
            let grass = |q: IVec3| reg().block(v.block(q - IVec3::Y)).name == "grass_block" && reg().collision(v.block(q)).is_empty() && reg().state(v.block(q)).fluid == 0;
            let spot = (-3..=3).map(|k| p + IVec3::Y * k).find(|q| grass(*q));
            if let Some(q) = spot.filter(|q| self.reach2(foot(*q)) > 256.0) {
                self.spawn(Kind::Rat, foot(q), false, false);
            }
        }
    }
}
