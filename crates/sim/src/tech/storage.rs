//! 筒仓（SiloLogic）和金属储罐（SheetmetalTankLogic）。
//!
//! 筒仓：只装一种东西，最多 41472 个。主方块第 0 格放那样东西（1 个当样子），数量存 tech.v[0]。
//! 上下两个口（底 (1,0,1)、顶 (1,6,1)，哪一面都行）能塞能抽；有红石信号时每 8 刻往底下那格塞 1 个。
//! 储罐：512000mB。底 (1,0,1) 能灌能抽、顶 (1,4,1) 只能灌；有红石信号时每刻往底下灌最多 1000。
//! 两个都是 RSState.disabledByDefault（v[7] 开始是 1，螺丝刀能反过来）。
//!
//! 原版的输出口按 RelativeBlockFace.offsetRelative(OUTPUT_POS, -1) 算：水平四个都落在机器里面（那里没有接口），
//! 实际只有 UP 那个 —— 底下中间那一格的顶面。

use super::machine::Mb;
use crate::item::{Slot, Stack};
use crate::place::{Edits, UP};
use glam::IVec3;
use world::BlockId;

pub const SILO_MAX: i32 = 41472;
pub const TANK_CAP: i32 = 512000;
/// 底部中间（筒仓 OUTPUT_POS、储罐 IO_POS），也是红石口。
pub const BOTTOM: IVec3 = IVec3::new(1, 0, 1);
pub const SILO_TOP: IVec3 = IVec3::new(1, 6, 1);
pub const TANK_TOP: IVec3 = IVec3::new(1, 4, 1);

impl Edits<'_> {
    /// 底下那一格（往它的顶面送）。
    fn below_out(&self, m: IVec3, id: BlockId) -> Option<IVec3> {
        self.mb_abs(m, id, BOTTOM - IVec3::Y)
    }

    pub(crate) fn silo_tick(&mut self, m: IVec3, id: BlockId) {
        let Some(ident) = self.lv.entities.get(&m).and_then(|b| b.items.first().cloned().flatten()) else { return };
        if self.tech(m).v[0] <= 0 || self.lv.time % 8 != 0 || !self.mb_rs_enabled(m, id, Mb::Silo.rs_ports()) {
            return;
        }
        let Some(q) = self.below_out(m, id) else { return };
        if !self.is_container(q) {
            return;
        }
        if self.put_into(q, UP, Stack { count: 1, ..ident }).is_none() {
            let t = self.tech(m);
            t.v[0] -= 1;
            if t.v[0] <= 0 {
                self.entity(m).items[0] = None;
            }
            self.lv.mark(m);
        }
    }

    /// InventoryHandler.insertItem（第 0 格）：同样的东西才收，收到满为止。返回没收下的。
    pub fn silo_insert(&mut self, m: IVec3, s: Stack) -> Slot {
        let n = self.tech(m).v[0];
        let ident = self.lv.entities.get(&m).and_then(|b| b.items.first().cloned().flatten());
        let space = SILO_MAX - n;
        if space < 1 || ident.clone().is_some_and(|i| !i.same(&s)) {
            return Some(s);
        }
        let took = space.min(s.count as i32);
        self.tech(m).v[0] += took;
        if ident.is_none() {
            let be = self.entity(m);
            be.items.resize(be.items.len().max(1), None);
            be.items[0] = Some(Stack { count: 1, ..s.clone() });
        }
        self.lv.mark(m);
        s.with(s.count - took as u8)
    }

    /// InventoryHandler.extractItem（第 1 格）：最多一组。`take` = false 只看看。
    pub(crate) fn silo_extract(&mut self, m: IVec3, amount: i32, take: bool) -> Slot {
        let n = self.tech(m).v[0];
        let ident = self.lv.entities.get(&m).and_then(|b| b.items.first().cloned().flatten())?;
        if n < 1 || amount < 1 {
            return None;
        }
        let got = n.min(amount).min(ident.max() as i32);
        if take {
            let t = self.tech(m);
            t.v[0] -= got;
            if t.v[0] <= 0 {
                self.entity(m).items[0] = None;
            }
            self.lv.mark(m);
        }
        Some(Stack { count: got as u8, ..ident })
    }

    /// dropExtraItems：整组整组地掉，再掉零头。
    pub(crate) fn silo_spill(&self, m: IVec3) -> Vec<Stack> {
        let Some(be) = self.lv.entities.get(&m) else { return Vec::new() };
        let (Some(ident), Some(t)) = (be.items.first().cloned().flatten(), be.tech.as_ref()) else { return Vec::new() };
        let max = ident.max() as i32;
        let mut out = vec![Stack { count: ident.max(), ..ident.clone() }; (t.v[0] / max).max(0) as usize];
        if t.v[0] % max > 0 {
            out.push(Stack { count: (t.v[0] % max) as u8, ..ident });
        }
        out
    }

    pub(crate) fn tank_tick(&mut self, m: IVec3, id: BlockId) {
        if self.tech(m).tanks[0].is_empty() || !self.mb_rs_enabled(m, id, Mb::Tank.rs_ports()) {
            return;
        }
        let Some(q) = self.below_out(m, id) else { return };
        let out = self.tech(m).tanks[0].stack();
        let out = super::fluid::Fs::new(out.fluid, out.amount.min(1000));
        let accepted = self.fluid_fill(q, UP, out, false);
        if accepted > 0 {
            let got = self.fluid_fill(q, UP, super::fluid::Fs::new(out.fluid, out.amount.min(accepted)), true);
            self.tech(m).tanks[0].drain(got, true);
            self.lv.mark(m);
        }
    }

    /// 漏斗从筒仓抽（只有筒仓走这条；别的机器按格子抽）。None = 不是筒仓的口。
    pub(crate) fn mb_pull(&mut self, p: IVec3, take: bool) -> Option<Slot> {
        let id = self.get(p);
        if super::machine::mb_of(id) != Some(Mb::Silo) {
            return None;
        }
        let (m, here) = self.mb_master(p, id)?;
        if here != BOTTOM && here != SILO_TOP {
            return None;
        }
        self.mb_prepare(m, Mb::Silo);
        Some(self.silo_extract(m, 1, take))
    }
}
