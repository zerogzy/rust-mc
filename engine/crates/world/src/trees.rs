//! 树长什么样。
//!
//! 每种树分 4 段（树苗长出来 → 长成），每段预先算好 16 个样子，用到才算、算完就留着：
//! 地形生成、树苗长大、远景的树冠都从这里取，放一棵树只是照抄一张表。
//! 做法：先拉出骨架（树干 + 分杈），再按“杈的截面加起来等于干的截面”从梢往根推粗细，最后在梢上长树叶团。

use crate::BlockId;
use crate::blocks::{DIR_VEC, reg};
use crate::branch::{self, Branch, QUARTER, ROOT, X, Y, Z};
use glam::{IVec3, Vec3};
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

pub const STAGES: u8 = 4;
pub const VARIANTS: u8 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum Kind {
    Oak,
    Birch,
    Spruce,
    BigSpruce,
    Jungle,
    BigJungle,
    Acacia,
    DarkOak,
    Mangrove,
    Cherry,
    PaleOak,
    Poplar,
    Azalea,
}

pub const KINDS: [Kind; 13] = [
    Kind::Oak,
    Kind::Birch,
    Kind::Spruce,
    Kind::BigSpruce,
    Kind::Jungle,
    Kind::BigJungle,
    Kind::Acacia,
    Kind::DarkOak,
    Kind::Mangrove,
    Kind::Cherry,
    Kind::PaleOak,
    Kind::Poplar,
    Kind::Azalea,
];

impl Kind {
    pub fn wood(self) -> &'static str {
        match self {
            Kind::Oak | Kind::Azalea => "oak",
            Kind::Birch => "birch",
            Kind::Spruce | Kind::BigSpruce => "spruce",
            Kind::Jungle | Kind::BigJungle => "jungle",
            Kind::Acacia => "acacia",
            Kind::DarkOak => "dark_oak",
            Kind::Mangrove => "mangrove",
            Kind::Cherry => "cherry",
            Kind::PaleOak => "pale_oak",
            Kind::Poplar => "poplar",
        }
    }

    pub fn leaves(self, variant: u8) -> &'static str {
        match self {
            Kind::Oak => "oak_leaves",
            Kind::Azalea => "azalea_leaves",
            Kind::Birch => "birch_leaves",
            Kind::Spruce | Kind::BigSpruce => "spruce_leaves",
            Kind::Jungle | Kind::BigJungle => "jungle_leaves",
            Kind::Acacia => "acacia_leaves",
            Kind::DarkOak => "dark_oak_leaves",
            Kind::Mangrove => "mangrove_leaves",
            Kind::Cherry => "cherry_leaves",
            Kind::PaleOak => "pale_oak_leaves",
            Kind::Poplar => ["red_poplar_leaves", "orange_poplar_leaves", "yellow_poplar_leaves"][variant as usize % 3],
        }
    }

    /// 树干是 2×2 的。
    pub fn big(self) -> bool {
        matches!(self, Kind::BigSpruce | Kind::BigJungle | Kind::DarkOak | Kind::PaleOak)
    }

    /// 树苗种类（木头名，2×2 种的）→ 长成什么。
    pub fn of(wood: &str, big: bool) -> Option<Kind> {
        Some(match (wood, big) {
            ("oak", false) => Kind::Oak,
            ("azalea", false) => Kind::Azalea,
            ("birch", false) => Kind::Birch,
            ("spruce", false) => Kind::Spruce,
            ("spruce", true) => Kind::BigSpruce,
            ("jungle", false) => Kind::Jungle,
            ("jungle", true) => Kind::BigJungle,
            ("acacia", false) => Kind::Acacia,
            ("dark_oak", true) => Kind::DarkOak,
            ("pale_oak", true) => Kind::PaleOak,
            ("mangrove", false) => Kind::Mangrove,
            ("cherry", false) => Kind::Cherry,
            ("poplar", false) => Kind::Poplar,
            _ => return None,
        })
    }
}

