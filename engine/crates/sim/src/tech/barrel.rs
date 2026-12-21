//! 木桶 / 金属桶（WoodenBarrelBlockEntity / MetalBarrelBlockEntity）。
//!
//! 12000mB 一个罐（tech.tanks[0]）。只有上下两面能改（属性 up / down：none / in / out），默认顶进底出。
//! 每刻往“出”的那面（先上后下）的邻居灌最多 1000；金属桶有红石信号时不往外灌。
//! 木桶不收气体、不收 ≥573K 的流体。打掉带着里面的流体（GENERIC_FLUID）。

use super::fluid::{self, Fs, Tank};
use super::{ItemData, Tk, tk};
use crate::item::Stack;
use crate::place::{DOWN, Edits, UP, vec, with};
use world::blocks::opposite;
use world::blocks::DIR_NAMES;
use crate::uses::Hand;
use glam::IVec3;
use world::BlockId;
use world::blocks::reg;

pub const BARREL_CAP: i32 = 12000;

/// isFluidValid：木桶不收气体、不收太烫的。
pub fn barrel_accepts(metal: bool, f: u16) -> bool {
    f != 0 && (metal || (!fluid::gaseous(f) && fluid::temperature(f) < 573))
}

impl Edits<'_> {
    fn barrel_tank(&mut self, p: IVec3) -> &mut Tank {
        let t = self.tech(p);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
        &mut t.tanks[0]
    }

    /// 这一面的设置（0 = 不通，1 = 进，2 = 出）；侧面永远不通。
    fn barrel_side(id: BlockId, side: usize) -> u8 {
        if side == UP || side == DOWN { super::fe::side_config(id, side) } else { 0 }
    }

    /// SidedFluidHandler.fill
    pub(crate) fn barrel_fill(&mut self, p: IVec3, side: Option<usize>, f: Fs, exec: bool) -> i32 {
        let id = self.get(p);
        let Tk::Barrel { metal } = tk(id) else { return 0 };
        if side.is_some_and(|s| Self::barrel_side(id, s) != 1) || !barrel_accepts(metal, f.fluid) {
            return 0;
        }
        let n = self.barrel_tank(p).fill(f, BARREL_CAP, exec);
        if n > 0 && exec {
            self.lv.mark(p);
        }
        n
    }

    /// SidedFluidHandler.drain
    pub(crate) fn barrel_drain(&mut self, p: IVec3, side: Option<usize>, max: i32, exec: bool) -> Fs {
        let id = self.get(p);
        if side.is_some_and(|s| Self::barrel_side(id, s) != 2) {
            return Fs::default();
        }
        let f = self.barrel_tank(p).drain(max, exec);
        if !f.is_empty() && exec {
            self.lv.mark(p);
        }
        f
    }

    /// tickServer：往“出”的面灌（金属桶有红石信号就不灌）。
    pub(crate) fn barrel_tick(&mut self, p: IVec3, id: BlockId, metal: bool) {
        if metal && self.powered(p) {
            return;
        }
        for side in [UP, DOWN] {
            let have = self.barrel_tank(p).stack();
            if have.is_empty() || Self::barrel_side(id, side) != 2 {
                continue;
            }
            let q = p + vec(side);
            let out = Fs::new(have.fluid, have.amount.min(1000));
            let accepted = self.fluid_fill(q, opposite(side), out, false);
            if accepted > 0 {
                let got = self.barrel_tank(p).drain(accepted, true);
                let took = self.fluid_fill(q, opposite(side), got, true);
                // 没收下的放回去（原版直接丢掉差额，正常不会有差额）
                if took < got.amount {
                    self.barrel_tank(p).fill(Fs::new(got.fluid, got.amount - took), BARREL_CAP, true);
                }
                self.lv.mark(p);
            }
        }
    }

    /// interact：木桶先挡气体和太烫的；然后 FluidUtils.interactWithFluidHandler。
    pub(crate) fn barrel_use(&mut self, p: IVec3, metal: bool, h: &mut Hand) -> Option<bool> {
        let held = (*h.held)?;
        if !metal && let Some(f) = fluid::bucket_fluid(held.id) {
            if fluid::gaseous(f) {
                h.say = Some(("chat.immersiveengineering.info.noGasAllowed", Vec::new()));
                return Some(false);
            }
            if fluid::temperature(f) >= 573 {
                h.say = Some(("chat.immersiveengineering.info.tooHot", Vec::new()));
                return Some(false);
            }
        }
        let t = self.barrel_tank(p);
        if fluid::bucket_use(t, BARREL_CAP, h, true, true) {
            self.lv.mark(p);
            return Some(true);
        }
        None
    }

    /// toggleSide：只有上下。
    pub(crate) fn barrel_hammer(&mut self, p: IVec3, face: usize) -> bool {
        if face != UP && face != DOWN {
            return false;
        }
        let id = self.get(p);
        let v = reg().get(id, DIR_NAMES[face]).unwrap_or("none");
        self.set(p, with(id, DIR_NAMES[face], super::ie::next_side(v)));
        true
    }

    /// getBlockEntityDrop：带着流体。
    pub(crate) fn barrel_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        let tank = self.tech_ref(p).and_then(|t| t.tanks.first().copied()).unwrap_or_default();
        let s = Stack::named(reg().block(id).name, 1)?;
        Some(vec![if tank.is_empty() { s } else { Stack { tag: super::data_tag(&ItemData::Fluid(tank)), ..s } }])
    }

    /// onBEPlaced
    pub(crate) fn barrel_placed(&mut self, p: IVec3, item: Stack) {
        if let Some(ItemData::Fluid(t)) = super::item_data(item.tag) {
            *self.barrel_tank(p) = *t;
        }
    }

    /// getComparatorInputOverride
    pub(crate) fn barrel_analog(&self, p: IVec3) -> u8 {
        let n = self.tech_ref(p).and_then(|t| t.tanks.first()).map_or(0, |t| t.amount);
        (15.0 * (n as f32 / BARREL_CAP as f32)) as u8
    }
}
