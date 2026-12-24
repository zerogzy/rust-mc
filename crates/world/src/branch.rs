//! 圆的树干和树枝：接在注册表后面的 10 种方块（每种木头一种），外形在网格化时按邻居现拼（见 mesh.rs）。
//!
//! 状态 = 部位 × 粗细 × 含水：
//! - y / x / z：树枝往哪个方向长；粗细 1..8 = 半径几个像素（8 = 一格粗）；
//! - root：扎在地上的树干底；root1..3 是还没长大的（会随机刻长大），big1..3 是 2×2 树苗长出来的；
//! - nw / ne / sw / se：2×2 粗树干的四块，合起来一根大圆柱；粗细 1..8 = 半径 9..16 像素。

use crate::BlockId;
use crate::visual::{Quad, qflag};
use glam::{IVec3, Vec3};
use crate::blocks::{Block, DIR_VEC, Box6, Prop, State, flag, fluid};

/// (木头, 方块名)。
pub const WOODS: [(&str, &str); 10] = [
    ("oak", "oak_branch"),
    ("birch", "birch_branch"),
    ("spruce", "spruce_branch"),
    ("jungle", "jungle_branch"),
    ("acacia", "acacia_branch"),
    ("dark_oak", "dark_oak_branch"),
    ("mangrove", "mangrove_branch"),
    ("cherry", "cherry_branch"),
    ("pale_oak", "pale_oak_branch"),
    ("poplar", "poplar_branch"),
];

pub const PARTS: [&str; 14] = ["y", "x", "z", "root", "root1", "root2", "root3", "big1", "big2", "big3", "nw", "ne", "sw", "se"];
pub const Y: u8 = 0;
pub const X: u8 = 1;
pub const Z: u8 = 2;
pub const ROOT: u8 = 3;
pub const YOUNG: u8 = 4;
pub const BIG: u8 = 7;
pub const QUARTER: u8 = 10;

const PER_PART: BlockId = 16;
const PER_WOOD: BlockId = PARTS.len() as BlockId * PER_PART;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Branch {
    pub wood: u8,
    pub part: u8,
    /// 1..8。
    pub size: u8,
    pub wet: bool,
}

impl Branch {
    /// 半径，1/16 格。
    pub fn radius(&self) -> u8 {
        if self.part >= QUARTER { self.size + 8 } else { self.size }
    }

    pub fn quarter(&self) -> bool {
        self.part >= QUARTER
    }

    /// 长的方向：0 东西 1 上下 2 南北。
    pub fn axis(&self) -> usize {
        match self.part {
            X => 0,
            Z => 2,
            _ => 1,
        }
    }

    /// 2×2 树干的中心在这一格的哪个角（0/1）。
    pub fn center(&self) -> [usize; 2] {
        let k = (self.part - QUARTER) as usize;
        [1 - (k & 1), 1 - (k >> 1)]
    }

    /// 树干底。
    pub fn rooted(&self) -> bool {
        (ROOT..QUARTER).contains(&self.part)
    }

    /// 还能长：(第几段 1..3, 是不是 2×2 树苗长的)。
    pub fn young(&self) -> Option<(u8, bool)> {
        match self.part {
            p @ YOUNG..BIG => Some((p - YOUNG + 1, false)),
            p @ BIG..QUARTER => Some((p - BIG + 1, true)),
            _ => None,
        }
    }

    pub fn id(&self) -> BlockId {
        crate::reg().branch_base + self.wood as BlockId * PER_WOOD + self.part as BlockId * PER_PART + (self.size as BlockId - 1) * 2 + self.wet as BlockId
    }
}

/// 这个方块是不是枝干。
#[inline]
pub fn of(id: BlockId) -> Option<Branch> {
    let k = id.checked_sub(crate::reg().branch_base).filter(|k| *k < PER_WOOD * WOODS.len() as BlockId)?;
    let rest = k % PER_WOOD;
    Some(Branch { wood: (k / PER_WOOD) as u8, part: (rest / PER_PART) as u8, size: (rest % PER_PART / 2) as u8 + 1, wet: rest & 1 != 0 })
}

pub fn wood(name: &str) -> u8 {
    WOODS.iter().position(|w| w.0 == name).unwrap_or(0) as u8
}