pub struct Shape {
    /// 相对树根那一格的位置。枝干在前（第一个是树根），树叶在后。
    pub cells: Vec<(IVec3, BlockId)>,
    /// 前几个是枝干。
    pub branches: usize,
    /// 树冠每一竖条：x, z, 最低, 最高（远景用）。
    pub crown: Vec<[i8; 4]>,
    /// 树冠从多高开始、到多高。
    pub low: i32,
    pub high: i32,
}

/// 这种树、这一段（1..=4）、第几个样子。
pub fn shape(kind: Kind, stage: u8, variant: u8) -> &'static Shape {
    static ALL: LazyLock<Vec<OnceLock<Shape>>> = LazyLock::new(|| (0..KINDS.len() * STAGES as usize * VARIANTS as usize).map(|_| OnceLock::new()).collect());
    let (s, v) = (stage.clamp(1, STAGES), variant % VARIANTS);
    let i = (kind as usize * STAGES as usize + s as usize - 1) * VARIANTS as usize + v as usize;
    ALL[i].get_or_init(|| grow(kind, s, v))
}

/// 这个位置的树固定用哪个样子（长大时前后要一致）。
pub fn variant_at(p: IVec3) -> u8 {
    (hash(p.x, p.z, 77) >> 9) as u8 % VARIANTS
}

