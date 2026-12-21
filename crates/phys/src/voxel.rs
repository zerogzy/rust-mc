//! 方块格子的碰撞查询，船（`Grid`）和地形（`TerrainCache`）共用。
//!
//! - `Occ`：一个 16³ 区段的碰撞位图：哪些格子有碰撞、哪些是整格，再加 64 个 4³ 小块各有没有碰撞（粗筛用）。
//! - `point_query`：一个点离这片格子的表面多远（在里面就是负的穿透深度），带法线。
//!   在整格方块里面时，只往"露在外面"的面推（邻居也是整格的那个面不算），所以平地上不会被相邻方块的接缝卡住。
//! - 采样点：一个 4³ 小块里，整格方块每个露在外面的面取 4 个角 + 中心；小盒子取 8 个角。

use crate::shape::{DIRS, Shape};
use glam::{DVec3, IVec3};
use world::BlockId;

/// 区段内下标（和 `world::idx` 一样：y 最高位）。
#[inline]
pub fn idx(l: IVec3) -> usize {
    ((l.y as usize) << 8) | ((l.z as usize) << 4) | l.x as usize
}

/// 区段内格子 → 它所在 4³ 小块的编号（0..64）。
#[inline]
pub fn brick_of(l: IVec3) -> u32 {
    (((l.y >> 2) << 4) | ((l.z >> 2) << 2) | (l.x >> 2)) as u32
}

#[derive(Clone)]
pub struct Occ {
    pub coll: [u64; 64],
    pub full: [u64; 64],
    pub bricks: u64,
}

impl Default for Occ {
    fn default() -> Self {
        Self { coll: [0; 64], full: [0; 64], bricks: 0 }
    }
}

#[inline]
fn bit(b: &[u64; 64], i: usize) -> bool {
    b[i >> 6] >> (i & 63) & 1 != 0
}

#[inline]
fn put(b: &mut [u64; 64], i: usize, on: bool) {
    if on {
        b[i >> 6] |= 1 << (i & 63);
    } else {
        b[i >> 6] &= !(1 << (i & 63));
    }
}

impl Occ {
    #[inline]
    pub fn collides(&self, i: usize) -> bool {
        bit(&self.coll, i)
    }

    #[inline]
    pub fn is_full(&self, i: usize) -> bool {
        bit(&self.full, i)
    }

    /// 改一格的形状（局部坐标 l 在 0..16）。
    pub fn set(&mut self, l: IVec3, s: Shape) {
        let i = idx(l);
        put(&mut self.coll, i, s.collides());
        put(&mut self.full, i, s == Shape::Full);
        let b = brick_of(l);
        if s.collides() {
            self.bricks |= 1 << b;
        } else if self.bricks >> b & 1 != 0 && !self.brick_any(b) {
            self.bricks &= !(1 << b);
        }
    }

    /// 第 b 个小块里有没有碰撞格子（逐格查）。
    fn brick_any(&self, b: u32) -> bool {
        let base = IVec3::new((b & 3) as i32 * 4, (b >> 4) as i32 * 4, (b >> 2 & 3) as i32 * 4);
        for y in 0..4 {
            for z in 0..4 {
                let i = idx(base + IVec3::new(0, y, z));
                // 一行 4 格在同一个 u64 里（x 连续）。
                if self.coll[i >> 6] >> (i & 63) & 0xF != 0 {
                    return true;
                }
            }
        }
        false
    }
}

/// 一片方块格子（船的局部格子，或者世界地形）。
pub trait Voxels {
    fn cell(&self, c: IVec3) -> (Shape, BlockId);
    fn is_full(&self, c: IVec3) -> bool;
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// 正：离表面多远；负：穿进去多深。
    pub sep: f64,
    /// 从这片格子指向点的方向（把点推出去的方向）。
    pub normal: DVec3,
    pub block: BlockId,
}

