//! 电弧炉（ArcFurnaceLogic + ArcFurnaceProcess + ArcFurnaceInputHandler）。
//! 格子：0..12 原料、12..16 添加剂、16..22 产物、22 炉渣、23..26 石墨电极。电 64000。
//! tech.v[0] = 在干活，v[1] = pouringMetal（倒钢水动画剩几刻），v[2] = 电极磨损的半刻（见下），v[7] = 红石反相。
//!
//! 电极原版耐久 96000、干活时每刻扣 1；物品耐久存不下 96000，登记成 48000，这里每 2 刻扣 1，寿命一样。

use super::machine::Mb;
use super::process::Proc;
use super::recipe::{self, ARC};
use crate::item::Stack;
use crate::place::Edits;
use glam::{DVec3, IVec3};
use world::BlockId;

pub const SLOTS: usize = 26;
pub const ENERGY: i64 = 64000;
pub const IN: std::ops::Range<usize> = 0..12;
pub const ADD: std::ops::Range<usize> = 12..16;
pub const OUT: std::ops::Range<usize> = 16..22;
pub const SLAG: usize = 22;
pub const ELECTRODES: std::ops::Range<usize> = 23..26;

/// 送料口（ArcFurnaceInputHandler）、添加剂口（哪一面都行）。
pub const INSERT: IVec3 = IVec3::new(1, 3, 2);
pub const ADDITIVE: IVec3 = IVec3::new(3, 3, 2);
/// 出料：往 MAIN_OUT_POS (2,0,5) 的 FRONT 面放；出料接口 = 反过来 (2,0,4) 的 BACK 面。
pub const MAIN_OUT: (IVec3, IVec3) = (IVec3::new(2, 0, 5), IVec3::NEG_Z);
pub const MAIN_CAP: (IVec3, IVec3) = (IVec3::new(2, 0, 4), IVec3::Z);
/// 炉渣：往 SLAG_OUT_POS (2,0,-1) 的 BACK 面放；接口 = (2,0,0) 的 FRONT 面。
pub const SLAG_OUT: (IVec3, IVec3) = (IVec3::new(2, 0, -1), IVec3::Z);
pub const SLAG_CAP: (IVec3, IVec3) = (IVec3::new(2, 0, 0), IVec3::NEG_Z);

