//! 柴油发电机（DieselGeneratorLogic）。
//!
//! 罐 24000；燃料按 GeneratorFuel（液体标签 + burnTime）；每刻往 (0..3,1,4) 头顶的接口送 dieselGen_output = 4096 FE，
//! 送得出去才烧油：每 10 刻抽 10000/burnTime mB。v[0] = 在转，v[1] = consumeTick。

use super::fluid::{self, Fs};
use super::machine::Mb;
use crate::place::Edits;
use glam::IVec3;
use std::sync::LazyLock;
use world::BlockId;

pub const TANK: i32 = 24000;
/// IEServerConfig.MACHINES.dieselGen_output。
pub const OUTPUT: i32 = 4096;
pub const ENERGY_PORTS: [IVec3; 3] = [IVec3::new(0, 1, 4), IVec3::new(1, 1, 4), IVec3::new(2, 1, 4)];
pub const REDSTONE: IVec3 = IVec3::new(2, 1, 2);
/// FLUID_INPUT_A (0,0,4) RIGHT、FLUID_INPUT_B (2,0,4) LEFT（模板里 RIGHT = -x，LEFT = +x）。
pub const FLUID_INPUTS: [(IVec3, IVec3); 2] = [(IVec3::new(0, 0, 4), IVec3::NEG_X), (IVec3::new(2, 0, 4), IVec3::X)];

/// GeneratorFuel：(液体标签, burnTime)。
pub static FUELS: LazyLock<Vec<(String, i32)>> = LazyLock::new(|| {
    super::recipe::raw("immersiveengineering:generator_fuel")
        .iter()
        .filter_map(|v| Some((v["fluidTag"].as_str()?.to_string(), v["burnTime"].as_i64()? as i32)))
        .collect()
});

/// GeneratorFuel.getRecipeFor：第一条标签里有这种液体的。
pub fn burn_time(fluid: u16) -> Option<i32> {
    FUELS.iter().find(|(t, _)| fluid::in_tag(t, fluid)).map(|&(_, b)| b)
}

impl Edits<'_> {
    /// EnergyHelper.distributeFlux：先按各家能收多少从小到大排，再平分；返回没送出去的。
    pub(crate) fn distribute_flux(&mut self, outs: &[(IVec3, usize)], mut amount: i32, simulate: bool) -> i32 {
        let mut o: Vec<(IVec3, usize, i32)> = outs.iter().map(|&(p, s)| (p, s, self.fe_receive(p, s, amount, true))).collect();
        o.sort_by_key(|x| x.2);
        let mut left = o.len() as i32;
        for (p, s, _) in o {
            let each = (amount as f32 / left as f32).ceil() as i32;
            amount -= self.fe_receive(p, s, each, simulate);
            left -= 1;
        }
        amount
    }

    /// 头顶有能量接口的那几格（getCapabilityAt(port.above(), DOWN)）。
    fn diesel_outputs(&self, m: IVec3, id: BlockId) -> Vec<(IVec3, usize)> {
        ENERGY_PORTS
            .iter()
            .filter_map(|&e| self.mb_abs(m, id, e + IVec3::Y))
            .filter(|&q| self.fe_cap(q, crate::place::DOWN).is_some())
            .map(|q| (q, crate::place::DOWN))
            .collect()
    }

    pub(crate) fn diesel_tick(&mut self, m: IVec3, id: BlockId) {
        let was = self.tech(m).v[0] != 0;
        let mut active = was;
        let fuel = self.tech(m).tanks[0];
        if self.mb_rs_enabled(m, id, Mb::DieselGenerator.rs_ports()) && !fuel.is_empty() {
            let outs = self.diesel_outputs(m, id);
            match burn_time(fuel.fluid) {
                Some(burn) if !outs.is_empty() && self.distribute_flux(&outs, OUTPUT, true) < OUTPUT => {
                    let t = self.tech(m);
                    t.v[1] -= 1;
                    if t.v[1] <= 0 {
                        let want = 10000 / burn;
                        let got = t.tanks[0].drain(want, true).amount;
                        if got > 0 {
                            active = true;
                            t.v[1] = (10.0 * (got as f32 / want as f32)) as i32;
                        } else {
                            active = false;
                        }
                        self.lv.mark(m);
                    }
                    self.distribute_flux(&outs, OUTPUT, false);
                }
                _ => active = false,
            }
        } else {
            active = false;
        }
        if active != was {
            self.tech(m).v[0] = active as i32;
            self.lv.mark(m);
        }
    }

    pub(crate) fn diesel_fill(&mut self, m: IVec3, f: Fs, exec: bool) -> i32 {
        let got = self.tech(m).tanks[0].fill(f, TANK, exec);
        if exec && got > 0 {
            self.lv.mark(m);
        }
        got
    }
}
