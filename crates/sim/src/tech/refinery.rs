//! 精炼厂（RefineryLogic）：左右两个原料罐 + 催化剂 → 产物罐；1/2 格灌桶。tech.v[0] = 在干活。

use super::fluid::{self, Fs};
use super::machine::Mb;
use super::process::Proc;
use super::recipe;
use crate::place::Edits;
use crate::uses::{Did, Hand};
use glam::IVec3;
use world::BlockId;

pub const TANK: i32 = 24000;
const FLUID_OUTPUT: (IVec3, IVec3) = (IVec3::new(2, 0, 3), IVec3::NEG_Z);
/// 产物抽取口（opposing：(2,0,2) BACK 面）。
pub const OUTPUT_CAP: IVec3 = IVec3::new(2, 0, 2);
/// 原料口：(0,0,1) RIGHT、(4,0,1) LEFT。
pub const INPUT_CAPS: [(IVec3, IVec3); 2] = [(IVec3::new(0, 0, 1), IVec3::NEG_X), (IVec3::new(4, 0, 1), IVec3::X)];

impl Edits<'_> {
    pub(crate) fn refinery_tick(&mut self, m: IVec3, id: BlockId) {
        let k = Mb::Refinery;
        let on = self.mb_rs_enabled(m, id, k.rs_ports());
        let active = self.proc_tick(m, id, k, on);
        let t = self.tech(m);
        if (t.v[0] != 0) != active {
            t.v[0] = active as i32;
            self.lv.mark(m);
        }
        // tryEnqueueProcess
        let t = self.tech(m);
        if t.energy > 0 && t.procs.len() < k.ctx().max_queue {
            let (a, b) = (t.tanks[0].stack(), t.tanks[1].stack());
            if !a.is_empty() || !b.is_empty() {
                let cat = self.lv.entities[&m].items[0].clone();
                if let Some(r) = recipe::refinery(a, b, cat) {
                    let mut p = Proc::in_machine(r as i32, Vec::new());
                    p.tanks = match (a.is_empty(), b.is_empty()) {
                        (false, false) => vec![0, 1],
                        (false, true) => vec![0],
                        _ => vec![1],
                    };
                    self.proc_add(m, k, p, false, false);
                }
            }
        }
        // multiblockFluidOutput：1 格空桶装满放 2 格；再往 (2,0,3) 推最多 1000
        let be = self.entity(m);
        if let Some(t) = be.tech.as_mut()
            && t.tanks[2].amount > 0
        {
            fluid::fill_container(&mut t.tanks[2], &mut be.items, 1, 2);
        }
        let tk = self.tech(m).tanks[2];
        if tk.amount > 0
            && let (Some(q), Some(side)) = (self.mb_abs(m, id, FLUID_OUTPUT.0), self.mb_dir(m, id, FLUID_OUTPUT.1))
        {
            let got = self.fluid_fill(q, side, Fs::new(tk.fluid, tk.amount.min(1000)), true);
            if got > 0 {
                self.tech(m).tanks[2].drain(got, true);
            }
        }
    }

    /// 右键：原料口 / 产物口拿桶对着罐子舀、倒（直接是那个罐，两边都行）；别处开界面。
    pub(crate) fn refinery_click(&mut self, m: IVec3, here: IVec3, h: &mut Hand) -> Option<Did> {
        let tank = if INPUT_CAPS.iter().any(|c| c.0 == here) {
            if here.x < 2 { 0 } else { 1 }
        } else if here == OUTPUT_CAP {
            2
        } else {
            return None;
        };
        let t = self.tech(m);
        if fluid::bucket_use(&mut t.tanks[tank], TANK, h, true, true) {
            self.lv.mark(m);
        }
        Some(Did::Done)
    }

    /// 原料口灌进来（ArrayFluidHandler 左右两罐：先找同种的，没有就第一个装得下的）。
    pub(crate) fn refinery_fill(&mut self, m: IVec3, f: Fs, exec: bool) -> i32 {
        let t = self.tech(m);
        let same = (0..2).find(|&i| t.tanks[i].fluid == f.fluid && !t.tanks[i].is_empty());
        let got = match same {
            Some(i) => t.tanks[i].fill(f, TANK, exec),
            None => {
                let mut got = 0;
                for i in 0..2 {
                    got = t.tanks[i].fill(f, TANK, exec);
                    if got > 0 {
                        break;
                    }
                }
                got
            }
        };
        if exec && got > 0 {
            self.lv.mark(m);
        }
        got
    }
}