pub fn hash(x: i32, z: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// 0..1。
pub fn hash01(x: i32, z: i32, salt: u32) -> f32 {
    (hash(x, z, salt) >> 8) as f32 / (1u32 << 24) as f32
}

struct Node {
    p: IVec3,
    parent: usize,
    part: u8,
    /// 2×2 树干：粗细已经定了。
    size: Option<u8>,
}

struct Plant {
    rng: u32,
    nodes: Vec<Node>,
    at: HashMap<IVec3, usize>,
    /// 树叶团：中心、水平半径、竖直半径。
    blobs: Vec<(Vec3, f32, f32)>,
}

/// 一般的树：高、从多高开始分杈、几根杈、杈多长、往上翘多少、越高越短多少、叶团多大、多扁、树梢叶团、根部半径（像素）、歪多少。
struct Form {
    h: [f32; 2],
    first: f32,
    n: [i32; 2],
    len: [f32; 2],
    rise: f32,
    taper: f32,
    blob: [f32; 2],
    flat: f32,
    top: f32,
    r: f32,
    lean: f32,
}

fn form(k: Kind) -> Form {
    let f = |h, first, n, len, rise, taper, blob, flat, top, r, lean| Form { h, first, n, len, rise, taper, blob, flat, top, r, lean };
    match k {
        Kind::Birch => f([9.0, 13.0], 0.5, [4, 6], [1.0, 2.0], 0.8, 0.3, [1.3, 1.8], 1.0, 1.6, 4.0, 0.03),
        Kind::Jungle | Kind::BigJungle => f([12.0, 17.0], 0.72, [4, 6], [2.5, 4.0], 0.35, 0.1, [1.8, 2.5], 0.6, 2.6, 6.0, 0.03),
        Kind::Acacia => f([6.0, 8.0], 0.55, [2, 4], [2.5, 4.0], 0.75, 0.0, [2.5, 3.2], 0.34, 2.9, 5.0, 0.4),
        Kind::Cherry => f([5.0, 7.0], 0.42, [4, 6], [3.2, 4.8], 0.55, 0.0, [2.2, 2.9], 0.6, 2.4, 7.0, 0.12),
        Kind::Poplar => f([12.0, 17.0], 0.16, [10, 14], [0.8, 1.3], 1.6, 0.2, [1.2, 1.6], 1.4, 1.2, 5.0, 0.0),
        Kind::Azalea => f([4.0, 6.0], 0.4, [3, 5], [1.5, 2.5], 0.5, 0.2, [1.6, 2.1], 0.75, 1.9, 5.0, 0.15),
        Kind::Mangrove => f([7.0, 10.0], 0.5, [5, 7], [2.0, 3.4], 0.4, 0.2, [1.7, 2.3], 0.7, 2.0, 5.0, 0.12),
        Kind::DarkOak | Kind::PaleOak => f([6.0, 8.0], 0.45, [5, 7], [2.5, 4.0], 0.35, 0.1, [1.9, 2.5], 0.6, 2.3, 8.0, 0.05),
        _ => f([6.5, 9.5], 0.42, [5, 7], [2.2, 3.6], 0.45, 0.35, [1.7, 2.4], 0.8, 2.2, 7.0, 0.08),
    }
}

impl Plant {
    fn rnd(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    fn between(&mut self, r: [f32; 2]) -> f32 {
        r[0] + (r[1] - r[0]) * self.rnd()
    }

    fn count(&mut self, r: [i32; 2]) -> i32 {
        r[0] + (self.rnd() * (r[1] - r[0] + 1) as f32) as i32
    }

    fn node(&mut self, p: IVec3, parent: usize, part: u8, size: Option<u8>) -> usize {
        self.nodes.push(Node { p, parent, part, size });
        self.at.insert(p, self.nodes.len() - 1);
        self.nodes.len() - 1
    }

    /// 从 `from` 往 `to` 一格一格长过去（每步只沿一个轴），返回梢。
    fn limb(&mut self, from: usize, to: IVec3) -> usize {
        let a = self.nodes[from].p;
        let total = (to - a).abs();
        let mut cur = from;
        let mut p = a;
        while p != to {
            let left = (to - p).abs();
            let share = |k: usize| if total[k] == 0 { -1.0 } else { left[k] as f32 / total[k] as f32 + if k == 1 { -0.01 } else { 0.0 } };
            let k = (0..3).max_by(|&i, &j| share(i).total_cmp(&share(j))).unwrap();
            p[k] += (to[k] - p[k]).signum();
            cur = match self.at.get(&p) {
                Some(&i) => i,
                None => self.node(p, cur, [X, Y, Z][k], None),
            };
        }
        cur
    }

    fn shoot(&mut self, from: usize, dir: Vec3, len: f32) -> usize {
        let to = self.nodes[from].p + (dir * len).round().as_ivec3();
        self.limb(from, to)
    }

    fn blob(&mut self, n: usize, r: f32, ry: f32) {
        let p = self.nodes[n].p.as_vec3();
        self.blobs.push((p, r, ry));
    }

    /// 最靠近高度 y 的树干节点。
    fn on_trunk(&self, trunk: &[usize], y: f32) -> usize {
        *trunk.iter().min_by(|&&a, &&b| (self.nodes[a].p.y as f32 - y).abs().total_cmp(&(self.nodes[b].p.y as f32 - y).abs())).unwrap()
    }

    /// 从树根到某个节点的一串。
    fn line(&self, mut n: usize) -> Vec<usize> {
        let mut v = vec![n];
        while n != 0 {
            n = self.nodes[n].parent;
            v.push(n);
        }
        v.reverse();
        v
    }

    fn common(&mut self, f: &Form, s: f32) {
        let h = (self.between(f.h) * s).round().max(2.0);
        let a = self.rnd() * std::f32::consts::TAU;
        let lean = Vec3::new(a.cos(), 0.0, a.sin()) * f.lean * h;
        // 歪的树先直着长一段
        let mid = self.limb(0, (lean * 0.15 + Vec3::Y * h * 0.45).round().as_ivec3());
        let top = self.limb(mid, (lean + Vec3::Y * h).round().as_ivec3());
        let trunk = self.line(top);
        let k = 0.45 + 0.55 * s;
        let r = (f.top * k).max(1.3);
        self.blob(top, r, (r * f.flat).max(0.9));
        let n = self.count(f.n);
        let a0 = self.rnd() * std::f32::consts::TAU;
        for i in 0..n {
            let t = i as f32 / n as f32;
            let (len, blob, wob) = (self.between(f.len), self.between(f.blob), self.rnd() - 0.5);
            let from = self.on_trunk(&trunk, h * (f.first + (0.96 - f.first) * t));
            let a = a0 + i as f32 * 2.4 + wob * 0.6;
            let len = len * s * (1.0 - f.taper * t);
            if len < 0.7 {
                continue;
            }
            let tip = self.shoot(from, Vec3::new(a.cos(), f.rise, a.sin()), len);
            let r = (blob * k).max(1.2);
            self.blob(tip, r, (r * f.flat).max(0.9));
        }
    }

    /// 云杉：一层一层的平枝，越往上越短。
    fn spruce(&mut self, top: usize, from: f32, reach: f32) {
        let trunk = self.line(top);
        let h = self.nodes[top].p.y as f32;
        let a0 = self.rnd() * std::f32::consts::TAU;
        let mut y = (h * from).max(1.0);
        let mut k = 0;
        while y < h - 0.5 {
            let t = (h - y) / (h * (1.0 - from));
            let len = 0.5 + reach * t.powf(0.8) * (0.85 + 0.3 * self.rnd());
            let n = self.on_trunk(&trunk, y);
            let c = self.nodes[n].p.as_vec3();
            if len > 1.2 {
                for i in 0..4 {
                    let a = a0 + k as f32 * 0.8 + i as f32 * std::f32::consts::FRAC_PI_2;
                    self.shoot(n, Vec3::new(a.cos(), -0.08, a.sin()), len * 0.8);
                }
            }
            self.blobs.push((c, len + 0.6, 0.55));
            self.blobs.push((c + Vec3::Y, (len - 0.5).max(1.0), 0.55));
            y += 2.0;
            k += 1;
        }
        let p = self.nodes[top].p.as_vec3();
        self.blobs.push((p, 1.0, 1.1));
        self.blobs.push((p + Vec3::Y, 0.4, 1.1));
    }

    /// 2×2 的粗干：高 h，半径 r0 → r1。返回顶层四块。
    fn column(&mut self, h: i32, r0: f32, r1: f32) -> [usize; 4] {
        let mut top = [0; 4];
        for y in -2..h {
            let r = r0 + (r1 - r0) * (y.max(0) as f32 / (h - 1).max(1) as f32);
            for (i, t) in top.iter_mut().enumerate() {
                let p = IVec3::new(i as i32 & 1, y, i as i32 >> 1);
                let parent = *t;
                let size = Some((r.round() as u8).clamp(9, 16) - 8);
                if let Some(&n) = self.at.get(&p) {
                    (self.nodes[n].part, self.nodes[n].size) = (QUARTER + i as u8, size);
                    *t = n;
                } else {
                    *t = self.node(p, parent, QUARTER + i as u8, size);
                }
            }
        }
        top
    }

    /// 从粗干顶上往外伸的大枝。
    fn crown(&mut self, h: i32, n: [i32; 2], len: [f32; 2], rise: f32, blob: [f32; 2], flat: f32) {
        let n = self.count(n);
        let a0 = self.rnd() * std::f32::consts::TAU;
        for i in 0..n {
            let a = a0 + i as f32 * std::f32::consts::TAU / n as f32 + (self.rnd() - 0.5) * 0.5;
            let (l, b, down) = (self.between(len), self.between(blob), (self.rnd() * 2.0) as i32);
            let d = Vec3::new(a.cos(), rise, a.sin());
            let start = IVec3::new((d.x > 0.0) as i32, h - 1 - down, (d.z > 0.0) as i32);
            let tip = self.shoot(self.at[&start], d, l);
            self.blob(tip, b, (b * flat).max(1.0));
            // 半路上再长一团，别让中间空着
            let half = self.nodes[self.at[&start]].p.as_vec3().lerp(self.nodes[tip].p.as_vec3(), 0.5);
            self.blobs.push((half + Vec3::Y, b * 0.9, (b * flat * 0.9).max(1.0)));
        }
        self.blobs.push((Vec3::new(0.5, h as f32 + rise * len[1] * 0.6, 0.5), blob[1] + 0.8, blob[1] * flat));
    }

    /// 红树的支柱根：从树干下半截斜着插进泥里。
    fn stilts(&mut self, trunk_h: f32) {
        let n = self.count([4, 6]);
        let a0 = self.rnd() * std::f32::consts::TAU;
        let trunk: Vec<usize> = (0..self.nodes.len()).filter(|&i| self.nodes[i].p.x == 0 && self.nodes[i].p.z == 0).collect();
        for i in 0..n {
            let a = a0 + i as f32 * std::f32::consts::TAU / n as f32;
            let up = 1.0 + self.rnd() * (trunk_h * 0.3).min(2.5);
            let from = self.on_trunk(&trunk, up);
            let out = 1.4 + self.rnd() * 1.4;
            let elbow = self.shoot(from, Vec3::new(a.cos(), -0.15, a.sin()), out);
            let p = self.nodes[elbow].p;
            self.limb(elbow, IVec3::new(p.x, -4, p.z));
        }
    }
}

fn grow(kind: Kind, stage: u8, variant: u8) -> Shape {
    let s = [0.34, 0.56, 0.78, 1.0][stage as usize - 1];
    let mut p = Plant { rng: hash(kind as i32, variant as i32, 5) | 1, nodes: Vec::new(), at: HashMap::new(), blobs: Vec::new() };
    let grown = stage == STAGES;
    let quarter = kind.big() && grown;
    p.node(IVec3::ZERO, 0, ROOT, None);
    let mut base = match kind {
        Kind::Spruce | Kind::BigSpruce if !quarter => {
            let h = (p.between([12.0, 18.0]) * s).round().max(3.0);
            let top = p.limb(0, IVec3::Y * h as i32);
            let reach = 3.3 * (0.35 + 0.65 * s);
            p.spruce(top, 0.2, reach);
            6.0
        }
        Kind::BigSpruce => {
            let h = p.between([22.0, 29.0]).round() as i32;
            let q = (h as f32 * 0.62) as i32;
            let t = p.column(q, 15.0, 9.0);
            let top = p.limb(t[0], IVec3::Y * h);
            p.spruce(top, 0.3, 4.4);
            8.0
        }
        Kind::BigJungle if quarter => {
            let h = p.between([17.0, 24.0]).round() as i32;
            p.column(h, 15.0, 10.0);
            p.crown(h, [6, 8], [4.0, 6.0], 0.5, [2.3, 3.0], 0.55);
            8.0
        }
        Kind::DarkOak | Kind::PaleOak if quarter => {
            let h = p.between([5.0, 7.0]).round() as i32;
            p.column(h, 16.0, 13.0);
            p.crown(h, [7, 9], [3.2, 5.2], 0.55, [2.2, 2.8], 0.6);
            8.0
        }
        _ => {
            let f = form(kind);
            p.common(&f, s);
            if kind == Kind::Mangrove {
                p.stilts(f.h[0] * s);
            }
            f.r
        }
    };
    if !grown {
        base = (base * [0.3, 0.5, 0.75][stage as usize - 1]).max(2.0);
    }

    // 粗细：从梢往根推
    let n = p.nodes.len();
    let mut area = vec![0.0f32; n];
    for i in (1..n).rev() {
        area[i] = area[i].max(1.0) + 0.12;
        let q = p.nodes[i].parent;
        if p.nodes[i].size.is_none() && q != i {
            area[q] += area[i];
        }
    }
    let widest = (0..n).filter(|&i| p.nodes[i].size.is_none()).map(|i| area[i]).fold(1.5, f32::max).sqrt();
    let wood = branch::wood(kind.wood());
    let mut cells: Vec<(IVec3, BlockId)> = Vec::new();
    for (i, q) in p.nodes.iter().enumerate() {
        let r = 1.0 + (area[i].max(1.0).sqrt() - 1.0) / (widest - 1.0) * (base - 1.0);
        let size = q.size.unwrap_or((r.round() as u8).clamp(1, 8));
        cells.push((q.p, Branch { wood, part: q.part, size, wet: false }.id()));
    }
    let branches = cells.len();

    // 树叶团
    let mut leaves: HashMap<IVec3, u32> = HashMap::new();
    for (bi, &(c, r, ry)) in p.blobs.iter().enumerate() {
        let (rx, ryi) = (r.ceil() as i32, ry.ceil() as i32);
        let m = c.round().as_ivec3();
        for y in -ryi..=ryi {
            for z in -rx..=rx {
                for x in -rx..=rx {
                    let q = m + IVec3::new(x, y, z);
                    let d = (q.as_vec3() - c) / Vec3::new(r, ry, r);
                    let ragged = hash01(q.x * 31 + q.y, q.z * 17 + bi as i32, 9) * 0.35;
                    if d.length_squared() <= 1.12 - ragged && !p.at.contains_key(&q) && (q.y > 0 || kind == Kind::Azalea && q.y >= 0) {
                        leaves.insert(q, 0);
                    }
                }
            }
        }
    }
    // 离枝干几格；够不着的不要
    let mut edge: Vec<IVec3> = p.nodes.iter().map(|n| n.p).collect();
    for k in 1..=6 {
        let mut next = Vec::new();
        for c in edge {
            for d in DIR_VEC {
                let q = c + IVec3::from(d);
                if let Some(v) = leaves.get_mut(&q).filter(|v| **v == 0) {
                    *v = k;
                    next.push(q);
                }
            }
        }
        edge = next;
    }
    let leaf = reg().default_of(kind.leaves(variant)).unwrap_or(crate::AIR);
    let by_distance: [BlockId; 7] = std::array::from_fn(|k| reg().with(leaf, "distance", &k.max(1).to_string()));
    let mut crown: HashMap<(i32, i32), (i32, i32)> = HashMap::new();
    let mut list: Vec<(IVec3, BlockId)> = leaves.into_iter().filter(|l| l.1 > 0).map(|(q, d)| (q, by_distance[d as usize])).collect();
    list.sort_by_key(|(q, _)| (q.y, q.z, q.x));
    for (q, _) in &list {
        let e = crown.entry((q.x, q.z)).or_insert((q.y, q.y));
        *e = (e.0.min(q.y), e.1.max(q.y));
    }
    cells.extend(&list);
    let mut crown: Vec<[i8; 4]> = crown.into_iter().map(|((x, z), (a, b))| [x as i8, z as i8, a as i8, b as i8]).collect();
    crown.sort();
    Shape {
        cells,
        branches,
        low: list.first().map_or(1, |c| c.0.y),
        high: list.last().map_or(1, |c| c.0.y),
        crown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape() {
        for k in KINDS {
            for stage in 1..=STAGES {
                let mut sum = [0usize; 2];
                let (mut tall, mut wide) = (0, 0);
                for v in 0..VARIANTS {
                    let s = shape(k, stage, v);
                    let set: std::collections::HashSet<IVec3> = s.cells.iter().map(|c| c.0).collect();
                    assert_eq!(set.len(), s.cells.len(), "{k:?} {stage} {v} 有重复的格子");
                    assert_eq!(s.cells[0].0, IVec3::ZERO);
                    assert!(s.cells.iter().all(|c| c.0.x.abs() <= 14 && c.0.z.abs() <= 14), "{k:?} 太宽");
                    assert!(s.branches < s.cells.len(), "{k:?} {stage} 没有树叶");
                    // 枝干全部连着树根
                    let wood: std::collections::HashSet<IVec3> = s.cells[..s.branches].iter().map(|c| c.0).collect();
                    let mut seen = std::collections::HashSet::from([IVec3::ZERO]);
                    let mut todo = vec![IVec3::ZERO];
                    while let Some(p) = todo.pop() {
                        for d in DIR_VEC {
                            let q = p + IVec3::from(d);
                            if wood.contains(&q) && seen.insert(q) {
                                todo.push(q);
                            }
                        }
                    }
                    assert_eq!(seen.len(), wood.len(), "{k:?} {stage} {v} 有悬空的枝");
                    sum[0] += s.branches;
                    sum[1] += s.cells.len() - s.branches;
                    tall = tall.max(s.high);
                    wide = wide.max(s.crown.iter().map(|c| c[0].abs().max(c[1].abs())).max().unwrap());
                }
                println!("{k:?} {stage}：枝 {} 叶 {} 最高 {tall} 最宽 {wide}", sum[0] / 16, sum[1] / 16);
            }
        }
    }
}