impl Edits<'_> {
    pub(crate) fn arc_tick(&mut self, m: IVec3, id: BlockId) {
        let k = Mb::ArcFurnace;
        let can = self.mb_rs_enabled(m, id, k.rs_ports());
        let ticked = self.proc_tick(m, id, k, can);
        let t = self.tech(m);
        if t.v[1] > 0 {
            t.v[1] -= 1;
        }
        if (t.v[0] != 0) != ticked {
            t.v[0] = ticked as i32;
            self.lv.mark(m);
        }
        if ticked {
            self.lv.mark(m);
        }
        if !can || self.tech(m).energy <= 0 {
            return;
        }
        if ticked {
            // ItemUtils.damageStackableItem（每 2 刻扣 1，见文件头）
            let t = self.tech(m);
            t.v[2] ^= 1;
            if t.v[2] == 0 {
                let be = self.entity(m);
                for i in ELECTRODES {
                    if let Some(e) = be.items[i] {
                        be.items[i] = e.wear(1);
                    }
                }
            }
        }
        if self.tech(m).procs.len() < Mb::ArcFurnace.ctx().max_queue {
            self.arc_enqueue(m);
        }
        if self.lv.time % 8 == 0 {
            self.arc_output(m, id);
        }
        if ticked && self.lv.int(10) == 0 {
            if let Some(p) = self.mb_abs_f(m, id, DVec3::new(1.5, 1.5, 1.5)) {
                let v = 0.6 + self.lv.float() * 0.4;
                self.lv.sound_at(p, "entity.lightning_bolt.thunder", v, 1.0);
            }
        }
    }

    /// enqueueProcesses：没在加工的原料格，按剩下的添加剂找配方。
    fn arc_enqueue(&mut self, m: IVec3) {
        let mut used = [0u8; SLOTS];
        for p in &self.tech(m).procs {
            for (&s, &a) in p.slots.iter().zip(&p.amounts) {
                if a > 0 {
                    used[s as usize] = used[s as usize].saturating_add(a);
                }
            }
        }
        let items = self.lv.entities[&m].items.clone();
        let mut adds = [None; 4];
        for (j, i) in ADD.enumerate() {
            adds[j] = items[i].and_then(|s| s.with(s.count.saturating_sub(used[i])));
        }
        for slot in IN {
            if used[slot] > 0 {
                continue;
            }
            let Some(s) = items[slot] else { continue };
            let Some(r) = recipe::arc(&s, &adds) else { continue };
            let mut p = Proc::in_machine(r as i32, vec![slot as u8, 12, 13, 14, 15]);
            p.seed = (self.lv.random() as u64) << 32 | self.lv.random() as u64;
            if self.proc_add(m, Mb::ArcFurnace, p, false, false)
                && let Some(c) = recipe::arc_consumed(&ARC[r], &mut adds, true)
            {
                let n = ARC[r].rec.inputs[0].count;
                if let Some(last) = self.tech(m).procs.last_mut() {
                    last.amounts = vec![n, c[0], c[1], c[2], c[3]];
                }
            }
        }
    }

    /// outputItems：每 8 刻产物一样出 1 个、炉渣最多 16 个，只往容器里放（没有容器就留着）。
    fn arc_output(&mut self, m: IVec3, id: BlockId) {
        let out = self.arc_target(m, id, MAIN_OUT);
        if let Some((q, side)) = out {
            for i in OUT {
                let Some(s) = self.lv.entities[&m].items[i] else { continue };
                if self.put_into(q, side, Stack { count: 1, ..s }).is_none() {
                    self.entity(m).items[i] = s.with(s.count - 1);
                }
            }
        }
        if let Some(s) = self.lv.entities[&m].items[SLAG]
            && let Some((q, side)) = self.arc_target(m, id, SLAG_OUT)
        {
            let n = s.count.min(16);
            let left = self.put_into(q, side, Stack { count: n, ..s }).map_or(0, |x| x.count);
            self.entity(m).items[SLAG] = s.with(s.count - (n - left));
        }
    }

    /// getCapabilityAt：那一格是容器才有。
    fn arc_target(&self, m: IVec3, id: BlockId, (at, face): (IVec3, IVec3)) -> Option<(IVec3, usize)> {
        let q = self.mb_abs(m, id, at)?;
        let side = self.mb_dir(m, id, face)?;
        self.is_container(q).then_some((q, side))
    }

    /// additionalCanProcessCheck：三根电极都在，炉渣放得下。
    pub(crate) fn arc_can(&self, m: IVec3, p: &Proc) -> bool {
        let Some(be) = self.lv.entities.get(&m) else { return false };
        if ELECTRODES.clone().any(|i| be.items.get(i).copied().flatten().is_none()) {
            return false;
        }
        match ARC.get(p.r as usize).and_then(|r| r.slag) {
            None => true,
            Some(sl) => match be.items[SLAG] {
                None => true,
                Some(c) => c.same(&sl) && c.count as u32 + sl.count as u32 <= 64,
            },
        }
    }

    /// onProcessFinish：炉渣进格子；processFinish：倒钢水 40 刻。
    pub(crate) fn arc_finish(&mut self, m: IVec3, p: &Proc) {
        if let Some(sl) = ARC.get(p.r as usize).and_then(|r| r.slag) {
            let be = self.entity(m);
            be.items[SLAG] = match be.items[SLAG] {
                None => Some(sl),
                Some(c) if c.same(&sl) => c.with(c.count.saturating_add(sl.count)),
                x => x,
            };
        }
        self.tech(m).v[1] = 40;
    }

    /// ArcFurnaceInputHandler.insertItem：先找空格整叠放进去；不然按数量从少到多往同样的格子里补。返回没收下的。
    pub(crate) fn arc_insert(&mut self, m: IVec3, s: Stack, simulate: bool) -> Option<Stack> {
        let max = s.max();
        let items = self.lv.entities[&m].items.clone();
        let mut possible = Vec::new();
        for i in IN {
            match items[i] {
                None => {
                    if !simulate {
                        self.entity(m).items[i] = Some(s);
                        self.lv.mark(m);
                    }
                    return None;
                }
                Some(h) if h.same(&s) && h.count < max => possible.push(i),
                _ => {}
            }
        }
        possible.sort_by_key(|&i| items[i].map_or(0, |h| h.count));
        let mut s = s;
        for i in possible {
            let h = self.lv.entities[&m].items[i].unwrap();
            let fill = (max - h.count).min(s.count);
            if !simulate {
                self.entity(m).items[i] = h.with(h.count + fill);
            }
            s.count -= fill;
            if s.count == 0 {
                if !simulate {
                    self.lv.mark(m);
                }
                return None;
            }
        }
        if !simulate {
            self.lv.mark(m);
        }
        Some(s)
    }

    /// 界面上的“分开”按钮（ArcFurnaceScreen.autoSplitStacks）：把最多的一叠右键拿一半放进空格，最多 12 次。
    pub fn arc_distribute(&mut self, m: IVec3) {
        if !self.lv.entities.contains_key(&m) {
            return;
        }
        for _ in 0..12 {
            let items = &self.lv.entities[&m].items;
            if items.len() < SLOTS {
                return;
            }
            let (mut empty, mut largest, mut count) = (None, None, -1i32);
            for i in IN {
                match items[i] {
                    Some(s) => {
                        if s.count > 1 && s.count as i32 > count {
                            largest = Some(i);
                            count = s.count as i32;
                        }
                    }
                    None => {
                        if empty.is_none() {
                            empty = Some(i);
                        }
                    }
                }
            }
            let (Some(e), Some(l)) = (empty, largest) else { break };
            // 右键拿起一半（向上取整），左键整个放下
            let s = items[l].unwrap();
            let half = s.count.div_ceil(2);
            let be = self.entity(m);
            be.items[l] = s.with(s.count - half);
            be.items[e] = Some(Stack { count: half, ..s });
        }
        self.lv.mark(m);
    }
}