fn shape(part: u8, size: u8) -> Box6 {
    let r = size as f32 / 16.0;
    let (a, b) = (0.5 - r, 0.5 + r);
    match part {
        X => [0.0, a, a, 1.0, b, b],
        Z => [a, a, 0.0, b, b, 1.0],
        p if p >= QUARTER => {
            let r = (size + 8) as f32 / 16.0;
            let c = Branch { wood: 0, part, size, wet: false }.center();
            let s = |c: usize| if c == 1 { (1.0 - r, 1.0) } else { (0.0, r) };
            let (x, z) = (s(c[0]), s(c[1]));
            [x.0, 0.0, z.0, x.1, 1.0, z.1]
        }
        _ => [a, 0.0, a, b, 1.0, b],
    }
}

/// 读完 blocks.bin 后接上。返回 (第一个编号, 每种的 (方块下标, 原木方块下标))。
pub(crate) fn append(blocks: &mut Vec<Block>, states: &mut Vec<State>, shapes: &mut Vec<Vec<Box6>>) -> (BlockId, Vec<(u16, u16)>) {
    let base = states.len() as BlockId;
    let first = shapes.len() as u16;
    shapes.extend((0..PARTS.len() as u8).flat_map(|p| (1..=8).map(move |s| vec![shape(p, s)])));
    let mut pairs = Vec::new();
    for (wood, name) in WOODS {
        let log = format!("{wood}_log");
        let li = blocks.iter().position(|b| b.name == log).unwrap_or_else(|| panic!("没有 {log}"));
        let l = &blocks[li];
        let at = blocks.len() as u16;
        let props = [("part", PARTS.to_vec(), PER_PART), ("size", vec!["1", "2", "3", "4", "5", "6", "7", "8"], 2), ("waterlogged", vec!["false", "true"], 1)]
            .into_iter()
            .map(|(name, values, stride)| Prop { name, values, stride })
            .collect();
        let b = Block { name, ident: crate::id::Identifier::AIR, class: "BranchBlock", props, base: states.len() as BlockId, count: PER_WOOD, push: crate::blocks::Push::Block, ..l.clone() };
        let s = states[l.base as usize];
        for part in 0..PARTS.len() as u8 {
            for size in 1..=8 {
                let k = first + part as u16 * 8 + size as u16 - 1;
                // 一格粗的竖干和 2×2 的四块：侧面能挂火把、长蘑菇
                let thick = part >= QUARTER || size == 8 && part != X && part != Z;
                for wet in [false, true] {
                    let mut f = s.flags & (flag::BLOCKS_MOTION | flag::LAVA_IGNITES);
                    if (YOUNG..QUARTER).contains(&part) {
                        f |= flag::RANDOM_TICK;
                    }
                    let sturdy = if thick { 0x3ffff } else { 0 };
                    let fluid = if wet { fluid::WATER | fluid::SOURCE | 8 } else { 0 };
                    states.push(State { block: at, collision: k, outline: k, light: 0, dampen: wet as u8, flags: f, fluid, liquid: 0, occ: [0; 6], sturdy, special: 0 });
                }
            }
        }
        blocks.push(b);
        pairs.push((at, li as u16));
    }
    (base, pairs)
}

// ---------------- 外形 ----------------
//
// 一种木头的四边形按固定顺序排成一段，网格化时直接算出编号：
//   圆枝：朝向 6 × (中心半径 c, 端面半径 f ≤ c) 36 组 × 8 条边
//   根部外扩：c 8 种 × 8 条边
//   拐弯处的圆球：8 种半径 × 26 面
//   断面年轮：朝向 6 × 半径 8 × 3
//   2×2 的四分之一：角 4 × 半径 8 × (直 / 往上收 / 往下扩) 3 × 4 条边，顶面：角 4 × 半径 8 × 2
//   2×2 的四分之一缺了邻居露出来的：朝里的两面 角 4 × 半径 8 × 3 × 2，底面：角 4 × 半径 8 × 2
//   远处的方枝：朝向 6 × 半径 8 × 4；远处的四分之一：角 4 × 半径 8 × 2；穿过整格的方枝：轴 3 × 半径 8 × 4

