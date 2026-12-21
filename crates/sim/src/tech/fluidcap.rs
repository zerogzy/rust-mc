//! 液体接口（Capabilities.FluidHandler.BLOCK）：往某一格的某一面灌、从里面抽。
//! 管道、储罐、机器都从这里进出；哪种方块认什么在这里分。

use super::fluid::Fs;
use crate::level::{Kind, kind};
use crate::place::Edits;
use glam::IVec3;

impl Edits<'_> {
    /// 这一面有没有液体接口（getCapability(FluidHandler.BLOCK, side) != null 且 getTanks() > 0）。
    pub(crate) fn fluid_cap(&self, p: IVec3, side: usize) -> bool {
        let id = self.get(p);
        match kind(id) {
            Kind::IeMultiblock => self.mb_fluid_port(p, side),
            Kind::Tech => match super::tk(id) {
                super::Tk::Barrel { .. } => true,
                super::Tk::Pipe => self.pipe_open(p, side),
                super::Tk::Pump => !crate::place::on(id, "multiblockslave"),
                super::Tk::Valve => {
                    let f = crate::place::facing_of(id);
                    side == f || side == world::blocks::opposite(f)
                }
                super::Tk::Placer => super::fe::side_config(id, side) == 1,
                super::Tk::FluidSorter => true,
                super::Tk::Cloche => self.cloche_fluid_port(id, side),
                // 便携式发电机：顶面；焚油烟囱：下面那格的底面；自动润滑器：上面那格的顶面
                super::Tk::GasGen => side == crate::place::UP,
                super::Tk::Flare => !crate::place::on(id, "slave") && side == crate::place::DOWN,
                super::Tk::AutoLube => crate::place::on(id, "slave") && side == crate::place::UP,
                super::Tk::Mek(_) => self.mek_fluid_side(p, side).is_some(),
                _ => false,
            },
            _ => false,
        }
    }

    /// IFluidHandler.fill：返回灌进去多少。`side` = 被碰的那一面（世界方向）。
    pub fn fluid_fill(&mut self, p: IVec3, side: usize, f: Fs, exec: bool) -> i32 {
        if f.amount <= 0 {
            return 0;
        }
        match kind(self.get(p)) {
            Kind::IeMultiblock => self.mb_fluid_fill(p, side, f, exec),
            Kind::Tech => match super::tk(self.get(p)) {
                super::Tk::Barrel { .. } => self.barrel_fill(p, Some(side), f, exec),
                super::Tk::Pipe => self.pipe_fill(p, side, f, exec),
                super::Tk::Pump => self.pump_fill(p, side, f, exec),
                super::Tk::Valve => self.valve_fill(p, side, f, exec),
                super::Tk::Placer => self.placer_fill(p, side, f, exec),
                super::Tk::FluidSorter => self.fsorter_fill(p, side, f, exec),
                super::Tk::Cloche => self.cloche_fill(p, side, f, exec),
                super::Tk::GasGen if self.fluid_cap(p, side) => self.gasgen_fill(p, f, exec),
                super::Tk::Flare if self.fluid_cap(p, side) => self.flare_fill(p, f, exec),
                super::Tk::AutoLube if self.fluid_cap(p, side) => self.lube_fill(p, f, exec),
                super::Tk::Mek(_) => self.mek_fluid_fill(p, side, f, exec),
                _ => 0,
            },
            _ => 0,
        }
    }

    /// IFluidHandler.drain(max)：抽出来的（种类 + 量）。
    pub(crate) fn fluid_drain(&mut self, p: IVec3, side: usize, max: i32, exec: bool) -> Fs {
        if max <= 0 {
            return Fs::default();
        }
        match kind(self.get(p)) {
            Kind::IeMultiblock => self.mb_fluid_drain(p, side, max, exec),
            Kind::Tech => match super::tk(self.get(p)) {
                super::Tk::Barrel { .. } => self.barrel_drain(p, Some(side), max, exec),
                super::Tk::Pipe => self.pipe_drain(p, side, max, exec),
                super::Tk::Pump => self.pump_drain(p, side, max, exec),
                super::Tk::Valve => self.valve_drain(p, side, max, exec),
                super::Tk::Cloche => self.cloche_drain(p, side, max, exec),
                super::Tk::GasGen | super::Tk::Flare if self.fluid_cap(p, side) => self.ip_tank_drain(p, max, exec),
                super::Tk::AutoLube if self.fluid_cap(p, side) => self.lube_drain(p, max, exec),
                super::Tk::Mek(_) => self.mek_fluid_drain(p, side, max, exec),
                _ => Fs::default(),
            },
            _ => Fs::default(),
        }
    }
}
