//! 物体的方块格子：按 16³ 区段存（复用 `world::section::Section` 的调色板压缩），局部整数坐标，可以是负数。
//!
//! 除了方块本身，每个区段还记：
//! - 这个区段的质量累加（`MassSums`），整个物体的质量属性 = 各区段相加，改方块只动一个区段；
//! - 实心格子数，区段空了就删掉；
//! - 实心位图（4096 位，有质量的格子）；
//! - 碰撞位图（`Occ`：有碰撞 / 整格 / 4³ 小块），碰撞查询直接用它。
//!
//! 整个格子另外有一份膨胀位图（离碰撞格子 1、2、4 格以内的格子，和地形缓存一样），船对船检测时逐级筛用。
//! 改方块只把附近的区段记成"脏"，真要用时（这个物体出现在某个物体对里）才重算，所以改方块还是很快。

use crate::mass::MassSums;
use crate::shape::{self, Shape};
use crate::voxel::{Occ, Voxels};
use crate::props;
use glam::IVec3;
use world::fast::{Map, Set};
use world::section::Section;
use world::{AIR, BlockId};

pub struct Chunk {
    pub blocks: Section,
    pub mass: MassSums,
    pub solid: u32,
    /// 第 i 位 = 下标 i（`world::idx`）的格子有质量。
    pub bits: [u64; 64],
    pub occ: Occ,
}

impl Chunk {
    fn new() -> Self {
        Self { blocks: Section::filled(AIR), mass: MassSums::default(), solid: 0, bits: [0; 64], occ: Occ::default() }
    }

    #[inline]
    pub fn is_solid(&self, i: usize) -> bool {
        self.bits[i >> 6] >> (i & 63) & 1 != 0
    }
}

pub struct Grid {
    pub chunks: Map<IVec3, Chunk>,
    /// 实心格子总数。
    pub solid: u32,
    /// 所有实心格子的包围盒（含），没有方块时无意义。
    pub min: IVec3,
    pub max: IVec3,
    /// 删过方块后包围盒可能偏大，下次要用时再收紧。
    bounds_stale: bool,
    /// 膨胀位图（1、2、4 格），按区段存；全零的区段不存。可以是没有方块、但挨着有方块区段的区段。
    pub near: Map<IVec3, Box<[[u64; 64]; 3]>>,
    /// 膨胀位图要重算的区段。
    dirty: Set<IVec3>,
    /// 膨胀位图还一次都没算过（或者整个作废了）：改方块时不用一格一格记脏，用到时全部重算。
    near_unbuilt: bool,
}

#[inline]
pub fn split(p: IVec3) -> (IVec3, usize) {
    let s = p >> 4;
    let l = p & 15;
    (s, world::idx(l.x as usize, l.y as usize, l.z as usize))
}

impl Default for Grid {
    fn default() -> Self {
        Self { chunks: Map::default(), solid: 0, min: IVec3::ZERO, max: IVec3::ZERO, bounds_stale: false, near: Map::default(), dirty: Set::default(), near_unbuilt: true }
    }
}

impl Grid {
    pub fn get(&self, p: IVec3) -> BlockId {
        let (s, i) = split(p);
        self.chunks.get(&s).map_or(AIR, |c| c.blocks[i])
    }