const ARMS: u32 = 0;
const FLARE: u32 = ARMS + 6 * 36 * 8;
const BALL: u32 = FLARE + 8 * 8;
const CAP: u32 = BALL + 8 * 26;
const QUART: u32 = CAP + 6 * 8 * 3;
const QTOP: u32 = QUART + 4 * 8 * 3 * 4;
const QIN: u32 = QTOP + 4 * 8 * 2;
const QBOT: u32 = QIN + 4 * 8 * 3 * 2;
const FAR: u32 = QBOT + 4 * 8 * 2;
const QFAR: u32 = FAR + 6 * 8 * 4;
const LONG: u32 = QFAR + 4 * 8 * 2;
const PER: u32 = LONG + 3 * 8 * 4;

/// 一种木头用的贴图层：树皮、断面、劈开的木头芯。
pub struct Bark {
    pub side: u32,
    pub top: u32,
    pub core: u32,
}

fn quad(mut pos: [Vec3; 4], mut uv: [[f32; 2]; 4], layer: u32, out: Vec3) -> Quad {
    let mut n = (pos[1] - pos[0]).cross(pos[2] - pos[0]);
    if n.length_squared() < 1e-12 {
        n = (pos[2] - pos[0]).cross(pos[3] - pos[0]);
    }
    if n.dot(out) < 0.0 {
        pos.reverse();
        uv.reverse();
    }
    // 三角形（退化的四边形）的重复点要留在最后，前三点才能算出法线
    while (pos[1] - pos[0]).cross(pos[2] - pos[0]).length_squared() < 1e-12 && pos[0] != pos[3] {
        pos.rotate_left(1);
        uv.rotate_left(1);
    }
    let dir = (0..6).max_by(|&a, &b| out.dot(IVec3::from(DIR_VEC[a]).as_vec3()).total_cmp(&out.dot(IVec3::from(DIR_VEC[b]).as_vec3()))).unwrap() as u32;
    Quad { pos: pos.map(|p| p.to_array()), uv, layer, flags: dir | qflag::FLAT | 7 << qflag::SHADE, tint: 0xffffff, pad: 0 }
}

/// 沿某个轴看过去的两个横轴。
fn cross_axes(a: usize) -> (Vec3, Vec3) {
    match a {
        0 => (Vec3::Z, Vec3::Y),
        1 => (Vec3::X, Vec3::Z),
        _ => (Vec3::X, Vec3::Y),
    }
}

/// 轴 a 的四个侧面：(朝向, 法线)。
fn sides(a: usize) -> [(usize, Vec3); 4] {
    let (p, q) = ((a + 1) % 3, (a + 2) % 3);
    [p * 2, p * 2 + 1, q * 2, q * 2 + 1].map(|d| (d, IVec3::from(DIR_VEC[d]).as_vec3()))
}

