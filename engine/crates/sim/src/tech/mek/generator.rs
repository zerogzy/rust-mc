//! 太阳能发电机（TileEntitySolarGenerator，通用机械发电机里只留了这一台）。
//!
//! 格子：0 = 电池格 (143,35)（EnergyInventorySlot.drain，给物品充电），1、2 = 升级的进、出（只支持消音）。
//! 没有面配置：电从底面出（getEnergySides = BOTTOM），物品六面都只碰电池格。
//! TileEntityGenerator：能干活时每刻往出电面送 maxOutput（= 2 × 峰值产量）。
//! Mek.n：N_SEE = 看不看得见天、N_USED_ENERGY = 这一刻发了多少（界面“正在发电”）、GN_MAX_OUT = maxOutput。

use glam::IVec3;
use world::BlockId;

use super::{Cfg, SlotInfo, Trans, dt, rel};
use crate::item::Stack;
use crate::place::Edits;

pub const N_SEE: usize = 0;
pub const N_USED_ENERGY: usize = 2;
/// maxOutput（J/刻）。
pub const GN_MAX_OUT: usize = 8;
const GN_LEN: usize = 9;

/// 峰值产量 50 J/刻、存电 96 kJ。
pub const SOLAR_GEN: i64 = 50;
pub const SOLAR_CAP: i64 = 96_000;
/// 电池格在界面上的位置。
pub const CHARGE_AT: [f32; 2] = [143.0, 35.0];
pub const SLOTS: usize = 1;

pub const TRANS: [Trans; 2] = [Trans::Item, Trans::Energy];

/// 固定的“面配置”（forSide）：底面出电，物品各面都是电池格。
pub fn default_cfg(t: Trans) -> Cfg {
    match t {
        Trans::Energy => {
            let mut sides = [dt::NONE; 6];
            sides[rel::BOTTOM] = dt::OUTPUT;
            Cfg { sides, eject: false }
        }
        _ => Cfg { sides: [dt::ENERGY; 6], eject: false },
    }
}

pub fn slot_info(t: Trans, d: u8) -> Option<SlotInfo> {
    match t {
        Trans::Energy => (d == dt::OUTPUT).then(|| SlotInfo { input: false, output: true, slots: vec![0] }),
        Trans::Item => (d == dt::ENERGY).then(|| SlotInfo { input: true, output: true, slots: vec![0] }),
        _ => None,
    }
}

/// 电池格收不收（EnergyInventorySlot.drain 的 insertPredicate）。
pub fn charge_accepts(s: &Stack) -> bool {
    super::item_energy(s.name()).is_some()
}

/// 电池格的东西能不能拿走：充满了才放行。
pub fn charge_releases(s: &Stack) -> bool {
    super::item_energy(s.name()).is_none_or(|(cap, _)| super::storage::item_joules(s) >= cap)
}

/// SolarCheck 的 peakMultiplier：1 + 0.3 ×（0.8 − 温度）− 0.3 × 降水（能下雨的地方；咱们没有降水量，按 0.4）。
fn peak(temp: f32, rain: bool) -> f32 {
    1.0 + 0.3 * (0.8 - temp) - if rain { 0.3 * 0.4 } else { 0.0 }
}

impl Edits<'_> {
    fn gn_init(&mut self, p: IVec3) {
        let m = self.mek(p);
        if m.n.len() < GN_LEN {
            m.n.resize(GN_LEN, 0);
        }
        if m.n(GN_MAX_OUT) == 0 {
            m.set_n(GN_MAX_OUT, 2 * SOLAR_GEN);
        }
        let n = super::slots(super::Kind::Solar);
        if self.entity(p).items.len() < n {
            self.entity(p).items.resize(n, None);
        }
    }

    fn gn_needed(&self, p: IVec3) -> i64 {
        SOLAR_CAP - self.mek_ref(p).map_or(0, |m| m.energy)
    }

    /// EnergyInventorySlot.drainContainer：给电池格里的东西充电。
    pub(crate) fn mek_charge_slot(&mut self, p: IVec3, slot: usize) {
        let Some(s) = self.lv.entities.get(&p).and_then(|b| b.items.get(slot).copied().flatten()) else { return };
        let Some((icap, irate)) = super::item_energy(s.name()) else { return };
        if s.count != 1 {
            return;
        }
        let have = super::storage::item_joules(&s);
        let n = (icap - have).min(irate).min(self.mek(p).energy).max(0);
        if n > 0 {
            self.entity(p).items[slot] = Some(super::storage::with_joules(s, have + n));
            self.mek(p).energy -= n;
        }
    }

    /// TileEntityGenerator.onUpdateServer：能干活就往底面送电。
    fn gn_emit(&mut self, p: IVec3, id: BlockId) {
        if !self.mek_redstone_ok(p) {
            return;
        }
        let d = super::dir_of(super::facing(id), rel::BOTTOM);
        let amount = self.mek(p).energy.min(self.mek(p).n(GN_MAX_OUT));
        if amount > 0 {
            let sent = self.mek_emit_energy(p, &[d], amount);
            self.mek(p).energy -= sent;
        }
    }

    /// 天亮、这一格上面没有挡光的（canSeeSky）。
    fn gn_sees_sky(&self, q: IVec3) -> bool {
        self.lv.sky_darken() < 4 && self.world.roof(q.x, q.z) <= q.y + 1
    }

    /// WorldUtils.getSunBrightness(1)。
    pub fn sun_brightness(&self) -> f32 {
        let t = (self.lv.day / 24000.0 - 0.25).rem_euclid(1.0);
        let t = t + ((0.5 - (t * std::f64::consts::PI).cos() / 2.0) - t) / 3.0;
        let f1 = 1.0 - (1.0 - ((t * std::f64::consts::TAU).cos() * 2.0 + 0.2).clamp(0.0, 1.0));
        let [r, th] = self.lv.weather.levels(1.0);
        let f1 = f1 * (1.0 - r as f64 * 5.0 / 16.0) * (1.0 - th as f64 * 5.0 / 16.0);
        (f1 * 0.8 + 0.2) as f32
    }

    /// SolarCheck：(看得见天, peakMultiplier, generationMultiplier)。
    fn solar_check(&self, q: IVec3) -> (bool, f32, f32) {
        let cl = self.world.climate(q.x, q.z);
        let pk = peak(cl.at(q.y), cl.rain);
        let see = self.gn_sees_sky(q);
        let gm = if !see {
            0.0
        } else if cl.rain && self.lv.weather.is_raining() {
            pk * 0.2
        } else {
            pk
        };
        (see, pk, gm)
    }

    /// 走一刻（TileEntitySolarGenerator.onUpdateServer）。
    pub(crate) fn solar_tick(&mut self, p: IVec3, id: BlockId) {
        self.gn_init(p);
        self.gn_emit(p, id);
        let (see, peak, gm) = self.solar_check(p);
        self.mek(p).set_n(GN_MAX_OUT, 2 * (SOLAR_GEN as f32 * peak) as i64);
        self.mek_charge_slot(p, 0);
        let mut last = 0;
        let active = see && self.mek_redstone_ok(p) && self.gn_needed(p) > 0;
        if active {
            let prod = (SOLAR_GEN as f32 * (self.sun_brightness() * gm)) as i64;
            last = prod.min(self.gn_needed(p)).max(0);
            self.mek(p).energy += last;
        }
        self.mek_set_active(p, active, super::DEACTIVATE);
        let m = self.mek(p);
        m.set_n(N_SEE, see as i64);
        m.set_n(N_USED_ENERGY, last);
    }
}
