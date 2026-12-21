//! 厨房：灶台、冰柜、微波炉、回收箱、烤面包机、平底锅、烤架、砧板。

use super::{CENTER, Cook, turn};
use crate::item::{Slot, Stack};
use crate::level::{Event, Kind, kind};
use crate::place::*;
use crate::rules::rules;
use crate::uses::{Did, Hand};
use glam::{DVec3, IVec3};
use world::BlockId;

/// 烤架前九格是木炭，后四格是烤的东西。
pub const COALS: usize = 9;

/// 平底锅、烤架能做的：平底锅自己的配方，再加上营火的。
pub fn pan_recipe(id: BlockId, pan: bool) -> Option<(Stack, u16)> {
    let r = rules();
    pan.then(|| r.bake("fry", id)).flatten().or_else(|| r.campfire(id).map(|(o, t)| (Stack::new(o, 1), t)))
}

/// 烤架上第 i 个位置的中心。
pub fn spot(p: IVec3, i: usize) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.3 + 0.4 * (i % 2) as f64, 1.0, 0.3 + 0.4 * (i / 2) as f64)
}

fn fits(out: Slot, s: Stack) -> bool {
    out.is_none_or(|o| o.same(&s) && o.count + s.count <= o.max())
}

impl Edits<'_> {
    /// 第 i 格用掉一个；剩下的空桶之类留在格子里，放不下就掉出来。
    pub(super) fn use_one(&mut self, p: IVec3, i: usize) {
        let slot = &mut self.entity(p).items[i];
        let Some(s) = *slot else { return };
        let back = rules().remainder(s.id);
        *slot = s.with(s.count - 1);
        if slot.is_none() {
            *slot = back;
        } else if let Some(b) = back {
            self.pop(p + vec(UP), b);
        }
        self.analog_changed(p);
    }

    fn push_out(&mut self, p: IVec3, i: usize, s: Stack) {
        let slot = &mut self.entity(p).items[i];
        *slot = Some(slot.map_or(s, |o| Stack { count: o.count + s.count, ..o }));
        self.analog_changed(p);
    }

    /// 冰柜、微波炉。
    pub(crate) fn tick_processor(&mut self, p: IVec3, id: BlockId) {
        let way = if kind(id) == Kind::Freezer { "freeze" } else { "microwave" };
        let be = self.entity(p);
        let (input, output) = (be.items[0], be.items[1]);
        let h = be.home();
        let recipe = input.and_then(|s| rules().bake(way, s.id));
        let Some((out, need)) = recipe.filter(|r| h.powered && h.enabled && fits(output, r.0)) else {
            (h.time, h.working) = (0, false);
            return;
        };
        (h.working, h.need) = (true, need);
        h.time += 1;
        if h.time >= need {
            h.time = 0;
            self.use_one(p, 0);
            self.push_out(p, 1, out);
        }
    }

    /// 回收箱：每半秒吃掉一个。
    pub(crate) fn tick_recycle(&mut self, p: IVec3) {
        let be = self.entity(p);
        let slot = be.items.iter().position(|s| s.is_some());
        let h = be.home();
        let Some(i) = slot.filter(|_| h.powered && h.enabled) else {
            (h.time, h.working) = (0, false);
            return;
        };
        (h.working, h.need) = (true, 10);
        h.time += 1;
        if h.time >= 10 {
            h.time = 0;
            let s = be.items[i].unwrap();
            be.items[i] = s.with(s.count - 1);
            self.analog_changed(p);
        }
    }

    /// 灶台：上面的锅，里面三格烤箱。
    pub(crate) fn tick_stove(&mut self, p: IVec3, id: BlockId) {
        let lit = on(id, "powered") && self.home(p).enabled;
        if on(id, "lit") != lit {
            self.set(p, withb(id, "lit", lit));
        }
        let pan = p + vec(UP);
        let need = if lit { self.pan_need(pan) } else { None };
        let h = self.home(p);
        h.working = need.is_some();
        h.time = if need.is_some() { h.time + 1 } else { 0 };
        if need.is_some_and(|n| h.time >= n) {
            (h.time, h.working) = (0, false);
            self.pan_done(pan);
        }
        for i in 0..3 {
            let be = self.entity(p);
            let recipe = be.items[i].and_then(|s| rules().bake("oven", s.id));
            let output = be.items[i + 3];
            let c = &mut be.home().cook[i];
            c.total = recipe.map_or(0, |r| r.1);
            let Some((out, need)) = recipe.filter(|r| lit && fits(output, r.0)) else {
                c.time = 0;
                continue;
            };
            c.time += 1;
            if c.time >= need {
                c.time = 0;
                self.use_one(p, i);
                self.push_out(p, i + 3, out);
            }
        }
    }

    /// 锅里的东西一面要煎多久；空的、等着翻面的返回 None。
    fn pan_need(&mut self, p: IVec3) -> Option<u16> {
        if kind(self.get(p)) != Kind::Pan {
            return None;
        }
        let be = self.entity(p);
        let s = be.items[0].filter(|_| !be.home.as_ref().is_some_and(|h| h.turn))?;
        pan_recipe(s.id, true).map(|r| (r.1 / 2).max(1))
    }

    fn pan_done(&mut self, p: IVec3) {
        let be = self.entity(p);
        if !be.home().flipped {
            be.home().turn = true;
            return;
        }
        let Some(s) = be.items[0] else { return };
        let Some((out, _)) = pan_recipe(s.id, true) else { return };
        be.items[0] = Some(out);
        if let Some(b) = rules().remainder(s.id) {
            self.pop(p, b);
        }
    }

    pub(super) fn use_pan(&mut self, p: IVec3, u: &Use, h: &mut Hand) -> Did {
        if u.face == DOWN {
            return Did::Done;
        }
        let at = p.as_dvec3() + DVec3::new(0.5, 0.1, 0.5);
        let spatula = h.held.is_some_and(|s| s.name() == "spatula");
        let pitch = self.soft();
        let be = self.entity(p);
        let food = be.items[0];
        let home = be.home();
        if spatula && home.turn && !home.flipped {
            (home.flipped, home.turn) = (true, false);
            self.lv.events.push(Event::Flip { pos: p, i: 0 });
        } else if let Some(s) = food {
            (home.flipped, home.turn) = (false, false);
            be.items[0] = None;
            self.toss(at, 0.2, s);
        } else if let Some(s) = h.held.filter(|_| !spatula) {
            (home.flipped, home.turn, home.rot) = (false, false, turn(u.yaw));
            be.items[0] = Some(Stack { count: 1, ..s });
            h.spend();
            self.play(p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), "block.frying_pan.place_ingredient", 1.0, 0.85);
        }
        if spatula {
            self.play(at, "item.spatula.scoop", 1.0, pitch);
        }
        Did::Done
    }

    pub(super) fn use_grill(&mut self, p: IVec3, u: &Use, h: &mut Hand) -> Did {
        if u.face != UP {
            return Did::Done;
        }
        let q = (u.point.x - p.x as f64 > 0.5) as usize + (u.point.z - p.z as f64 > 0.5) as usize * 2;
        let at = p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        let pitch = self.soft();
        let be = self.entity(p);
        let coal = be.items[..COALS].iter().position(|s| s.is_none());
        let food = be.items[COALS + q];
        match *h.held {
            Some(s) if s.name() == "spatula" => {
                let c = &mut be.home().cook[q];
                if food.is_some() && c.time == c.total {
                    if c.flipped {
                        self.grill_take(p, q);
                    } else {
                        (c.flipped, c.time) = (true, 0);
                        self.lv.events.push(Event::Flip { pos: p, i: q as u8 });
                    }
                }
                self.play(at, "item.spatula.scoop", 1.0, pitch);
            }
            Some(s) if s.name() == "charcoal" && coal.is_some() => {
                be.items[coal.unwrap()] = Some(Stack { count: 1, ..s });
                h.spend();
                self.lv.sound(p, "block.ancient_debris.hit", 1.0, 1.5);
            }
            Some(s) => {
                if food.is_none()
                    && let Some((_, time)) = pan_recipe(s.id, false)
                {
                    be.items[COALS + q] = Some(Stack { count: 1, ..s });
                    be.home().cook[q] = Cook { time: 0, total: time / 2, flipped: false, rot: turn(u.yaw) };
                    h.spend();
                    self.play(spot(p, q), "block.frying_pan.place_ingredient", 1.0, 0.85);
                }
            }
            None => self.grill_take(p, q),
        }
        Did::Done
    }

    fn grill_take(&mut self, p: IVec3, q: usize) {
        let be = self.entity(p);
        if let Some(s) = be.items[COALS + q].take() {
            be.home().cook[q] = Cook::default();
            self.toss(spot(p, q) + DVec3::Y * 0.1, 0.2, s);
        }
    }

    /// 烤架：有没烤好的就烧炭；烤好一面停下等着翻。
    pub(crate) fn tick_grill(&mut self, p: IVec3) {
        let be = self.entity(p);
        let mut h = be.home.take().unwrap_or_default();
        let raw = |h: &super::Home, be: &crate::level::BlockEntity, i: usize| be.items[COALS + i].is_some() && h.cook[i].time < h.cook[i].total;
        h.working = (0..4).any(|i| raw(&h, be, i));
        if h.working {
            if h.energy == 0
                && let Some(i) = (0..COALS).rev().find(|&i| be.items[i].is_some())
            {
                let c = be.items[i].take().unwrap();
                h.energy = rules().fuel(c.id).max(1) as u32;
            }
            h.working = h.energy > 0;
        }
        if h.working {
            h.energy -= 1;
            for i in 0..4 {
                if !raw(&h, be, i) {
                    continue;
                }
                let c = &mut h.cook[i];
                c.time += 1;
                if c.time == c.total
                    && c.flipped
                    && let Some((out, _)) = be.items[COALS + i].and_then(|s| pan_recipe(s.id, false))
                {
                    be.items[COALS + i] = Some(out);
                }
            }
        }
        be.home = Some(h);
    }

    pub(super) fn use_toaster(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let be = self.entity(p);
        let items = [be.items[0], be.items[1]];
        let (heating, powered) = (on(id, "powered"), be.home().powered);
        let at = p.as_dvec3() + CENTER;
        if u.shift || u.face == ccw(facing_of(id)) {
            if heating || powered && items.iter().any(|s| s.is_some()) {
                self.heat(p, !heating);
            }
        } else if heating {
        } else if let (Some(s), Some(i)) = (*h.held, items.iter().position(|s| s.is_none())) {
            if rules().bake("toast", s.id).is_some() {
                self.entity(p).items[i] = Some(Stack { count: 1, ..s });
                h.spend();
                let pitch = self.soft();
                self.play(at, "block.toaster.insert", 0.5, pitch);
            }
        } else if let Some(i) = items.iter().position(|s| s.is_some()) {
            self.entity(p).items[i] = None;
            self.toss(at, 0.2, items[i].unwrap());
        }
        Did::Done
    }

    /// 按下、弹起烤面包机的拉杆。
    fn heat(&mut self, p: IVec3, to: bool) {
        let id = self.get(p);
        self.home(p).time = 0;
        self.set(p, withb(id, "powered", to));
        let pitch = self.soft();
        self.play(p.as_dvec3() + CENTER, if to { "block.toaster.down" } else { "block.toaster.pop" }, 1.0, pitch);
    }

    pub(crate) fn tick_toaster(&mut self, p: IVec3, id: BlockId) {
        if !on(id, "powered") {
            return;
        }
        let be = self.entity(p);
        let items = [be.items[0], be.items[1]];
        let need = items.iter().flatten().filter_map(|s| rules().bake("toast", s.id)).map(|r| r.1).max();
        let h = be.home();
        let Some(need) = need.filter(|_| h.powered) else { return self.heat(p, false) };
        h.time += 1;
        if h.time >= need {
            for (i, s) in items.iter().enumerate() {
                if let Some((out, _)) = s.and_then(|s| rules().bake("toast", s.id)) {
                    self.entity(p).items[i] = None;
                    self.toss(p.as_dvec3() + CENTER, 0.35, out);
                }
            }
            self.heat(p, false);
        }
    }

    pub(super) fn use_board(&mut self, p: IVec3, h: &mut Hand) -> Did {
        let at = p.as_dvec3() + DVec3::new(0.5, 0.0625, 0.5);
        let items = self.entity(p).items.clone();
        let head = items.iter().rposition(|s| s.is_some());
        let r = rules();
        match *h.held {
            Some(k) if k.name() == "knife" => {
                if head == Some(0)
                    && let Some(s) = items[0]
                    && let Some(out) = r.slice(s.id)
                {
                    self.play(p.as_dvec3() + CENTER, "item.knife.chop", 1.0, 1.0);
                    self.lv.events.push(Event::Bits { id: s.id, pos: at + DVec3::Y * 0.05, count: 8 });
                    self.entity(p).items[0] = None;
                    self.toss(at, 0.15, out);
                    h.wear();
                }
                Did::Done
            }
            Some(s) => {
                let place = head.map_or(0, |i| i + 1);
                let mut stack: Vec<BlockId> = items.iter().flatten().map(|s| s.id).collect();
                stack.push(s.id);
                let starts = |k: &[crate::rules::Ids]| k.len() >= stack.len() && stack.iter().zip(k).all(|(s, k)| k.contains(s));
                let next = place < items.len() && r.combine.iter().any(|(k, _)| starts(k));
                if !next && !(place == 0 && r.slice(s.id).is_some()) {
                    return Did::Pass;
                }
                self.entity(p).items[place] = Some(Stack { count: 1, ..s });
                h.spend();
                self.play(p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), "block.cutting_board.place_ingredient", 1.0, 1.0);
                // 一整份都叠好了：变成成品
                if let Some((_, out)) = r.combine.iter().find(|(k, _)| k.len() == stack.len() && starts(k)) {
                    self.entity(p).items.fill(None);
                    self.lv.events.push(Event::Bits { id: out.id, pos: at + DVec3::Y * 0.05, count: 8 });
                    self.lv.puff("composter", at, DVec3::new(0.3, 0.0, 0.3), 8);
                    self.lv.sound(p, "entity.experience_orb.pickup", 1.0, 1.0);
                    self.toss(at, 0.15, *out);
                    for b in stack.iter().filter_map(|&s| r.remainder(s)) {
                        self.toss(at, 0.15, b);
                    }
                }
                Did::Done
            }
            None => {
                let Some(i) = head else { return Did::Pass };
                self.entity(p).items[i] = None;
                self.toss(at, 0.15, items[i].unwrap());
                Did::Done
            }
        }
    }
}
