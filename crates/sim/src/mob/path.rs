//! 找路。平时走直线（先沿线试探一遍能不能走），直线走不通又非去不可时才用 A*，而且每刻总共只许展开有限个格子。

use super::{Kind, Land};
use crate::collide::Blocks;
use crate::level::View;
use glam::IVec3;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use world::blocks::{flag, reg};

/// 一次最多展开几个格子；每刻所有动物一共几个。
const NODES: u32 = 220;
pub const BUDGET: u32 = 600;

/// 这一格能不能把身子放进去：0 能，1 挡住了，2 危险（岩浆、火、仙人掌），3 水。
fn cell(w: &Land<impl View>, p: IVec3) -> u8 {
    let id = w.block(p.x, p.y, p.z);
    if id == world::AIR {
        return 0;
    }
    let r = reg();
    let s = r.state(id);
    if s.lava() {
        return 2;
    }
    if s.flag(flag::PASSABLE) {
        return 0;
    }
    if s.flag(flag::BLOCKS_MOTION) || !r.collision(id).is_empty() {
        // 地毯、雪、半砖这种矮的可以踩过去，由 stand 处理
        let top = w.collision_top(p.x, p.y, p.z).unwrap_or(0.0);
        return if r.block(id).name == "cactus" { 2 } else if top <= 0.2 { 0 } else { 1 };
    }
    if s.fluid != 0 {
        return 3;
    }
    match r.block(id).name {
        "fire" | "soul_fire" | "sweet_berry_bush" | "powder_snow" | "cobweb" => 2,
        _ => 0,
    }
}

/// 站不站得住：脚下有东西，身子那几格是空的。
fn stand(w: &Land<impl View>, p: IVec3, tall: i32, swim: bool) -> bool {
    let feet = cell(w, p);
    if feet == 3 && swim {
        return cell(w, p + IVec3::Y) == 0;
    }
    if feet != 0 || (1..tall).any(|k| cell(w, p + IVec3::Y * k) != 0) {
        return false;
    }
    let b = w.block(p.x, p.y - 1, p.z);
    if b == world::AIR {
        return false;
    }
    // 栅栏、墙这种高一格半的不算能站
    let r = reg();
    let below = p - IVec3::Y;
    r.block(b).name != "cactus" && r.block(b).name != "magma_block" && w.collision_top(below.x, below.y, below.z).is_some_and(|t| (0.01..=1.0).contains(&t)) && !r.state(b).lava()
}

/// 走到旁边那一列以后脚在哪一格；最多上 1 格、下 3 格。
fn settle(w: &Land<impl View>, x: i32, y: i32, z: i32, tall: i32, swim: bool) -> Option<i32> {
    [0, 1, -1, -2, -3].into_iter().map(|d| y + d).find(|&yy| stand(w, IVec3::new(x, yy, z), tall, swim) && (yy >= y || cell(w, IVec3::new(x, y, z)) == 0))
}

/// 这种动物站不站得进这一格。
pub fn stands(w: &Land<impl View>, kind: Kind, p: IVec3) -> bool {
    stand(w, p, tall(kind), false)
}

fn tall(kind: Kind) -> i32 {
    // `Mth.floor(getBbHeight() + 1)`，矮的照引擎原来的算法
    match kind.spec().size[1] {
        h if h > 2.0 => 3,
        h if h > 1.0 => 2,
        _ => 1,
    }
}

/// 从 a 直着走到 b 行不行；行就返回到了以后脚在哪一格。
pub fn line(w: &Land<impl View>, kind: Kind, a: IVec3, b: IVec3, swim: bool) -> Option<i32> {
    let (h, mut y) = (tall(kind), a.y);
    let d = (b - a).as_vec3();
    let n = d.x.abs().max(d.z.abs()).ceil() as i32;
    let wide = kind.spec().size[0] > 1.0;
    let mut last = (a.x, a.z);
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let (x, z) = ((a.x as f32 + d.x * t).round() as i32, (a.z as f32 + d.z * t).round() as i32);
        let y0 = y;
        y = settle(w, x, y, z, h, swim)?;
        // 胖的不能从窄缝和斜角里挤过去
        if (wide || x != last.0 && z != last.1) && y >= y0 {
            let side = |x, z| cell(w, IVec3::new(x, y + 1, z)) == 1;
            if side(last.0, z) || side(x, last.1) || wide && (side(x + (z - last.1), z + (x - last.0)) || side(x - (z - last.1), z - (x - last.0))) {
                return None;
            }
        }
        last = (x, z);
    }
    Some(y)
}