/// 全部木头的四边形。
pub fn quads(barks: &[Bark]) -> Vec<Quad> {
    let mut v = Vec::with_capacity(barks.len() * PER as usize);
    let mid = Vec3::splat(0.5);
    let eighth = std::f32::consts::FRAC_PI_4;
    let corner = 1.0 / (eighth / 2.0).cos();
    for b in barks {
        let start = v.len();
        // 一段圆台的一条边：沿 d 从离中心 t0 处半径 r0 到 t1 处半径 r1
        let side = |d: usize, k: usize, t: [f32; 2], r: [f32; 2]| {
            let ax = IVec3::from(DIR_VEC[d]).as_vec3();
            let (u, w) = cross_axes(d / 2);
            let at = |e: f32, t: f32, r: f32| {
                let a = (k as f32 + e) * eighth;
                mid + ax * t + (u * a.cos() + w * a.sin()) * (r * corner)
            };
            let out = u * (k as f32 * eighth).cos() + w * (k as f32 * eighth).sin();
            let wide = 2.0 * (eighth / 2.0).tan() * r[0].max(r[1]);
            let u0 = (k as f32 * wide).fract().min(1.0 - wide);
            let sign = if d % 2 == 0 { -1.0 } else { 1.0 };
            let vv = t.map(|t| 0.5 + sign * t);
            quad([at(-0.5, t[0], r[0]), at(0.5, t[0], r[0]), at(0.5, t[1], r[1]), at(-0.5, t[1], r[1])], [[u0, vv[0]], [u0 + wide, vv[0]], [u0 + wide, vv[1]], [u0, vv[1]]], b.side, out)
        };
        let px = |r: usize| r as f32 / 16.0;
        for d in 0..6 {
            for c in 1..=8 {
                for f in 1..=c {
                    v.extend((0..8).map(|k| side(d, k, [0.0, 0.5], [px(c), px(f)])));
                }
            }
        }
        for c in 1..=8 {
            v.extend((0..8).map(|k| side(3, k, [0.0, 0.5], [px(c), px(c) * 1.3 + 0.03])));
        }
        // 小斜方截半立方体：轮廓刚好和八棱柱接上
        for c in 1..=8 {
            let (r, s) = (px(c), px(c) * (eighth / 2.0).tan());
            let uv = [[0.3, 0.3], [0.3 + r, 0.3], [0.3 + r, 0.3 + r], [0.3, 0.3 + r]];
            for d in 0..6 {
                let n = IVec3::from(DIR_VEC[d]).as_vec3();
                let (a, w) = cross_axes(d / 2);
                v.push(quad([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(i, j)| mid + n * r + (a * i + w * j) * s), uv, b.side, n));
            }
            for a in 0..3 {
                let ax = IVec3::from(DIR_VEC[a * 2]).as_vec3();
                let (u, w) = cross_axes(a);
                for (i, j) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                    let (p, q) = (u * i * r + w * j * s, u * i * s + w * j * r);
                    v.push(quad([p - ax * s, p + ax * s, q + ax * s, q - ax * s].map(|x| mid + x), uv, b.side, u * i + w * j));
                }
            }
            for k in 0..8 {
                let n = Vec3::new(if k & 1 != 0 { 1.0 } else { -1.0 }, if k & 2 != 0 { 1.0 } else { -1.0 }, if k & 4 != 0 { 1.0 } else { -1.0 });
                let p = [Vec3::new(r, s, s), Vec3::new(s, r, s), Vec3::new(s, s, r)].map(|x| mid + x * n);
                v.push(quad([p[0], p[1], p[2], p[2]], uv, b.side, n));
            }
        }
        for d in 0..6 {
            let n = IVec3::from(DIR_VEC[d]).as_vec3();
            let (u, w) = cross_axes(d / 2);
            for c in 1..=8 {
                let at = |k: usize| {
                    let a = (k as f32 + 0.5) * eighth;
                    (mid + n * 0.5 + (u * a.cos() + w * a.sin()) * (px(c) * corner), [0.5 + a.cos() * 0.44, 0.5 + a.sin() * 0.44])
                };
                for q in [[0, 1, 2, 3], [0, 3, 4, 7], [4, 5, 6, 7]] {
                    let c = q.map(at);
                    v.push(quad(c.map(|c| c.0), c.map(|c| c.1), b.top, n));
                }
            }
        }
        let quarter = |i: usize| {
            let c = Branch { wood: 0, part: QUARTER + i as u8, size: 1, wet: false }.center();
            let s = |c: usize| if c == 1 { -1.0 } else { 1.0 };
            (Vec3::new(c[0] as f32, 0.0, c[1] as f32), s(c[0]), s(c[1]))
        };
        let arc = |i: usize, k: f32, y: f32, r: f32| {
            let (c, sx, sz) = quarter(i);
            let a = k * eighth / 2.0;
            c + Vec3::new(sx * a.cos() * r, y, sz * a.sin() * r)
        };
        // (底下的半径, 顶上的半径)
        let ends = |c: usize, kind: usize| match kind {
            0 => (px(c), px(c)),
            1 => (px(c), px(c - 1)),
            _ => (px(c) * 1.15 + 0.05, px(c)),
        };
        for i in 0..4 {
            for c in 9..=16 {
                for kind in 0..3 {
                    let (lo, hi) = ends(c, kind);
                    for k in 0..4 {
                        let (_, sx, sz) = quarter(i);
                        let a = (k as f32 + 0.5) * eighth / 2.0;
                        let k = k as f32;
                        let u = [k / 4.0, (k + 1.0) / 4.0];
                        v.push(quad([arc(i, k, 0.0, lo), arc(i, k + 1.0, 0.0, lo), arc(i, k + 1.0, 1.0, hi), arc(i, k, 1.0, hi)], [[u[0], 1.0], [u[1], 1.0], [u[1], 0.0], [u[0], 0.0]], b.side, Vec3::new(sx * a.cos(), 0.0, sz * a.sin())));
                    }
                }
            }
        }
        let face = |i: usize, c: usize, y: f32, k: f32| {
            let (o, ..) = quarter(i);
            let r = px(c);
            let p = [o + Vec3::Y * y, arc(i, k, y, r), arc(i, k + 1.0, y, r), arc(i, k + 2.0, y, r)];
            quad(p, p.map(|p| [0.5 + (p.x - o.x) / r * 0.44, 0.5 + (p.z - o.z) / r * 0.44]), b.top, Vec3::Y * (y * 2.0 - 1.0))
        };
        for i in 0..4 {
            for c in 9..=16 {
                v.extend([0.0, 2.0].map(|k| face(i, c, 1.0, k)));
            }
        }
        for i in 0..4 {
            for c in 9..=16 {
                for kind in 0..3 {
                    let (o, sx, sz) = quarter(i);
                    let (lo, hi) = ends(c, kind);
                    for (along, out) in [(Vec3::Z * sz, Vec3::X * -sx), (Vec3::X * sx, Vec3::Z * -sz)] {
                        let p = [o, o + along * lo, o + along * hi + Vec3::Y, o + Vec3::Y];
                        v.push(quad(p, [[0.0, 1.0], [lo.min(1.0), 1.0], [hi, 0.0], [0.0, 0.0]], b.core, out));
                    }
                }
            }
        }
        for i in 0..4 {
            for c in 9..=16 {
                v.extend([0.0, 2.0].map(|k| face(i, c, 0.0, k)));
            }
        }
        for d in 0..6 {
            let n = IVec3::from(DIR_VEC[d]).as_vec3();
            let (u, w) = cross_axes(d / 2);
            for c in 1..=8 {
                // 和八边形一样粗细看起来要收一点
                let r = px(c) * 0.92;
                for (o, t) in [(u, w), (-u, w), (w, u), (-w, u)] {
                    let p = [(-1.0, 0.0), (1.0, 0.0), (1.0, 0.5), (-1.0, 0.5)].map(|(i, t1): (f32, f32)| mid + (o + t * i) * r + n * t1);
                    let sign = if d % 2 == 0 { -1.0 } else { 1.0 };
                    let x = [0.5 - r, 0.5 + r];
                    v.push(quad(p, [[x[0], 0.5], [x[1], 0.5], [x[1], 0.5 + sign * 0.5], [x[0], 0.5 + sign * 0.5]], b.side, o));
                }
            }
        }
        for i in 0..4 {
            for c in 9..=16 {
                let (o, sx, sz) = quarter(i);
                let r = px(c) * 0.94;
                let uv = [[0.0, 1.0], [r, 1.0], [r, 0.0], [0.0, 0.0]];
                let p = |x: f32, y: f32, z: f32| o + Vec3::new(sx * x, y, sz * z);
                v.push(quad([p(r, 0.0, 0.0), p(r, 0.0, r), p(r, 1.0, r), p(r, 1.0, 0.0)], uv, b.side, Vec3::X * sx));
                v.push(quad([p(0.0, 0.0, r), p(r, 0.0, r), p(r, 1.0, r), p(0.0, 1.0, r)], uv, b.side, Vec3::Z * sz));
            }
        }
        for a in 0..3 {
            let n = IVec3::from(DIR_VEC[a * 2]).as_vec3();
            for c in 1..=8 {
                let r = px(c) * 0.92;
                for (d, o) in sides(a) {
                    let t = IVec3::from(DIR_VEC[sides(a).into_iter().map(|s| s.0).find(|s| s / 2 != d / 2).unwrap()]).as_vec3();
                    let p = [(-1.0, -0.5), (1.0, -0.5), (1.0, 0.5), (-1.0, 0.5)].map(|(i, t1): (f32, f32)| mid + (o + t * i) * r + n * t1);
                    let x = [0.5 - r, 0.5 + r];
                    v.push(quad(p, [[x[0], 1.0], [x[1], 1.0], [x[1], 0.0], [x[0], 0.0]], b.side, o));
                }
            }
        }
        debug_assert_eq!(v.len() - start, PER as usize);
    }
    v
}

