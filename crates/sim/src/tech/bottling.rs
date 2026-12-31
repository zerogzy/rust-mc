//! 灌装机（BottlingMachineLogic + BottlingProcess + BottlingInsertionHandler）。
//! 罐 8000（tech.tanks[0]）；tech.v[0] = 在干活，v[1] = allowPartialFill（锤子切换）。
//! 加工：r = 配方号；r = -1 是“给容器灌液体”（DUMMY 配方，产物 = p.out 里的容器）。

use super::fluid::{self, Fs};
use super::machine::Mb;
use super::process::Proc;
use super::recipe::{self, BOTTLING};
use crate::item::Stack;
use crate::place::Edits;
use crate::uses::{Did, Hand};
use glam::IVec3;
use world::BlockId;

pub const TANK: i32 = 8000;
pub const TRANSFORM: f32 = 0.45;
/// 送料口 (0,1,1)（物品接口在 RIGHT 面）；液体口 (0,0,0) 的 FRONT 面（或不分面）和 RIGHT 面。
pub const INPUT: IVec3 = IVec3::new(0, 1, 1);
pub const FLUID_IN: IVec3 = IVec3::new(0, 0, 0);

pub fn transport(max: f32) -> f32 {
    if max >= 60.0 { 20.0 } else { max * 20.0 / 60.0 }
}

pub fn lift(max: f32) -> f32 {
    if max >= 60.0 { 3.75 } else { max * 3.75 / 60.0 }
}

/// Utils.isFluidRelatedItemStack：这里只有桶。
fn fluid_item(s: &Stack) -> bool {
    s.name() == "bucket" || fluid::bucket_fluid(s.id).is_some()
}

impl Edits<'_> {
    pub(crate) fn bottling_tick(&mut self, m: IVec3, id: BlockId) {
        let k = Mb::Bottling;
        let on = self.mb_rs_enabled(m, id, k.rs_ports());
        let active = self.proc_tick(m, id, k, on);
        let t = self.tech(m);
        if (t.v[0] != 0) != active {
            t.v[0] = active as i32;
            self.lv.mark(m);
        }
        if active {
            self.lv.mark(m);
        }
    }

    /// BottlingProcess.doProcessTick 后半：走到 45% 那一刻扣液体（配方）或者给容器灌（不满就停在这一刻等）。
    pub(crate) fn bottling_transform(&mut self, m: IVec3, p: &mut Proc) {
        let max = if p.r < 0 { 60 } else { BOTTLING.get(p.r as usize).map_or(60, |r| r.rec.time) } as f32;
        let tp = max * TRANSFORM;
        if !((p.tick as f32) >= tp && (p.tick as f32) < 1.0 + tp) {
            return;
        }
        let partial = self.tech(m).v[1] != 0;
        let tank = &mut self.tech(m).tanks[0];
        if tank.is_empty() {
            return;
        }
        if p.r < 0 {
            // FluidUtils.fillFluidContainer：空桶装 1000
            let c = p.out.first().cloned();
            let filled = c.filter(|c| c.name() == "bucket" && tank.amount >= 1000).and_then(|_| fluid::bucket_of(tank.fluid));
            if let Some(b) = filled {
                tank.drain(1000, true);
                p.out = vec![Stack::new(b, 1)];
            }
            // 没装满（桶装不了就是空的）：停在这里
            if !partial && filled.is_none() {
                p.tick -= 1;
            }
        } else if let Some(r) = BOTTLING.get(p.r as usize) {
            tank.drain(r.fin.amount, true);
        }
    }

    /// 东西送进来（BottlingInsertionHandler / onEntityCollision）：`input` 是这一格上所有的东西，返回各用掉几个。
    pub(crate) fn bottling_insert(&mut self, m: IVec3, input: &[Stack], simulate: bool) -> Option<Vec<u8>> {
        let f = self.tech(m).tanks[0].stack();
        let (p, take) = match recipe::bottling(f, input) {
            Some(r) => {
                let disp = recipe::bottling_display(r, input);
                let take: Vec<u8> = input.iter().map(|s| disp.iter().find(|d| d.same(s)).map_or(0, |d| d.count)).collect();
                (Proc::in_world(r as i32, disp), take)
            }
            None if input.first().is_some_and(fluid_item) => {
                let one = Stack { count: 1, ..input[0].clone() };
                let mut p = Proc::in_world(-1, vec![one.clone()]);
                p.out = vec![one];
                let mut take = vec![0; input.len()];
                take[0] = 1;
                (p, take)
            }
            None => return None,
        };
        self.proc_add(m, Mb::Bottling, p, simulate, false).then_some(take)
    }

    /// 锤子右键：切换“允许灌不满”。
    pub(crate) fn bottling_click(&mut self, m: IVec3, h: &mut Hand) -> Option<Did> {
        if h.held.clone().map(|s| s.name()) != Some("hammer") {
            return None;
        }
        let t = self.tech(m);
        t.v[1] ^= 1;
        h.say = Some((if t.v[1] != 0 { "chat.immersiveengineering.info.bottling_machine.partialFill" } else { "chat.immersiveengineering.info.bottling_machine.completeFill" }, Vec::new()));
        Some(Did::Done)
    }

    pub(crate) fn bottling_fill(&mut self, m: IVec3, f: Fs, exec: bool) -> i32 {
        let got = self.tech(m).tanks[0].fill(f, TANK, exec);
        if exec && got > 0 {
            self.lv.mark(m);
        }
        got
    }
}