/// A* 用的草稿纸，反复用不重新分配。
#[derive(Default)]
pub struct Finder {
    open: BinaryHeap<Reverse<(u32, u32, [i32; 3])>>,
    seen: HashMap<IVec3, (IVec3, u32)>,
    pub budget: u32,
}

impl Finder {
    /// 返回倒着放的路点（下一步在最后）。够不着时走到离目标最近的地方。
    pub fn find(&mut self, w: &Land<impl View>, kind: Kind, from: IVec3, to: IVec3, out: &mut Vec<IVec3>) -> bool {
        out.clear();
        let dist = |a: IVec3| {
            let d = (a - to).abs();
            (d.x.max(d.z) * 10 + d.x.min(d.z) * 4 + d.y * 10) as u32
        };
        self.open.clear();
        self.seen.clear();
        self.open.push(Reverse((dist(from), 0, from.to_array())));
        self.seen.insert(from, (from, 0));
        let (h, mut best, mut left) = (tall(kind), (dist(from), from), NODES.min(self.budget));
        while let Some(Reverse((_, g, p))) = self.open.pop() {
            let p = IVec3::from_array(p);
            if self.seen[&p].1 < g {
                continue;
            }
            let d = dist(p);
            if d < best.0 {
                best = (d, p);
            }
            if d == 0 || left == 0 {
                break;
            }
            left -= 1;
            self.budget -= 1;
            let mut ok = [false; 4];
            for (k, (dx, dz)) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)].into_iter().enumerate() {
                // 斜着走要求两边都通
                if k >= 4 && !(ok[if dx > 0 { 0 } else { 1 }] && ok[if dz > 0 { 2 } else { 3 }]) {
                    continue;
                }
                let Some(y) = settle(w, p.x + dx, p.y, p.z + dz, h, false) else { continue };
                if k < 4 {
                    ok[k] = y == p.y;
                }
                let q = IVec3::new(p.x + dx, y, p.z + dz);
                let g2 = g + if k < 4 { 10 } else { 14 } + (y != p.y) as u32 * 5;
                if self.seen.get(&q).is_none_or(|s| g2 < s.1) {
                    self.seen.insert(q, (p, g2));
                    self.open.push(Reverse((g2 + dist(q), g2, q.to_array())));
                }
            }
        }
        self.trace(from, best.1, out)
    }

    /// 从 `to` 倒着数回 `from`；一步也没有是 false。
    fn trace(&self, from: IVec3, to: IVec3, out: &mut Vec<IVec3>) -> bool {
        let mut p = to;
        while p != from {
            out.push(p);
            p = self.seen[&p].0;
        }
        !out.is_empty()
    }

    /// 在水里找路（`SwimNodeEvaluator`）：上下左右前后都能走，同一层里两边都通的能斜着走。`size` 是占几格宽、几格高。
    pub fn swim(&mut self, w: &Land<impl View>, size: [i32; 2], from: IVec3, to: IVec3, out: &mut Vec<IVec3>) -> bool {
        const STEPS: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y];
        out.clear();
        let dist = |a: IVec3| {
            let d = (a - to).abs();
            (d.x.max(d.z) * 10 + d.x.min(d.z) * 4 + d.y * 10) as u32
        };
        self.open.clear();
        self.seen.clear();
        self.open.push(Reverse((dist(from), 0, from.to_array())));
        self.seen.insert(from, (from, 0));
        let (mut best, mut left) = ((dist(from), from), NODES.min(self.budget));
        while let Some(Reverse((_, g, p))) = self.open.pop() {
            let p = IVec3::from_array(p);
            if self.seen[&p].1 < g {
                continue;
            }
            if dist(p) < best.0 {
                best = (dist(p), p);
            }
            if dist(p) == 0 || left == 0 {
                break;
            }
            left -= 1;
            self.budget -= 1;
            let ok = STEPS.map(|d| super::ai::swim::swims(w, p + d, size));
            let straight = (0..6).filter(|&k| ok[k]).map(|k| (STEPS[k], 10));
            let corners = [(0, 2), (0, 3), (1, 2), (1, 3)].into_iter().filter(|&(a, b)| ok[a] && ok[b]).map(|(a, b)| (STEPS[a] + STEPS[b], 14));
            for (d, cost) in straight.chain(corners.filter(|c| super::ai::swim::swims(w, p + c.0, size))) {
                let (q, g2) = (p + d, g + cost);
                if self.seen.get(&q).is_none_or(|s| g2 < s.1) {
                    self.seen.insert(q, (p, g2));
                    self.open.push(Reverse((g2 + dist(q), g2, q.to_array())));
                }
            }
        }
        self.trace(from, best.1, out)
    }
}