    /// 改一格，返回质量变化（新 − 旧）。
    pub fn set(&mut self, p: IVec3, id: BlockId) -> f64 {
        let (s, i) = split(p);
        let old = self.get(p);
        if old == id {
            return 0.0;
        }
        let (po, pn) = (props::of(old), props::of(id));
        let chunk = self.chunks.entry(s).or_insert_with(Chunk::new);
        chunk.blocks.set(i, id);
        let now = shape::of(id);
        // 碰撞形状变了：4 格以内的区段的膨胀位图都会变（还没建过就不用记）。
        let reshaped = !self.near_unbuilt && shape::of(old) != now;
        chunk.occ.set(p & 15, now);
        let dm = pn.mass as f64 - po.mass as f64;
        if po.solid() {
            chunk.mass.add(p, -(po.mass as f64));
        }
        if pn.solid() {
            chunk.mass.add(p, pn.mass as f64);
        }
        match (po.solid(), pn.solid()) {
            (false, true) => {
                chunk.solid += 1;
                chunk.bits[i >> 6] |= 1 << (i & 63);
                if self.solid == 0 {
                    (self.min, self.max) = (p, p);
                } else {
                    self.min = self.min.min(p);
                    self.max = self.max.max(p);
                }
                self.solid += 1;
            }
            (true, false) => {
                chunk.solid -= 1;
                chunk.bits[i >> 6] &= !(1 << (i & 63));
                self.solid -= 1;
                self.bounds_stale = true;
                // 区段里只剩空气：整段删掉，质量累加也一起清掉，不留浮点残差。
                if chunk.solid == 0 && chunk.blocks.iter().all(|&b| b == AIR) {
                    self.chunks.remove(&s);
                }
            }
            _ => {}
        }
        if reshaped {
            let (lo, hi) = ((p - 4) >> 4i32, (p + 4) >> 4i32);
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        self.dirty.insert(IVec3::new(x, y, z));
                    }
                }
            }
        }
        dm
    }

    /// 膨胀位图有没有要重算的。
    pub fn near_stale(&self) -> bool {
        self.near_unbuilt || !self.dirty.is_empty()
    }

    /// 重算脏区段的膨胀位图。
    pub fn refresh_near(&mut self) {
        if self.near_unbuilt {
            // 全部重算：所有区段和它们的邻居。
            self.near_unbuilt = false;
            self.near.clear();
            for &s in self.chunks.keys() {
                for k in 0..27 {
                    self.dirty.insert(s + crate::terrain::around_offset(k));
                }
            }
        }
        if self.dirty.is_empty() {
            return;
        }
        let mut rows: Map<IVec3, crate::terrain::Rows> = Map::default();
        let empty = crate::terrain::Rows::EMPTY;
        let dirty: Vec<IVec3> = self.dirty.drain().collect();
        for &s in &dirty {
            for k in 0..27 {
                let n = s + crate::terrain::around_offset(k);
                if !rows.contains_key(&n)
                    && let Some(ch) = self.chunks.get(&n)
                {
                    rows.insert(n, crate::terrain::Rows::of_occ(&ch.occ));
                }
            }
        }
        for s in dirty {
            let around: [&crate::terrain::Rows; 27] = std::array::from_fn(|k| rows.get(&(s + crate::terrain::around_offset(k as i32))).unwrap_or(&empty));
            let bits = crate::terrain::dilate(&around);
            if bits[2].iter().all(|&w| w == 0) {
                self.near.remove(&s);
            } else {
                self.near.insert(s, Box::new(bits));
            }
        }
    }

    /// 全部区段的质量累加。
    pub fn mass(&self) -> MassSums {
        let mut m = MassSums::default();
        for c in self.chunks.values() {
            m.merge(&c.mass);
        }
        m
    }

    /// 收紧包围盒（删过方块之后）。
    pub fn tighten(&mut self) {
        if !self.bounds_stale {
            return;
        }
        self.bounds_stale = false;
        let mut first = true;
        for (s, c) in &self.chunks {
            if c.solid == 0 {
                continue;
            }
            for w in 0..64 {
                let mut bits = c.bits[w];
                while bits != 0 {
                    let i = w * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let p = (*s << 4) + IVec3::new((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32);
                    if first {
                        (self.min, self.max, first) = (p, p, false);
                    } else {
                        self.min = self.min.min(p);
                        self.max = self.max.max(p);
                    }
                }
            }
        }
    }
}

impl Voxels for Grid {
    #[inline]
    fn cell(&self, c: IVec3) -> (Shape, BlockId) {
        let (s, i) = split(c);
        match self.chunks.get(&s) {
            Some(ch) if ch.occ.collides(i) => {
                let b = ch.blocks[i];
                (shape::of(b), b)
            }
            _ => (Shape::None, AIR),
        }
    }

    #[inline]
    fn is_full(&self, c: IVec3) -> bool {
        let (s, i) = split(c);
        self.chunks.get(&s).is_some_and(|ch| ch.occ.is_full(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_and_bounds() {
        let planks = world::id_of("oak_planks").unwrap();
        let mut g = Grid::default();
        assert_eq!(g.set(IVec3::new(-1, 0, 0), planks), 0.5);
        g.set(IVec3::new(20, 3, -17), planks);
        assert_eq!(g.solid, 2);
        assert_eq!((g.min, g.max), (IVec3::new(-1, 0, -17), IVec3::new(20, 3, 0)));
        assert_eq!(g.get(IVec3::new(-1, 0, 0)), planks);
        assert_eq!(g.set(IVec3::new(20, 3, -17), AIR), -0.5);
        g.tighten();
        assert_eq!((g.min, g.max), (IVec3::new(-1, 0, 0), IVec3::new(-1, 0, 0)));
        assert_eq!(g.chunks.len(), 1);
        assert!((g.mass().m - 0.5).abs() < 1e-12);
    }
}
