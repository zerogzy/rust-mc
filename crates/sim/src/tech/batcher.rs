//! 计量分配器（ItemBatcherBlockEntity）、旋转台（TurntableBlockEntity）。
//!
//! 计量分配器：items[0..9] = 过滤（幽灵格，数量 = 一批多少），items[9..18] = 缓冲；
//! 只从背面收、只收和那一格过滤同样的东西；每 8 刻（没红石）往正面送一批。
//! v[0] = 模式（0 全部满足才送 ALL、1 哪格满足送哪格 SINGLE；原版默认 ALL），ext[0..9] = 各格的红石颜色（染料编号）。
//! 捆绑红石：同一颜色的格子都满了，那一路给 15。
//!
//! 旋转台：v[0] = 四个方向各转多少（每个 2 位：1 顺时针 90、2 转 180、3 逆时针 90，0 当 1），v[1] = 四个方向上次有没有红石。

use super::sorter::ORIG;
use super::{Tk, tk};
use crate::item::{Slot, Stack};
use crate::place::{Edits, vec};
use glam::IVec3;
use world::blocks::{opposite, reg};

pub const SLOTS: usize = 18;
const N: usize = 9;

/// 原版 3D 编号（下 0 上 1 北 2 南 3 西 4 东 5）。
fn data3d(d: usize) -> usize {
    ORIG.iter().position(|&x| x == d).unwrap_or(0)
}

fn axis(d: usize) -> usize {
    d / 2
}

fn positive(d: usize) -> bool {
    matches!(d, crate::place::E | crate::place::UP | crate::place::S)
}

/// ItemUtils.isSameIgnoreDurability
fn same(a: &Stack, b: &Stack) -> bool {
    a.id == b.id
}

/// TurntableBlockEntity.getRotationDirectionIndexFromFacing
fn turn_index(side: usize, facing: usize) -> usize {
    const MAP: [usize; 5] = [0, 2, 1, 3, 1];
    let mut i = data3d(side);
    if data3d(facing) < i {
        i -= 2;
    }
    if i >= 2 && positive(facing) != (axis(facing) == axis(crate::place::S)) {
        i += 1;
    }
    MAP[i.min(4)]
}

/// getRotationFromSide（客户端画锤子箭头用）：0 不转、1 顺 90、2 180、3 逆 90。`v0` = 方块实体 v0。
pub fn turntable_rot(id: world::BlockId, v0: i32, side: usize) -> i32 {
    let f = crate::place::facing_of(id);
    if axis(side) == axis(f) {
        return 0;
    }
    let r = v0 >> (2 * turn_index(side, f)) & 3;
    if r == 0 { 1 } else { r }
}

