//! 锯木机（SawmillLogic + SawmillProcess）。
//!
//! 主方块：items[0] = 锯片；tech.v[0] = 状态（ActiveState：0 停、1 没锯片在转、2 有锯片空转、3 在锯），v[1] = combinedLogs；
//! tech.procs = 传送带上的木头（r = 配方号 / -1，items[0] = 那一根，tick = processTick，extra 位 0 剥了皮、位 1 锯过了）。

use super::machine::Mb;
use super::process::Proc;
use super::recipe::{self, SAWMILL, SAWMILL_TIME};
use crate::item::Stack;
use crate::place::Edits;
use glam::{DVec3, IVec3};
use world::BlockId;

pub const MAX_PROCESSES: usize = 6;
const STRIP: f32 = 0.3125;
const SAW: f32 = 0.8625;
/// 送料口 (0,1,1)，物品接口在 RIGHT 面。
pub const INPUT: IVec3 = IVec3::new(0, 1, 1);
const PRIMARY_OUTPUT: (IVec3, IVec3) = (IVec3::new(5, 1, 1), IVec3::NEG_X);
const SIDE_OUTPUT: (IVec3, IVec3) = (IVec3::new(3, 0, 3), IVec3::NEG_Z);
pub const BLADE_AABB: [f64; 6] = [2.6875, 1.0, 1.375, 4.3125, 2.0, 1.625];
/// IEServerConfig.sawmill_bladeDamage
const BLADE_DAMAGE: u16 = 5;

/// (最长刻数, 每刻耗电)：RecipeDependentData。
pub fn data(p: &Proc) -> (f32, i32) {
    match SAWMILL.get(p.r.max(0) as usize).filter(|_| p.r >= 0) {
        Some(r) => (SAWMILL_TIME as f32, r.energy / SAWMILL_TIME),
        None => (80.0, 40),
    }
}

pub fn relative(p: &Proc) -> f32 {
    p.tick as f32 / data(p).0
}

/// getCurrentStack：没剥皮前是原木、剥了是去皮的、锯过（有锯片）是产物。
pub fn current(p: &Proc, blade: bool) -> Stack {
    let input = p.items[0];
    let Some(r) = SAWMILL.get(p.r.max(0) as usize).filter(|_| p.r >= 0) else { return input };
    let rel = p.tick as f64 / SAWMILL_TIME as f64;
    if rel > SAW as f64 && blade {
        r.out
    } else if rel < STRIP as f64 {
        input
    } else {
        r.stripped.unwrap_or(input)
    }
}

/// isSawing：过了一半多、还没锯（出木屑粒子）。
pub fn sawing(p: &Proc) -> bool {
    relative(p) > 0.5375 && p.extra & 2 == 0
}

pub fn is_blade(s: &Stack) -> bool {
    matches!(s.name(), "sawblade" | "rockcutter")
}

