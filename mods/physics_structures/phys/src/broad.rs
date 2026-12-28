//! 宽相：哪些物体可能碰到。
//!
//! 世界划成 64 格一个的均匀网格。每个物体登记一个"胖包围盒"（实际包围盒再往外扩 FAT 格）覆盖到的网格；
//! 实际包围盒走出胖包围盒才重新登记，所以飞着的船大约每走 FAT 格才动一次哈希表。
//! 睡着的物体不动，登记也不动。
//!
//! 找配对只从醒着的物体出发：它覆盖的网格里的其他物体，实际包围盒（已经按速度和余量扩过）重叠才算一对。
//! 两个都睡着的物体不会配对，所以睡着的一堆船一点也不花时间。

use glam::{DVec3, IVec3};
use world::fast::Map;

/// 网格边长（格）。
const CELL: f64 = 64.0;
/// 胖包围盒比实际包围盒每边多几格。
const FAT: f64 = 4.0;

#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    pub lo: DVec3,
    pub hi: DVec3,
}

impl Aabb {
    #[inline]
    pub fn overlaps(&self, o: &Aabb) -> bool {
        self.lo.cmple(o.hi).all() && o.lo.cmple(self.hi).all()
    }

    #[inline]
    pub fn contains(&self, o: &Aabb) -> bool {
        self.lo.cmple(o.lo).all() && self.hi.cmpge(o.hi).all()
    }

    #[inline]
    fn cells(&self) -> (IVec3, IVec3) {
        ((self.lo / CELL).floor().as_ivec3(), (self.hi / CELL).floor().as_ivec3())
    }
}

#[derive(Default)]
pub struct Broad {
    cells: Map<IVec3, Vec<u32>>,
    /// 每个物体登记的胖包围盒（没登记 = None）。
    fat: Vec<Option<Aabb>>,
    /// 每个物体最近一次的实际包围盒（睡着的物体留着睡前那一次的）。
    pub tight: Vec<Option<Aabb>>,
}

impl Broad {
    /// 更新物体 i 的实际包围盒；走出胖包围盒就重新登记。
    pub fn update(&mut self, i: u32, b: Aabb) {
        let k = i as usize;
        if self.fat.len() <= k {
            self.fat.resize(k + 1, None);
            self.tight.resize(k + 1, None);
        }
        self.tight[k] = Some(b);
        if self.fat[k].is_some_and(|f| f.contains(&b)) {
            return;
        }
        let fat = Aabb { lo: b.lo - FAT, hi: b.hi + FAT };
        let (nlo, nhi) = fat.cells();
        if let Some(old) = self.fat[k] {
            let (olo, ohi) = old.cells();
            if (olo, ohi) == (nlo, nhi) {
                self.fat[k] = Some(fat);
                return;
            }
            self.unlink(i, olo, ohi);
        }
        for x in nlo.x..=nhi.x {
            for y in nlo.y..=nhi.y {
                for z in nlo.z..=nhi.z {
                    self.cells.entry(IVec3::new(x, y, z)).or_default().push(i);
                }
            }
        }
        self.fat[k] = Some(fat);
    }

    /// 物体删掉了。
    pub fn remove(&mut self, i: u32) {
        let k = i as usize;
        if let Some(old) = self.fat.get(k).copied().flatten() {
            let (lo, hi) = old.cells();
            self.unlink(i, lo, hi);
        }
        if k < self.fat.len() {
            self.fat[k] = None;
            self.tight[k] = None;
        }
    }

    fn unlink(&mut self, i: u32, lo: IVec3, hi: IVec3) {
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let c = IVec3::new(x, y, z);
                    if let Some(v) = self.cells.get_mut(&c) {
                        if let Some(p) = v.iter().position(|&j| j == i) {
                            v.swap_remove(p);
                        }
                        if v.is_empty() {
                            self.cells.remove(&c);
                        }
                    }
                }
            }
        }
    }

    /// 物体 i 的候选配对：它覆盖的网格里、实际包围盒和它重叠、并且 pick(j) 为真的物体。结果追加到 out（可能有重复）。
    pub fn query(&self, i: u32, pick: impl Fn(u32) -> bool, out: &mut Vec<(u32, u32)>) {
        let k = i as usize;
        let (Some(fat), Some(me)) = (self.fat[k], self.tight[k]) else { return };
        let (lo, hi) = fat.cells();
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let Some(v) = self.cells.get(&IVec3::new(x, y, z)) else { continue };
                    for &j in v {
                        if j != i && self.tight[j as usize].is_some_and(|t| t.overlaps(&me)) && pick(j) {
                            out.push((i.min(j), i.max(j)));
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(x: f64, size: f64) -> Aabb {
        Aabb { lo: DVec3::new(x, 0.0, 0.0), hi: DVec3::new(x + size, size, size) }
    }

    #[test]
    fn finds_overlaps_only() {
        let mut b = Broad::default();
        b.update(0, bx(0.0, 10.0));
        b.update(1, bx(9.0, 10.0));
        b.update(2, bx(100.0, 10.0));
        let mut out = Vec::new();
        for i in 0..3 {
            b.query(i, |_| true, &mut out);
        }
        out.sort();
        out.dedup();
        assert_eq!(out, vec![(0, 1)]);
        // 挪走再挪回来。
        b.update(1, bx(500.0, 10.0));
        out.clear();
        b.query(0, |_| true, &mut out);
        assert!(out.is_empty());
        b.remove(2);
        b.update(1, bx(101.0, 10.0));
        out.clear();
        b.query(1, |_| true, &mut out);
        assert!(out.is_empty());
    }
}