impl Edits<'_> {
    fn batcher_facing(&self, p: IVec3) -> usize {
        crate::place::facing_of(self.get(p))
    }

    fn batcher_slot(&self, p: IVec3, k: usize) -> Slot {
        self.lv.entities.get(&p).and_then(|b| b.items.get(k).copied().flatten())
    }

    /// isFilterMatched：缓冲格和过滤同样、够数。
    fn batcher_matched(&self, p: IVec3, i: usize) -> bool {
        match (self.batcher_slot(p, i), self.batcher_slot(p, N + i)) {
            (Some(f), Some(b)) => same(&f, &b) && b.count >= f.count,
            _ => false,
        }
    }

    /// IEInventoryHandler（只收、从背面）：放进和过滤同样的缓冲格。返回剩下的。
    pub(crate) fn batcher_insert(&mut self, p: IVec3, side: usize, s: Stack) -> Slot {
        if side != opposite(self.batcher_facing(p)) {
            return Some(s);
        }
        let mut left = Some(s);
        for i in 0..N {
            let Some(cur) = left else { break };
            let Some(f) = self.batcher_slot(p, i) else { continue };
            if !same(&f, &cur) {
                continue;
            }
            let b = self.batcher_slot(p, N + i);
            let max = 64.min(crate::item::max_stack(cur.id));
            let have = match b {
                Some(b) if b.id == cur.id && b.tag == cur.tag => b.count,
                Some(_) => continue,
                None => 0,
            };
            let n = cur.count.min(max.saturating_sub(have));
            if n == 0 {
                continue;
            }
            self.entity(p).items[N + i] = Some(Stack { count: have + n, ..cur });
            left = cur.with(cur.count - n);
        }
        if left.map(|x| x.count) != Some(s.count) {
            self.inventory_changed(p);
        }
        left
    }

    /// tickServer：每 8 刻、没红石，往正面送。
    pub(crate) fn batcher_tick(&mut self, p: IVec3) {
        if self.lv.time % 8 != 0 || self.powered(p) {
            return;
        }
        let f = self.batcher_facing(p);
        let q = p + vec(f);
        if !self.is_container(q) {
            return;
        }
        let all = self.tech_ref(p).map_or(0, |t| t.v[0]) == 0;
        if all && (0..N).any(|i| self.batcher_slot(p, i).is_some() && !self.batcher_matched(p, i)) {
            return;
        }
        let mut sent = false;
        for i in 0..N {
            let Some(fs) = self.batcher_slot(p, i) else { continue };
            if !all && !self.batcher_matched(p, i) {
                continue;
            }
            let Some(out) = self.batcher_slot(p, N + i) else { continue };
            let left = self.put_into(q, opposite(f), Stack { count: fs.count, ..out });
            let moved = fs.count - left.map_or(0, |x| x.count);
            self.entity(p).items[N + i] = out.with(out.count.saturating_sub(moved));
            sent = true;
        }
        if sent {
            self.batcher_changed(p);
        }
    }

    /// calculateRedstoneOutputs：同一颜色的格子都满足 → 那一路 15。
    pub(crate) fn batcher_bundle(&self, p: IVec3) -> [u8; 16] {
        let mut st: [Option<bool>; 16] = [None; 16];
        let ext = self.tech_ref(p).map_or(&[][..], |t| &t.ext[..]);
        for i in 0..N {
            if self.batcher_slot(p, i).is_none() {
                continue;
            }
            let c = ext.get(i).copied().unwrap_or(0).clamp(0, 15) as usize;
            let m = self.batcher_matched(p, i);
            st[c] = Some(st[c].map_or(m, |x| x && m));
        }
        st.map(|x| if x == Some(true) { 15 } else { 0 })
    }

    /// markDirty：贴着的捆绑接线器重算。
    pub(crate) fn batcher_changed(&mut self, p: IVec3) {
        for d in 0..6 {
            self.rs_refresh(p + vec(d));
        }
    }

    /// 界面：模式（0 ALL、1 SINGLE）。
    pub fn batcher_set_mode(&mut self, p: IVec3, single: bool) {
        if tk(self.get(p)) == Tk::Batcher {
            self.tech(p).v[0] = single as i32;
            self.batcher_changed(p);
        }
    }

    /// 界面：第 i 格的红石颜色。
    pub fn batcher_set_color(&mut self, p: IVec3, i: usize, dye: i32) {
        if i < N && tk(self.get(p)) == Tk::Batcher {
            let t = self.tech(p);
            t.ext.resize(N, 0);
            t.ext[i] = dye.rem_euclid(16);
            self.batcher_changed(p);
        }
    }

    // ---------------- 旋转台 ----------------

    fn turn_rot(&self, p: IVec3, i: usize) -> i32 {
        let r = self.tech_ref(p).map_or(0, |t| t.v[0]) >> (2 * i) & 3;
        if r == 0 { 1 } else { r }
    }

    /// 某一面对应的转法（getRotationFromSide；和朝向同轴 = 不转 0）。
    pub fn turntable_rotation(&self, p: IVec3, side: usize) -> i32 {
        let f = crate::place::facing_of(self.get(p));
        if axis(side) == axis(f) { 0 } else { self.turn_rot(p, turn_index(side, f)) }
    }

    /// onNeighborBlockChange：侧面红石上升沿 → 转正面那格。
    pub(crate) fn turntable_neighbor(&mut self, p: IVec3) {
        let f = crate::place::facing_of(self.get(p));
        for d in 0..6 {
            if axis(d) == axis(f) {
                continue;
            }
            let r = self.emitted(p + vec(d), d) > 0;
            let i = turn_index(d, f);
            let bits = self.tech_ref(p).map_or(0, |t| t.v[1]);
            if r == (bits >> i & 1 != 0) {
                continue;
            }
            self.tech(p).v[1] = bits ^ (1 << i);
            if r {
                let rot = self.turn_rot(p, i);
                self.rotate_block(p + vec(f), rot);
            }
        }
    }

    /// RotationUtil.rotateBlock：照原版 rotate 转（双箱不转）。
    pub(crate) fn rotate_block(&mut self, q: IVec3, quarter: i32) -> bool {
        let id = self.get(q);
        if crate::level::kind(id) == crate::level::Kind::Chest && !reg().is(id, "type", "single") {
            return false;
        }
        let s = world::turn::rotate_state(id, quarter);
        if s == id || !self.survives(s, q) {
            return false;
        }
        self.set(q, s);
        true
    }

    /// hammerUseSide：潜行点侧面 = 那面的转法换下一个（90 → 180 → 逆 90 → 90）。
    pub(crate) fn turntable_hammer(&mut self, p: IVec3, side: usize) -> bool {
        let f = crate::place::facing_of(self.get(p));
        if axis(side) == axis(f) {
            return false;
        }
        let i = turn_index(side, f);
        let r = self.turn_rot(p, i) % 3 + 1;
        let t = self.tech(p);
        t.v[0] = t.v[0] & !(3 << (2 * i)) | r << (2 * i);
        self.lv.mark(p);
        true
    }
}