/// 这一格要画哪些四边形。`nb` = 东西上下南北的邻居；near 收近处的圆枝，far 收远处的方枝（都是四边形编号）。
/// `leafy` = 哪几面是树叶：整段埋在树叶里的细梢近处也只画方的，远处都不画。
pub fn mesh(b: Branch, nb: [BlockId; 6], leafy: [bool; 6], first: u32, mut near: impl FnMut(u32), mut far: impl FnMut(u32)) {
    let at = first + b.wood as u32 * PER;
    let mut run = |from: u32, n: u32, is_near: bool| (from..from + n).for_each(|q| if is_near { near(at + q) } else { far(at + q) });
    let arm = |d: usize, c: u32, f: u32| ARMS + (d as u32 * 36 + c * (c - 1) / 2 + f - 1) * 8;
    let square = |d: usize, r: u32| FAR + (d as u32 * 8 + r - 1) * 4;
    let size = b.size as u32;
    let mates = nb.map(|n| of(n).filter(|n| n.wood == b.wood));
    let ground = |d: usize| crate::reg().state(nb[d]).flag(flag::COLLISION_FULL);
    if b.quarter() {
        let i = (b.part - QUARTER) as u32 * 8 + size - 1;
        let up = mates[2].filter(|m| m.part == b.part);
        let kind = if ground(3) { 2 } else { up.is_some_and(|u| u.size < b.size) as u32 };
        run(QUART + (i * 3 + kind) * 4, 4, true);
        let c = b.center();
        for (k, d) in [c[0], 4 + c[1]].into_iter().enumerate() {
            if !leafy[d] {
                run(QFAR + i * 2 + k as u32, 1, false);
            }
        }
        // 旁边、上下的那块没了（被挖掉），露出里面的木头
        for (k, d) in [c[0] ^ 1, 4 + (c[1] ^ 1)].into_iter().enumerate() {
            if !leafy[d] && !mates[d].is_some_and(|m| m.quarter()) {
                let q = QIN + (i * 3 + kind) * 2 + k as u32;
                run(q, 1, true);
                run(q, 1, false);
            }
        }
        if up.is_none() {
            run(QTOP + i * 2, 2, true);
            run(QTOP + i * 2, 2, false);
        }
        if !ground(3) && mates[3].is_none_or(|m| m.part != b.part) {
            run(QBOT + i * 2, 2, true);
            run(QBOT + i * 2, 2, false);
        }
        for d in [0, 1, 4, 5] {
            if let Some(m) = mates[d].filter(|m| !m.quarter() && m.axis() == d / 2) {
                run(arm(d, m.size as u32, m.size as u32), 8, true);
            }
        }
        return;
    }
    // 每个方向伸出去的：(中心半径, 端面半径)
    let mut arms = [None; 6];
    for d in 0..6 {
        arms[d] = match mates[d] {
            Some(m) if m.quarter() => (b.axis() == d / 2).then_some((size, size)),
            Some(m) if b.axis() == d / 2 || m.axis() == d / 2 => {
                let f = size.min(m.size as u32);
                Some((if b.axis() == d / 2 { size } else { f }, f))
            }
            _ if d == 3 && b.axis() == 1 && ground(3) => Some((size, size)),
            _ => None,
        };
    }
    let n = arms.iter().flatten().count();
    // 断口：只剩一头连着，另一头平平地切掉
    if n <= 1 && size >= 3 {
        let d = arms.iter().position(|a| a.is_some()).unwrap_or(b.axis() * 2 + 1);
        arms[d].get_or_insert((size, size));
        arms[d ^ 1] = Some((size, size));
        run(CAP + ((d as u32 ^ 1) * 8 + size - 1) * 3, 3, true);
        if size >= 5 {
            run(CAP + ((d as u32 ^ 1) * 8 + size - 1) * 3, 3, false);
        }
        if n == 0 {
            run(CAP + (d as u32 * 8 + size - 1) * 3, 3, true);
        }
    }
    let straight = (0..3).find(|a| [a * 2, a * 2 + 1].iter().all(|&d| arms[d].is_some_and(|v| v.0 == size)));
    let buried = (0..6).all(|d| arms[d].is_some() || leafy[d]);
    if !buried && size > 2 {
        match straight {
            Some(a) => {
                for (k, (d, _)) in sides(a).into_iter().enumerate() {
                    if !leafy[d] {
                        run(LONG + (a as u32 * 8 + size - 1) * 4 + k as u32, 1, false);
                    }
                }
                (0..6).filter(|d| d / 2 != a).for_each(|d| if let Some((_, f)) = arms[d].filter(|v| v.1 > 2) { run(square(d, f), 4, false) });
            }
            None => (0..6).for_each(|d| if let Some((_, f)) = arms[d] { run(square(d, f), 4, false) }),
        }
    }
    // 只有细梢才省成方的；粗枝树干从树冠底下看得见，照样画圆
    if buried && n > 1 && size <= 2 {
        if let Some(a) = straight.filter(|_| n == 2) {
            return run(LONG + (a as u32 * 8 + size - 1) * 4, 4, true);
        }
        return (0..6).for_each(|d| if let Some((_, f)) = arms[d] { run(square(d, f), 4, true) });
    }
    for (d, a) in arms.iter().enumerate() {
        let Some((c, f)) = *a else { continue };
        if d == 3 && b.rooted() && ground(3) {
            run(FLARE + (size - 1) * 8, 8, true);
        } else {
            run(arm(d, c, f), 8, true);
        }
    }
    if straight.is_none() && size > 2 {
        run(BALL + (size - 1) * 26, 26, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 面都朝外，没有退化成线的。
    #[test]
    fn shapes() {
        let q = quads(&[Bark { side: 0, top: 1, core: 1 }, Bark { side: 2, top: 3, core: 3 }]);
        assert_eq!(q.len(), 2 * PER as usize);
        for q in &q {
            let n = Vec3::from(q.normal());
            assert!(n.is_finite() && n.length() > 0.9, "{q:?}");
            assert!(q.uv.iter().flatten().all(|v| (-0.001..=1.001).contains(v)), "{q:?}");
        }
        let b = |part, size| Branch { wood: 0, part, size, wet: false };
        let (mut a, mut c) = (0, 0);
        mesh(b(Y, 5), [0, 0, b(Y, 4).id(), b(ROOT, 6).id(), 0, 0], [false; 6], 0, |_| a += 1, |_| c += 1);
        assert_eq!((a, c), (16, 4));
        // 2×2 树干：四块都在时朝里的面不画；东边那块没了，露出一整面
        let q = |part| b(part, 8).id();
        let of_nb = |nb| {
            let mut v = Vec::new();
            mesh(b(QUARTER, 8), nb, [false; 6], 0, |q| v.push(q), |_| {});
            v
        };
        let whole = of_nb([q(QUARTER + 1), 0, q(QUARTER), q(QUARTER), q(QUARTER + 2), 0]);
        assert_eq!(whole.len(), 4);
        let cut = of_nb([0, 0, q(QUARTER), q(QUARTER), q(QUARTER + 2), 0]);
        assert_eq!(cut.len(), 5);
        let all = quads(&[Bark { side: 0, top: 1, core: 2 }]);
        let open = &all[cut[4] as usize];
        assert_eq!((open.layer, open.normal()), (2, [1.0, 0.0, 0.0]));
        assert!(open.pos.iter().all(|p| p[0] == 1.0));
        assert_eq!(of_nb([q(QUARTER + 1), 0, 0, 0, q(QUARTER + 2), 0]).len(), 8);
    }

    #[test]
    fn round_trip() {
        let r = crate::reg();
        for wood in 0..10 {
            for part in 0..PARTS.len() as u8 {
                for size in 1..=8 {
                    for wet in [false, true] {
                        let b = Branch { wood, part, size, wet };
                        assert_eq!(of(b.id()), Some(b));
                        assert_eq!(r.parse(&r.full_name(b.id())), Some(b.id()));
                        assert_eq!(r.get(b.id(), "part"), Some(PARTS[part as usize]));
                        assert_eq!(r.get(b.id(), "size"), Some(size.to_string().as_str()));
                        assert_eq!(r.state(b.id()).fluid != 0, wet);
                    }
                }
            }
        }
        let fence = r.parse("oak_fence[waterlogged=true]").unwrap();
        assert_eq!(r.state(fence).fluid, r.state(Branch { wood: 0, part: 0, size: 3, wet: true }.id()).fluid);
        assert!(r.tag(Branch { wood: 0, part: 0, size: 3, wet: false }.id(), "logs"));
        assert_eq!(of(r.default_of("oak_log").unwrap()), None);
        assert_eq!(r.item_of(r.default_of("oak_branch").unwrap()).unwrap().name, "oak_log");
    }
}
