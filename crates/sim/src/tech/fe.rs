//! FE 能量接口（NeoForge IEnergyStorage + Capabilities.EnergyStorage.BLOCK）。
//!
//! 原版每个方块实体按“从哪一面问”交出一个 IEnergyStorage；这里按方块种类分派。`side` = 被问的那一面
//! （邻居在 p + vec(d) 时，问它用 opposite(d)，和 BlockCapabilityCache.create(.., pos.relative(d), d.getOpposite()) 一样）。

use super::{Tk, Volt, tk};
use crate::place::Edits;
use glam::IVec3;
use world::blocks::DIR_NAMES;

/// 这一面能做什么（canReceive / canExtract / IActiveEnergySource）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cap {
    pub receive: bool,
    pub extract: bool,
    /// 自己往外推的（电容的输出面）：接线器不去拉它。
    pub active: bool,
}

/// IEServerConfig.Machines.CapacitorConfig：(容量, 进, 出)。
pub fn capacitor(volt: Volt, creative: bool) -> (i64, i32, i32) {
    if creative {
        return (i32::MAX as i64, i32::MAX, i32::MAX);
    }
    match volt {
        Volt::Lv => (100_000, 256, 256),
        Volt::Mv => (1_000_000, 1024, 1024),
        Volt::Hv => (4_000_000, 4096, 4096),
    }
}

