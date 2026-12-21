//! 自动工作台（AutoWorkbenchLogic）：放一张工程师蓝图、选一样东西，每 16 刻从 16 格原料里扣一份，
//! 在机器上面走一遍（MultiblockProcessInWorld，180 刻、23040 电），做好从右边 (3,1,1) 吐出去。
//! 格子：0 蓝图（只放 1 张），1..17 原料。电 32000。
//! tech.v[0] = 在干活，v[1] = 选中的配方 + 1（0 = 没选，原版 selectedRecipe = -1），v[7] = 红石反相。

use super::machine::Mb;
use super::process::Proc;
use super::workbench::{self as wb, BLUEPRINT};
use crate::item::Slot;
use crate::place::Edits;
use glam::IVec3;
use world::BlockId;

pub const SLOTS: usize = 17;
pub const ENERGY: i64 = 32000;
/// 原料口 (0,1,2)（哪一面都行，只进 1..17）、电口 (0,1,2) 顶面、红石口 (1,0,2)。
pub const INPUT: IVec3 = IVec3::new(0, 1, 2);
/// 往 (3,1,1) 那一格的 RIGHT 面送。
pub const OUTPUT: (IVec3, IVec3) = (IVec3::new(3, 1, 1), IVec3::NEG_X);
/// MultiblockProcessInWorld 的 transformationPoint（过了这一段显示成产物）。
pub const TRANSFORM: f32 = 0.78;

impl Edits<'_> {
    pub(crate) fn auto_workbench_tick(&mut self, m: IVec3, id: BlockId) {
        let k = Mb::AutoWorkbench;
        let on = self.mb_rs_enabled(m, id, k.rs_ports());
        let active = self.proc_tick(m, id, k, on);
        let t = self.tech(m);
        if (t.v[0] != 0) != active {
            t.v[0] = active as i32;
            self.lv.mark(m);
        }
        if self.lv.time % 16 != 0 || !on {
            return;
        }
        let items = &self.lv.entities[&m].items;
        let Some(cat) = items[0].as_ref().and_then(wb::category) else { return };
        let sel = self.tech(m).v[1] - 1;
        let rs = wb::recipes(cat);
        let Some(&r) = usize::try_from(sel).ok().and_then(|s| rs.get(s)) else { return };
        let bp = &BLUEPRINT[r];
        let mut query: Vec<Slot> = self.lv.entities[&m].items[1..SLOTS].to_vec();
        if wb::max_crafted(bp, &query) == 0 || !self.proc_add(m, k, Proc::in_world(r as i32, Vec::new()), true, false) {
            return;
        }
        let used = wb::consume(bp, &mut query, 1);
        self.proc_add(m, k, Proc::in_world(r as i32, used), false, false);
        self.entity(m).items[1..SLOTS].copy_from_slice(&query);
        self.lv.mark(m);
    }

    /// 界面上点了第 i 个配方（点已经选中的 = 取消）。
    pub fn auto_workbench_select(&mut self, m: IVec3, i: usize) {
        let t = self.tech(m);
        t.v[1] = if t.v[1] == i as i32 + 1 { 0 } else { i as i32 + 1 };
        self.lv.mark(m);
    }
}
