//! 榨汁机（SqueezerLogic）、发酵机（FermenterLogic）：8 格原料 → 产物格 8 + 24000 储罐；9/10 格灌桶。
//! tech.v[0] = 在干活（active）。

use super::fluid;
use super::machine::Mb;
use super::process::Proc;
use super::recipe;
use crate::place::Edits;
use glam::IVec3;
use world::BlockId;

pub const TANK: i32 = 24000;
pub const INPUTS: usize = 8;
pub const OUTPUT: usize = 8;
/// 往外推液体：(3,0,1) 的 RIGHT 面。
const FLUID_OUTPUT: (IVec3, IVec3) = (IVec3::new(3, 0, 1), IVec3::NEG_X);
/// 液体抽取口 (2,0,1) LEFT（opposing）。
pub const FLUID_CAP: IVec3 = IVec3::new(2, 0, 1);
pub const ITEM_INPUT: IVec3 = IVec3::new(0, 1, 0);
pub const ITEM_OUTPUT_CAP: IVec3 = IVec3::new(1, 1, 1);

impl Edits<'_> {
    pub(crate) fn squeeze_tick(&mut self, m: IVec3, id: BlockId, k: Mb) {
        let on = self.mb_rs_enabled(m, id, k.rs_ports());
        let active = self.proc_tick(m, id, k, on);
        let t = self.tech(m);
        if (t.v[0] != 0) != active {
            t.v[0] = active as i32;
            self.lv.mark(m);
        }
        // 发酵机：没被红石关掉才进料、出东西
        if k == Mb::Fermenter && !on {
            return;
        }
        self.squeeze_enqueue(m, k);
        if self.lv.time % 8 == 0 {
            self.squeeze_item_out(m, id, k);
        }
        self.squeeze_fluid_out(m, id);
    }

    /// enqueueProcesses：按“已经排了几条”从少到多挑格子，剩下的够一份就排一条。
    fn squeeze_enqueue(&mut self, m: IVec3, k: Mb) {
        let ctx = k.ctx();
        let t = self.tech(m);
        if t.energy <= 0 || t.procs.len() >= ctx.max_queue {
            return;
        }
        let mut used = [0u8; INPUTS];
        for p in &t.procs {
            for &s in &p.slots {
                if (s as usize) < INPUTS {
                    used[s as usize] += 1;
                }
            }
        }
        let mut order: Vec<usize> = (0..INPUTS).collect();
        order.sort_by_key(|&i| used[i]);
        for slot in order {
            let Some(s) = self.lv.entities[&m].items[slot].clone() else { continue };
            if s.count <= used[slot] {
                continue;
            }
            let rest = crate::item::Stack { count: s.count - used[slot], ..s };
            let r = match k {
                Mb::Squeezer => recipe::squeezer(&rest),
                _ => recipe::fermenter(&rest),
            };
            if let Some(r) = r {
                self.proc_add(m, k, Proc::in_machine(r as i32, vec![slot as u8]), false, false);
            }
        }
    }

    /// handleItemOutput / outputItem：每 8 刻往 (2,1,1) 的容器塞一个。
    fn squeeze_item_out(&mut self, m: IVec3, id: BlockId, k: Mb) {
        let Some(s) = self.lv.entities[&m].items[OUTPUT].clone() else { return };
        let face = if k == Mb::Squeezer { IVec3::NEG_X } else { IVec3::X };
        let (Some(q), Some(side)) = (self.mb_abs(m, id, IVec3::new(2, 1, 1)), self.mb_dir(m, id, face)) else { return };
        if !self.is_container(q) {
            return;
        }
        if self.put_into(q, side, crate::item::Stack { count: 1, ..s.clone() }).is_none() {
            self.entity(m).items[OUTPUT] = s.with(s.count - 1);
        }
    }

    /// FluidUtils.multiblockFluidOutput：9 格空桶装满放 10 格；再往 (3,0,1) 推最多 1000。
    fn squeeze_fluid_out(&mut self, m: IVec3, id: BlockId) {
        let be = self.entity(m);
        let Some(t) = be.tech.as_mut() else { return };
        if t.tanks[0].amount <= 0 {
            return;
        }
        fluid::fill_container(&mut t.tanks[0], &mut be.items, 9, 10);
        let tk = self.tech(m).tanks[0];
        if tk.amount <= 0 {
            return;
        }
        let (Some(q), Some(side)) = (self.mb_abs(m, id, FLUID_OUTPUT.0), self.mb_dir(m, id, FLUID_OUTPUT.1)) else { return };
        let got = self.fluid_fill(q, side, fluid::Fs::new(tk.fluid, tk.amount.min(1000)), true);
        if got > 0 {
            self.tech(m).tanks[0].drain(got, true);
        }
    }
}