/// 拆开的方块是第几格（part）。
pub(crate) fn part(id: world::BlockId) -> u8 {
    world::blocks::reg().get(id, "part").and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// 可配置面这一面的设置：0 none、1 in、2 out（IEEnums.IOSideConfig）。
pub fn side_config(id: world::BlockId, side: usize) -> u8 {
    match world::blocks::reg().get(id, DIR_NAMES[side]) {
        Some("in") => 1,
        Some("out") => 2,
        _ => 0,
    }
}

impl Edits<'_> {
    /// 避雷针的能量口（ActiveEnergyStorage：只出不进）：是就给主方块。
    fn rod_port(&self, p: IVec3, id: world::BlockId) -> Option<IVec3> {
        if super::machine::mb_of(id) != Some(super::machine::Mb::LightningRod) {
            return None;
        }
        let (m, here) = self.mb_master(p, id)?;
        super::lightning::is_port(here).then_some(m)
    }

    /// 这一面有没有能量接口。
    pub fn fe_cap(&self, p: IVec3, side: usize) -> Option<Cap> {
        let id = self.get(p);
        // 通用机械：按面配置（EnergyCompatUtils 包一层 FE）；自己往外送的面算 active
        if let Tk::Mek(_) = tk(id) {
            return self.mek_energy_side(p, side).map(|(i, o)| Cap { receive: i, extract: o, active: o });
        }
        if self.rod_port(p, id).is_some() {
            return Some(Cap { receive: false, extract: true, active: true });
        }
        // 多方块机器的电口（AveragingEnergyStorage：能进能出）
        if self.mb_energy_port(p, id).is_some() {
            return Some(Cap { receive: true, extract: true, active: false });
        }
        // 柴油发电机 (0..3,1,4) 的顶面：NullEnergyStorage（自己往外推）
        if super::machine::mb_of(id) == Some(super::machine::Mb::DieselGenerator)
            && let Some((m, here)) = self.mb_master(p, id)
            && super::diesel::ENERGY_PORTS.contains(&here)
            && self.mb_dir(m, id, IVec3::Y) == Some(side)
        {
            return Some(Cap { receive: false, extract: false, active: true });
        }
        match tk(id) {
            // EnergyConnectorBlockEntity.registerCapabilities：只有贴着的那面，中继器没有
            Tk::Conn { relay: false, .. } if side == crate::place::facing_of(id) => Some(Cap { receive: true, extract: true, active: false }),
            // GasGeneratorTileEntity：朝向那面的 MutableEnergyStorage
            Tk::GasGen if side == crate::place::facing_of(id) => Some(Cap { receive: true, extract: true, active: false }),
            Tk::Capacitor { .. } => {
                let c = side_config(id, side);
                Some(Cap { receive: c == 1, extract: c == 2, active: true })
            }
            // BlastFurnacePreheaterBlockEntity.isEnergyPort：最上面那格
            Tk::Preheater if part(id) == 2 => Some(Cap { receive: true, extract: false, active: false }),
            // SampleDrillBlockEntity.registerCapabilities：最下面那格的四个侧面
            Tk::SampleDrill if part(id) == 0 && crate::place::horizontal(side) => Some(Cap { receive: true, extract: false, active: false }),
            // NullEnergyStorage（自己往外推）
            Tk::Dynamo | Tk::Thermo => Some(Cap { receive: false, extract: false, active: true }),
            // makeEnergyInput：每一面都能进
            Tk::Heater | Tk::Charger => Some(Cap { receive: true, extract: false, active: false }),
            // FluidPumpBlockEntity.isEnergyPort：上面那格
            Tk::Pump if crate::place::on(id, "multiblockslave") => Some(Cap { receive: true, extract: false, active: false }),
            // CircuitTableBlockEntity.isEnergyPort：占位那一半
            Tk::CircuitTable if crate::place::on(id, "multiblockslave") => Some(Cap { receive: true, extract: false, active: false }),
            // ClocheBlockEntity.isEnergyPort：最下面、最上面那格
            Tk::Cloche if part(id) != 1 => Some(Cap { receive: true, extract: false, active: false }),
            // ElectromagnetBlockEntity.isEnergyPort：除了正面
            Tk::Electromagnet if side != crate::place::facing_of(id) => Some(Cap { receive: true, extract: false, active: false }),
            _ => None,
        }
    }

    /// IEnergyStorage.receiveEnergy。
    pub fn fe_receive(&mut self, p: IVec3, side: usize, amount: i32, simulate: bool) -> i32 {
        let amount = amount.max(0);
        let id = self.get(p);
        if let Tk::Mek(_) = tk(id) {
            let j = super::mek::fe_to_j(amount as i64);
            let left = self.mek_insert_energy(p, side, j, !simulate);
            return super::mek::j_to_fe(j - left).min(amount as i64) as i32;
        }
        if let Some((m, cap)) = self.mb_energy_port(p, id) {
            return self.mb_receive(m, cap, amount, simulate);
        }
        match tk(id) {
            Tk::Conn { relay: false, .. } if side == crate::place::facing_of(id) => self.conn_receive(p, amount, simulate),
            Tk::Electromagnet if side != crate::place::facing_of(id) => self.magnet_receive(p, amount, simulate),
            Tk::GasGen if side == crate::place::facing_of(id) => self.gasgen_receive(p, amount, simulate),
            Tk::Capacitor { volt, creative } => {
                if side_config(id, side) != 1 {
                    return 0;
                }
                if creative {
                    return amount;
                }
                let (cap, max_in, _) = capacitor(volt, creative);
                let t = self.tech(p);
                let got = (cap - t.energy).min(amount.min(max_in) as i64).max(0);
                if !simulate {
                    t.energy += got;
                }
                got as i32
            }
            Tk::SampleDrill if part(id) == 0 && crate::place::horizontal(side) => {
                let t = self.tech(p);
                let got = (super::excavator::DRILL_ENERGY - t.energy).min(amount as i64).max(0);
                if !simulate {
                    t.energy += got;
                }
                got as i32
            }
            // MutableEnergyStorage(32000, 256)
            Tk::Heater => {
                let t = self.tech(p);
                let got = (super::power::HEATER_CAP - t.energy).min(amount.min(super::power::HEATER_IO) as i64).max(0);
                if !simulate {
                    t.energy += got;
                }
                got as i32
            }
            // AveragingEnergyStorage(32000)
            Tk::Charger => {
                let t = self.tech(p);
                let got = (super::power::CHARGER_CAP - t.energy).min(amount as i64).max(0);
                if !simulate {
                    t.energy += got;
                    t.avg[2] += amount;
                }
                got as i32
            }
            // MutableEnergyStorage(8000)，存在下面那格
            Tk::Pump if crate::place::on(id, "multiblockslave") => {
                let Some(m) = self.pump_master(p) else { return 0 };
                let t = self.tech(m);
                let got = (super::pipes::PUMP_ENERGY - t.energy).min(amount as i64).max(0);
                if !simulate {
                    t.energy += got;
                }
                got as i32
            }
            Tk::CircuitTable if crate::place::on(id, "multiblockslave") => self.table_receive(p, amount, simulate),
            Tk::Cloche => self.cloche_receive(p, id, amount, simulate),
            Tk::Preheater if part(id) == 2 => {
                let t = self.tech(p - IVec3::Y * 2);
                let got = (super::machine::PREHEATER_CAP - t.energy).min(amount as i64).max(0);
                if !simulate {
                    t.energy += got;
                }
                got as i32
            }
            _ => 0,
        }
    }

    /// IEnergyStorage.extractEnergy。
    pub fn fe_extract(&mut self, p: IVec3, side: usize, amount: i32, simulate: bool) -> i32 {
        let amount = amount.max(0);
        let id = self.get(p);
        if let Tk::Mek(_) = tk(id) {
            // 只拿整 FE 的那部分焦耳
            let j = super::mek::fe_to_j(amount as i64);
            let got = self.mek_extract_energy(p, side, j, false);
            let fe = super::mek::j_to_fe(got);
            if !simulate && fe > 0 {
                self.mek_extract_energy(p, side, super::mek::fe_to_j(fe), true);
            }
            return fe as i32;
        }
        if let Some(m) = self.rod_port(p, id) {
            let t = self.tech(m);
            let got = t.energy.min(amount as i64).max(0);
            if !simulate {
                t.energy -= got;
            }
            return got as i32;
        }
        if let Some((m, _)) = self.mb_energy_port(p, id) {
            return self.mb_extract(m, amount, simulate);
        }
        match tk(id) {
            Tk::Conn { relay: false, .. } if side == crate::place::facing_of(id) => self.conn_extract(p, amount, simulate),
            Tk::GasGen if side == crate::place::facing_of(id) => self.gasgen_take(p, amount, simulate),
            Tk::Capacitor { volt, creative } => {
                if side_config(id, side) != 2 {
                    return 0;
                }
                if creative {
                    return amount;
                }
                let (_, _, max_out) = capacitor(volt, creative);
                let t = self.tech(p);
                let got = t.energy.min(amount.min(max_out) as i64).max(0);
                if !simulate {
                    t.energy -= got;
                }
                got as i32
            }
            _ => 0,
        }
    }

    /// getEnergyStored / getMaxEnergyStored。
    pub fn fe_stored(&self, p: IVec3) -> (i64, i64) {
        let id = self.get(p);
        if let Tk::Mek(_) = tk(id) {
            let cap = self.mek_max_energy(p);
            return (super::mek::j_to_fe(self.mek_ref(p).map_or(0, |m| m.energy)), super::mek::j_to_fe(cap));
        }
        if let Some(m) = self.rod_port(p, id) {
            return (self.tech_ref(m).map_or(0, |t| t.energy), super::lightning::OUTPUT);
        }
        if let Some((m, cap)) = self.mb_energy_port(p, id) {
            return (self.tech_ref(m).map_or(0, |t| t.energy), cap);
        }
        match tk(id) {
            Tk::Capacitor { volt, creative } => {
                let cap = capacitor(volt, creative).0;
                if creative { (cap, cap) } else { (self.lv.entities.get(&p).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.energy), cap) }
            }
            Tk::Preheater => {
                let m = p - IVec3::Y * part(id) as i32;
                (self.tech_ref(m).map_or(0, |t| t.energy), super::machine::PREHEATER_CAP)
            }
            Tk::SampleDrill => {
                let m = p - IVec3::Y * part(id) as i32;
                (self.tech_ref(m).map_or(0, |t| t.energy), super::excavator::DRILL_ENERGY)
            }
            Tk::Heater => (self.tech_ref(p).map_or(0, |t| t.energy), super::power::HEATER_CAP),
            Tk::Charger => (self.tech_ref(p).map_or(0, |t| t.energy), super::power::CHARGER_CAP),
            Tk::Pump => (self.pump_master(p).and_then(|m| self.tech_ref(m)).map_or(0, |t| t.energy), super::pipes::PUMP_ENERGY),
            Tk::CircuitTable => (self.tech_ref(Self::desk_master(id, p)).map_or(0, |t| t.energy), super::logic::TABLE_ENERGY),
            Tk::Cloche => (self.tech_ref(self.cloche_master(p, id)).map_or(0, |t| t.energy), super::cloche::ENERGY),
            Tk::Electromagnet => (self.tech_ref(p).map_or(0, |t| t.energy), super::magnet::CAPACITY),
            Tk::GasGen => (self.tech_ref(p).map_or(0, |t| t.energy), super::ipsmall::GEN_STORAGE),
            _ => (0, 0),
        }
    }

    /// 方块实体里的科技数据（没有就建）。
    pub fn tech(&mut self, p: IVec3) -> &mut super::Tech {
        self.entity(p).tech.get_or_insert_with(Default::default)
    }

    pub(crate) fn tech_ref(&self, p: IVec3) -> Option<&super::Tech> {
        self.lv.entities.get(&p).and_then(|b| b.tech.as_deref())
    }
}