/// 点 p（这片格子的坐标）在 margin 范围内离表面多远。没有东西返回 None。
/// 点同时落在几个格子里（正好在交界上）时取推出去最短的那个。
/// ok：点在格子里面时允许往哪些方向推（第 d 位 = DIRS[d]）。调用方按点所在那一面的朝向算：
/// 两个物体只能沿着"互相背对"的方向分开，往别的方向推会和其它接触点打架，把物体卡在里面。
/// 允许的方向里一个开放面都没有时，退回所有开放面。
pub fn point_query(v: &impl Voxels, p: DVec3, margin: f64, ok: u8) -> Option<Hit> {
    let lo = (p - margin).floor().as_ivec3();
    let hi = (p + margin).floor().as_ivec3();
    let mut inside: Option<Hit> = None;
    let mut outside: Option<Hit> = None;
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let c = IVec3::new(x, y, z);
                let (shape, block) = v.cell(c);
                match shape {
                    Shape::None => {}
                    Shape::Full => {
                        let l = p - c.as_dvec3();
                        if l.cmpge(DVec3::ZERO).all() && l.cmple(DVec3::ONE).all() {
                            let depth = [1.0 - l.x, l.x, 1.0 - l.y, l.y, 1.0 - l.z, l.z];
                            let open: [bool; 6] = std::array::from_fn(|d| !v.is_full(c + DIRS[d]));
                            let pick = |mask: u8| {
                                let mut best: Option<(f64, usize)> = None;
                                for d in 0..6 {
                                    if open[d] && mask >> d & 1 != 0 && best.is_none_or(|b| depth[d] < b.0) {
                                        best = Some((depth[d], d));
                                    }
                                }
                                best
                            };
                            let best = pick(ok).or_else(|| pick(0x3F));
                            // 四面八方都是整格（点已经深陷地里）：往上推。
                            let (dd, d) = best.unwrap_or((depth[2], 2));
                            let h = Hit { sep: -dd, normal: DIRS[d].as_dvec3(), block };
                            if inside.is_none_or(|b| h.sep > b.sep) {
                                inside = Some(h);
                            }
                        } else if inside.is_none() {
                            if let Some(h) = box_outside(p, c.as_dvec3(), c.as_dvec3() + 1.0, margin, block) {
                                // 最近的是一个面，而那个面挨着另一个整格：点其实在那个整格里，由那一格负责。
                                let open = face_dir(h.normal).is_none_or(|d| !v.is_full(c + DIRS[d]));
                                if open && outside.is_none_or(|b| h.sep < b.sep) {
                                    outside = Some(h);
                                }
                            }
                        }
                    }
                    Shape::Boxes(boxes) => {
                        let base = c.as_dvec3();
                        for b in boxes {
                            let (mn, mx) = (base + DVec3::new(b[0] as f64, b[1] as f64, b[2] as f64), base + DVec3::new(b[3] as f64, b[4] as f64, b[5] as f64));
                            if p.cmpge(mn).all() && p.cmple(mx).all() {
                                let depth = [mx.x - p.x, p.x - mn.x, mx.y - p.y, p.y - mn.y, mx.z - p.z, p.z - mn.z];
                                let pick = |mask: u8| depth.iter().enumerate().filter(|(i, _)| mask >> i & 1 != 0).fold((0, f64::MAX), |a, (i, &v)| if v < a.1 { (i, v) } else { a });
                                let (d, dd) = if ok & 0x3F != 0 { pick(ok) } else { pick(0x3F) };
                                let h = Hit { sep: -dd, normal: DIRS[d].as_dvec3(), block };
                                if inside.is_none_or(|b| h.sep > b.sep) {
                                    inside = Some(h);
                                }
                            } else if inside.is_none()
                                && let Some(h) = box_outside(p, mn, mx, margin, block)
                                && outside.is_none_or(|b| h.sep < b.sep)
                            {
                                outside = Some(h);
                            }
                        }
                    }
                }
            }
        }
    }
    inside.or(outside)
}

/// 点在盒子外面、离盒子不超过 margin：返回距离和方向。
#[inline]
fn box_outside(p: DVec3, mn: DVec3, mx: DVec3, margin: f64, block: BlockId) -> Option<Hit> {
    let q = p.clamp(mn, mx);
    let d = p - q;
    let len2 = d.length_squared();
    if len2 > margin * margin || len2 == 0.0 {
        return None;
    }
    let len = len2.sqrt();
    Some(Hit { sep: len, normal: d / len, block })
}

/// 法线正好是某个轴方向时，返回它的方向下标。
#[inline]
fn face_dir(n: DVec3) -> Option<usize> {
    let a = n.abs();
    if a.x > 0.999 {
        Some(if n.x > 0.0 { 0 } else { 1 })
    } else if a.y > 0.999 {
        Some(if n.y > 0.0 { 2 } else { 3 })
    } else if a.z > 0.999 {
        Some(if n.z > 0.0 { 4 } else { 5 })
    } else {
        None
    }
}

/// 采样点：位置（这片格子的坐标）、编号（同一个位置每步都一样，暖启动配对用）、方块、
/// 它在哪几个朝外的面上（第 d 位 = DIRS[d]，这片格子自己的坐标系；0x3F = 不知道）。
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub p: DVec3,
    pub key: u64,
    pub block: BlockId,
    pub dirs: u8,
}

/// 坐标 ×2 后打包成编号（采样点都在半格上）。
#[inline]
pub fn pack(p2: IVec3) -> u64 {
    ((p2.x as u64 & 0x1F_FFFF) << 42) | ((p2.y as u64 & 0x1F_FFFF) << 21) | (p2.z as u64 & 0x1F_FFFF)
}