impl Edits<'_> {
    pub(crate) fn sawmill_tick(&mut self, m: IVec3, id: BlockId) {
        let on = self.mb_rs_enabled(m, id, Mb::Sawmill.rs_ports());
        let blade = self.lv.entities[&m].items[0];
        let mut secondaries = Vec::new();
        let mut finished = Vec::new();
        if on {
            let t = self.tech(m);
            let mut i = 0;
            let mut n = 0;
            while i < t.procs.len() && n < MAX_PROCESSES {
                n += 1;
                let p = &mut t.procs[i];
                let (_, per) = data(p);
                if t.energy >= per as i64 {
                    t.energy -= per as i64;
                    t.avg[3] += per;
                    p.tick += 1;
                    let rel = relative(p);
                    if let Some(r) = SAWMILL.get(p.r.max(0) as usize).filter(|_| p.r >= 0) {
                        if p.extra & 1 == 0 && rel >= STRIP {
                            p.extra |= 1;
                            secondaries.extend(r.strip_sec.iter().copied());
                        }
                        if p.extra & 2 == 0 && rel >= SAW {
                            p.extra |= 2;
                            if blade.is_some() {
                                secondaries.extend(r.sec.iter().copied());
                            }
                        }
                    }
                    if rel >= 1.0 {
                        finished.push(current(p, blade.is_some()));
                        t.procs.remove(i);
                        continue;
                    }
                }
                i += 1;
            }
        }
        for s in finished {
            self.mb_drop_at(m, id, PRIMARY_OUTPUT, s);
            // ItemUtils.damageStackableItem
            if let Some(mut b) = self.lv.entities[&m].items[0] {
                b.damage += BLADE_DAMAGE;
                self.entity(m).items[0] = if b.damage >= b.durability() { None } else { Some(b) };
            }
            self.lv.mark(m);
        }
        for s in secondaries {
            self.mb_drop_at(m, id, SIDE_OUTPUT, s);
        }
        let t = self.tech(m);
        let (jobs, has) = (!t.procs.is_empty(), self.lv.entities[&m].items[0].is_some());
        let t = self.tech(m);
        let st = if t.energy > 0 && on && (jobs || has) {
            if !jobs { 2 } else if has { 3 } else { 1 }
        } else {
            0
        };
        if t.v[0] != st {
            t.v[0] = st;
            self.lv.mark(m);
        }
    }

    /// insertItemToProcess：一次进一根；和上一根隔开（同种连着最多 3 根挨着走）。
    pub(crate) fn sawmill_insert(&mut self, m: IVec3, s: &mut Stack, simulate: bool) -> bool {
        let t = self.tech(m);
        if t.procs.len() >= MAX_PROCESSES {
            return false;
        }
        let mut min = 0.1;
        let mut dist = 1.0;
        if let Some(p) = t.procs.last() {
            dist = relative(p);
            if p.items[0].id != s.id || t.v[1] > 2 {
                if !simulate {
                    t.v[1] = 0;
                }
                min = 0.5;
            }
        } else if t.v[1] > 0 {
            t.v[1] = 0;
        }
        if !t.procs.is_empty() && dist < min {
            return false;
        }
        if !simulate {
            let mut p = Proc::in_world(recipe::sawmill(s).map_or(-1, |i| i as i32), vec![Stack { count: 1, ..*s }]);
            p.extra = 0;
            t.procs.push(p);
            t.v[1] += 1;
            self.lv.mark(m);
        }
        s.count -= 1;
        true
    }

    /// 右键：转着又有锯片 → 不让碰（空手潜行还挨一下）；潜行空手取锯片；拿锯片换上。
    pub(crate) fn sawmill_click(&mut self, m: IVec3, id: BlockId, h: &mut crate::uses::Hand) -> Option<crate::uses::Did> {
        use crate::uses::Did;
        let blade = self.lv.entities[&m].items[0];
        let held = *h.held;
        if self.mb_rs_enabled(m, id, Mb::Sawmill.rs_ports()) && blade.is_some() {
            if h.shift && held.is_none() && !h.creative {
                let got = self.mb_extract(m, 80, false);
                if got > 0 {
                    h.hurt = (crate::vitals::Cause::Sawmill, 7.0);
                }
            }
            return Some(Did::Done);
        }
        if h.shift && blade.is_some() && held.is_none() {
            *h.held = blade;
            self.entity(m).items[0] = None;
            self.lv.mark(m);
            return Some(Did::Done);
        }
        if let Some(s) = held.filter(is_blade) {
            *h.held = s.with(s.count - 1);
            self.entity(m).items[0] = Some(Stack { count: 1, ..s });
            if let Some(old) = blade {
                if h.held.is_none() {
                    *h.held = Some(old);
                } else {
                    h.give.push(old);
                }
            }
            self.lv.mark(m);
            return Some(Did::Done);
        }
        None
    }

    /// 活物碰到锯片（有锯片、没被红石关掉）：扣 80 FE，伤 7。
    pub(crate) fn sawmill_hurt(&mut self, m: IVec3, id: BlockId, body: &crate::Aabb) -> f32 {
        if self.lv.entities.get(&m).and_then(|b| b.items.first().copied().flatten()).is_none() || !self.mb_rs_enabled(m, id, Mb::Sawmill.rs_ports()) {
            return 0.0;
        }
        let [a, b, c, d, e, f] = BLADE_AABB;
        let (Some(lo), Some(hi)) = (self.mb_abs_f(m, id, DVec3::new(a, b, c)), self.mb_abs_f(m, id, DVec3::new(d, e, f))) else { return 0.0 };
        if !body.intersects(&crate::Aabb::new(lo.min(hi), lo.max(hi))) {
            return 0.0;
        }
        if self.mb_extract(m, 80, false) > 0 { 7.0 } else { 0.0 }
    }
}
