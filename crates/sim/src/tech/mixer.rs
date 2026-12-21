//! 搅拌机（MixerLogic + MixingProcess + MultiFluidTank）。
//! 罐是一个 8000 的多液体罐：tech.tanks 按顺序存每种液体（getFluid = 最后一种）。
//! tech.v[0] = 在干活，v[1] = outputAll（界面上的按钮）。

use super::fluid::{Fs, Tank};
use super::machine::Mb;
use super::process::Proc;
use super::recipe::{self, FIng, MIXER};
use crate::place::Edits;
use glam::IVec3;
use world::BlockId;

pub const CAP: i32 = 8000;
const OUTPUT_POS: (IVec3, IVec3) = (IVec3::new(1, 0, 3), IVec3::NEG_Z);
/// 液体进口 (0,0,1) RIGHT（equalsOrNullFace），出口 (1,0,2) BACK，物品口 (1,1,0)。
pub const FLUID_INPUT: (IVec3, IVec3) = (IVec3::new(0, 0, 1), IVec3::NEG_X);
pub const FLUID_OUTPUT: (IVec3, IVec3) = (IVec3::new(1, 0, 2), IVec3::Z);
pub const ITEM_INPUT: IVec3 = IVec3::new(1, 1, 0);

pub fn total(t: &[Tank]) -> i32 {
    t.iter().map(|x| x.amount).sum()
}

/// MultiFluidTank.fill：同种的加上，新的插到最前面。
pub fn fill(t: &mut Vec<Tank>, f: Fs, exec: bool, recipe: bool) -> i32 {
    let n = f.amount.min(CAP - total(t)).max(0);
    if !exec || n == 0 {
        return n;
    }
    if let Some(x) = t.iter_mut().find(|x| x.fluid == f.fluid) {
        x.amount += n;
    } else if recipe {
        t.push(Tank { fluid: f.fluid, amount: n });
    } else {
        t.insert(0, Tank { fluid: f.fluid, amount: n });
    }
    n
}

/// drain(FluidIngredient, n)：第一种对得上的。
fn drain_ing(t: &mut Vec<Tank>, g: &FIng, n: i32, exec: bool) -> Fs {
    let Some(i) = t.iter().position(|x| x.amount > 0 && g.kind_ok(x.fluid)) else { return Fs::default() };
    let a = n.min(t[i].amount);
    let out = Fs::new(t[i].fluid, a);
    if exec {
        t[i].amount -= a;
        if t[i].amount <= 0 {
            t.remove(i);
        }
    }
    out
}

/// drain(max)：最后一种。
pub fn drain_last(t: &mut Vec<Tank>, max: i32, exec: bool) -> Fs {
    let Some(x) = t.last_mut() else { return Fs::default() };
    let a = max.min(x.amount).max(0);
    let out = Fs::new(x.fluid, a);
    if exec {
        x.amount -= a;
        if x.amount <= 0 {
            t.pop();
        }
    }
    if a > 0 { out } else { Fs::default() }
}

impl Edits<'_> {
    pub(crate) fn mixer_tick(&mut self, m: IVec3, id: BlockId) {
        let k = Mb::Mixer;
        let on = self.mb_rs_enabled(m, id, k.rs_ports());
        let active = self.proc_tick(m, id, k, on);
        let found = self.mixer_enqueue(m);
        self.mixer_output(m, id, found);
        let t = self.tech(m);
        if (t.v[0] != 0) != active {
            t.v[0] = active as i32;
            self.lv.mark(m);
        }
    }

    fn mixer_enqueue(&mut self, m: IVec3) -> bool {
        let t = self.tech(m);
        if t.energy <= 0 || t.procs.len() >= Mb::Mixer.ctx().max_queue || total(&t.tanks) <= 0 {
            return false;
        }
        let used: Vec<u8> = t.procs.iter().flat_map(|p| p.slots.iter().copied()).collect();
        let fluids: Vec<Fs> = t.tanks.iter().map(|x| x.stack()).collect();
        let items = &self.lv.entities[&m].items;
        let comps: Vec<Option<crate::item::Stack>> = (0..8).map(|i| if used.contains(&(i as u8)) { None } else { items.get(i).copied().flatten() }).collect();
        let mut found = false;
        for f in fluids {
            if let Some(r) = recipe::mixer(f, &comps) {
                found = true;
                let mut p = Proc::in_machine(r as i32, recipe::mixer_slots(r, &comps));
                p.tanks = vec![0];
                self.proc_add(m, Mb::Mixer, p, false, false);
            }
        }
        found
    }

    /// outputFluids：罐里不止一种、或者没在配、或者“全部输出”时，往 (1,0,3) 推。
    fn mixer_output(&mut self, m: IVec3, id: BlockId, found: bool) {
        let t = self.tech(m);
        let (types, all) = (t.tanks.len(), t.v[1] != 0);
        if types == 0 || !(types > 1 || !found || all) {
            return;
        }
        let (Some(q), Some(side)) = (self.mb_abs(m, id, OUTPUT_POS.0), self.mb_dir(m, id, OUTPUT_POS.1)) else { return };
        if !all {
            let last = *self.tech(m).tanks.last().unwrap();
            let got = self.fluid_fill(q, side, Fs::new(last.fluid, last.amount.min(1000)), true);
            drain_last(&mut self.tech(m).tanks, got, true);
        } else {
            let mut out = 0;
            let mut i = 0;
            while i < self.tech(m).tanks.len() && out < 1000 {
                let x = self.tech(m).tanks[i];
                let got = self.fluid_fill(q, side, Fs::new(x.fluid, x.amount.min(1000 - out)), true);
                let tk = &mut self.tech(m).tanks;
                tk[i].amount -= got;
                out += got;
                if tk[i].amount <= 0 {
                    tk.remove(i);
                } else {
                    i += 1;
                }
            }
        }
    }

    /// MixingProcess.canProcess：电够、罐里还有原料液体。
    pub(crate) fn mixer_can(&mut self, m: IVec3, p: &Proc) -> bool {
        let Some(r) = MIXER.get(p.r as usize) else { return true };
        let (_, per) = r.rec.ticks();
        let t = self.tech(m);
        t.energy >= per as i64 && !drain_ing(&mut t.tanks.clone(), &r.fin, 1, false).is_empty()
    }

    /// MixingProcess.doProcessTick 后半：走过的每一刻按比例把原料液体换成产物。
    pub(crate) fn mixer_convert(&mut self, m: IVec3, p: &Proc, pre: i32) {
        let Some(r) = MIXER.get(p.r as usize) else { return };
        let (max, amt) = (r.rec.time.max(1), r.fout.amount.max(1));
        let step = (max / amt).max(1);
        let mut pre = pre;
        while pre < p.tick {
            if pre % step == 0 {
                let mut n = amt / max;
                let left = amt % max;
                if left > 0 {
                    let d = max as f64 / left as f64;
                    if (p.tick as f64 / d).floor() != ((p.tick - 1) as f64 / d).floor() {
                        n += 1;
                    }
                }
                let t = &mut self.tech(m).tanks;
                let got = drain_ing(t, &r.fin, n, true);
                if !got.is_empty() {
                    fill(t, Fs::new(r.fout.fluid, got.amount), true, true);
                }
            }
            pre += 1;
        }
    }

    /// 界面上的“输出最上面一种 / 全部输出”。
    pub fn mixer_set_output_all(&mut self, m: IVec3, all: bool) {
        if super::machine::mb_of(self.get(m)) == Some(Mb::Mixer) {
            self.tech(m).v[1] = all as i32;
            self.lv.mark(m);
        }
    }
}