/// 采样点的原始记录：坐标（×2，或 ×16 并在方块编号最高位做标记）、方块、所在的面。
pub type RawProbe = (IVec3, BlockId, u8);

/// 一个格子 c 的表面采样点（整格：每个露在外面的面 4 角 + 中心；小盒子：8 个角）。坐标 ×2 存进 out。
pub fn cell_probes(v: &impl Voxels, c: IVec3, out: &mut Vec<RawProbe>) {
    let (shape, block) = v.cell(c);
    match shape {
        Shape::None => {}
        Shape::Full => {
            let c2 = c * 2;
            for (d, dir) in DIRS.iter().enumerate() {
                if v.is_full(c + *dir) {
                    continue;
                }
                // 面中心 = 格子中心 + 方向；两个切向轴各 ±1。
                let center = c2 + IVec3::ONE + *dir;
                let (u, w) = match d / 2 {
                    0 => (IVec3::Y, IVec3::Z),
                    1 => (IVec3::X, IVec3::Z),
                    _ => (IVec3::X, IVec3::Y),
                };
                out.push((center, block, 1 << d));
                for (a, b) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
                    out.push((center + u * a + w * b, block, 1 << d));
                }
            }
        }
        Shape::Boxes(boxes) => {
            for b in boxes {
                // 小盒子的角不一定在半格上：先放大到 1/16 格再取整，编号仍然唯一。
                for k in 0..8 {
                    let corner = DVec3::new(
                        if k & 1 == 0 { b[0] } else { b[3] } as f64,
                        if k & 2 == 0 { b[1] } else { b[4] } as f64,
                        if k & 4 == 0 { b[2] } else { b[5] } as f64,
                    );
                    // 坐标 ×16 存，方块编号最高位标记"这是 ×16 的点"。
                    let q = ((c.as_dvec3() + corner) * 16.0).round().as_ivec3();
                    out.push((q, block | 0x8000_0000, 0x3F));
                }
            }
        }
    }
}

/// 把 `cell_probes` 收集到的 (坐标×2 或 ×16, 方块) 去重并转成采样点。
/// 同一个位置出现几次时合并（所在的面取并集）。
pub fn finish_probes(raw: &mut Vec<RawProbe>, out: &mut Vec<Probe>, tag: u64) {
    raw.sort_unstable_by_key(|(p, b, _)| (pack(*p), *b >> 31));
    let mut i = 0;
    while i < raw.len() {
        let (p2, b, mut dirs) = raw[i];
        let mut j = i + 1;
        while j < raw.len() && raw[j].0 == p2 && raw[j].1 >> 31 == b >> 31 {
            dirs |= raw[j].2;
            j += 1;
        }
        let fine = b >> 31 != 0;
        let p = if fine { p2.as_dvec3() / 16.0 } else { p2.as_dvec3() / 2.0 };
        out.push(Probe { p, key: pack(p2) ^ tag ^ if fine { 1 << 63 } else { 0 }, block: b & 0x7FFF_FFFF, dirs });
        i = j;
    }
    raw.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape;

    /// y ≤ 0 全是石头。
    struct Floor;
    impl Voxels for Floor {
        fn cell(&self, c: IVec3) -> (Shape, BlockId) {
            if c.y <= 0 { (Shape::Full, 1) } else { (Shape::None, 0) }
        }
        fn is_full(&self, c: IVec3) -> bool {
            c.y <= 0
        }
    }

    #[test]
    fn floor_query() {
        // 地面在 y = 1。
        let h = point_query(&Floor, DVec3::new(3.3, 0.8, -7.1), 0.1, 0x3F).unwrap();
        assert!((h.sep + 0.2).abs() < 1e-12 && h.normal == DVec3::Y, "{h:?}");
        let h = point_query(&Floor, DVec3::new(3.3, 1.05, -7.1), 0.1, 0x3F).unwrap();
        assert!((h.sep - 0.05).abs() < 1e-12 && h.normal == DVec3::Y, "{h:?}");
        assert!(point_query(&Floor, DVec3::new(3.3, 1.2, -7.1), 0.1, 0x3F).is_none());
        // 贴着两格之间的接缝也只往上推。
        let h = point_query(&Floor, DVec3::new(4.0, 0.9, 2.0), 0.1, 0x3F).unwrap();
        assert_eq!(h.normal, DVec3::Y);
    }

    #[test]
    fn probes_on_open_faces_only() {
        let mut raw = Vec::new();
        cell_probes(&Floor, IVec3::new(0, 0, 0), &mut raw);
        let mut out = Vec::new();
        finish_probes(&mut raw, &mut out, 0);
        // 只有顶面露在外面：4 角 + 中心。
        assert_eq!(out.len(), 5);
        assert!(out.iter().all(|p| p.p.y == 1.0));
        let _ = shape::of(0);
    }
}
