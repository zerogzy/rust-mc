//! 找路。平时走直线（先沿线试探一遍能不能走），直线走不通又非去不可时才用 A*，而且每刻总共只许展开有限个格子。

use super::{Kind, Land};
use crate::collide::Blocks;
use crate::level::{self, View};
use crate::place::{is_rail, on};
use glam::IVec3;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use world::BlockId;
use world::blocks::{flag, reg};

/// 一次最多展开几个格子；每刻所有动物一共几个。
const NODES: u32 = 220;
pub const BUDGET: u32 = 600;
/// 有 `Brain` 的生物每刻一共展开几个格子：用完了这一刻不再开始新的，正在找的找完（vanilla-extra-villagers design.md D8）。
pub const BRAIN_BUDGET: i32 = 4096;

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

pub(super) fn is_door(id: BlockId) -> bool {
    id != world::AIR && level::kind(id) == level::Kind::Door
}

/// 是不是生物会开关的门（标签 `mob_interactable_doors`）；是的话开着没有。
pub fn mob_door(id: BlockId) -> Option<bool> {
    (is_door(id) && reg().tag(id, "mob_interactable_doors")).then(|| on(id, "open"))
}

/// 给有 `Brain` 的生物用的 [`cell`]（照 `WalkNodeEvaluator`）：开着的门过得去，`opens` 是会开门的，能用手开的关着也过得去；
/// 铁轨只有本来就在铁轨上的（`on_rail`）能走；火、蜘蛛网过得去，火的代价由 [`malus`] 算。
fn walk_cell(w: &Land<impl View>, p: IVec3, opens: bool, on_rail: bool) -> u8 {
    let id = w.block(p.x, p.y, p.z);
    if id == world::AIR {
        return 0;
    }
    if is_door(id) {
        return !(on(id, "open") || opens && crate::uses::opens_by_hand(id)) as u8;
    }
    if !on_rail && is_rail(id) {
        return 1;
    }
    match cell(w, p) {
        2 if matches!(reg().block(id).name, "fire" | "soul_fire" | "cobweb") => 0,
        c => c,
    }
}

/// 一格方块让找路加多少代价（`PathType`），只分得出代价的那几种。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Danger {
    None,
    /// 水、岩浆、仙人掌、甜浆果丛：站不到上面，在旁边走加 8。
    Beside,
    /// 着着火的：站在里面、站在上面加 16，在旁边走加 8。
    Fire,
    Honey,
    /// 凋灵玫瑰、滴水石锥：不加，但是先碰到它就不再看别的。
    Cautious,
}

fn danger(id: BlockId) -> Danger {
    if id == world::AIR {
        return Danger::None;
    }
    let r = reg();
    match r.block(id).name {
        "cactus" | "sweet_berry_bush" => Danger::Beside,
        "honey_block" => Danger::Honey,
        "wither_rose" => Danger::Cautious,
        _ if r.tag(id, "speleothems") => Danger::Cautious,
        _ if r.state(id).lava() => Danger::Beside,
        _ if super::natural::burning(id) => Danger::Fire,
        // 挡路的含水方块是 BLOCKED，不是 WATER
        _ if r.state(id).fluid != 0 && !r.state(id).flag(flag::BLOCKS_MOTION) => Danger::Beside,
        _ => Danger::None,
    }
}

/// 站在 `p`、身子占 `tall` 格高时加的代价，十分之一格（`PathType.getMalus`）；`p` 在水里的不归它算。
fn malus(w: &Land<impl View>, p: IVec3, tall: i32) -> u32 {
    let at = |p: IVec3| danger(w.block(p.x, p.y, p.z));
    if (0..tall).any(|k| at(p + IVec3::Y * k) == Danger::Fire) {
        return 160;
    }
    // 脚这一格是门、铁轨、活板门这些有自己种类的，不看脚下和旁边
    let id = w.block(p.x, p.y, p.z);
    if id != world::AIR && (at(p) == Danger::Cautious || is_door(id) || is_rail(id) || reg().tag(id, "trapdoors")) {
        return 0;
    }
    match at(p - IVec3::Y) {
        Danger::Fire => return 160,
        Danger::Honey => return 80,
        Danger::Cautious => return 0,
        Danger::None | Danger::Beside => {}
    }
    // checkNeighbourBlocks：照原版的先后，先碰到的算数
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in (-1..=1).filter(|dz| dx != 0 || *dz != 0) {
                match at(p + IVec3::new(dx, dy, dz)) {
                    Danger::Beside | Danger::Fire => return 80,
                    Danger::Cautious => return 0,
                    Danger::None | Danger::Honey => {}
                }
            }
        }
    }
    0
}

/// 站不站得住：脚下有东西，身子那几格是空的。
fn stand(w: &Land<impl View>, p: IVec3, tall: i32, swim: bool) -> bool {
    stand_by(w, &|p| cell(w, p), p, tall, swim, false)
}

/// 同上，每一格放不放得下身子由 `cell` 说；`magma` 是岩浆块上也站。
fn stand_by(w: &Land<impl View>, cell: &impl Fn(IVec3) -> u8, p: IVec3, tall: i32, swim: bool, magma: bool) -> bool {
    let feet = cell(p);
    if feet == 3 && swim {
        return cell(p + IVec3::Y) == 0;
    }
    if feet != 0 || (1..tall).any(|k| cell(p + IVec3::Y * k) != 0) {
        return false;
    }
    let b = w.block(p.x, p.y - 1, p.z);
    if b == world::AIR {
        return false;
    }
    // 栅栏、墙这种高一格半的不算能站
    let r = reg();
    let below = p - IVec3::Y;
    r.block(b).name != "cactus" && (magma || r.block(b).name != "magma_block") && w.collision_top(below.x, below.y, below.z).is_some_and(|t| (0.01..=1.0).contains(&t)) && !r.state(b).lava()
}

/// 走到旁边那一列以后脚在哪一格；最多上 1 格、下 3 格。
fn settle(w: &Land<impl View>, x: i32, y: i32, z: i32, tall: i32, swim: bool) -> Option<i32> {
    settle_by(&|p| cell(w, p), &|p| stand(w, p, tall, swim), x, y, z)
}

fn settle_by(cell: &impl Fn(IVec3) -> u8, stand: &impl Fn(IVec3) -> bool, x: i32, y: i32, z: i32) -> Option<i32> {
    [0, 1, -1, -2, -3].into_iter().map(|d| y + d).find(|&yy| stand(IVec3::new(x, yy, z)) && (yy >= y || cell(IVec3::new(x, y, z)) == 0))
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
    /// [`Self::search`] 用的：从哪来、代价、走了多长（十分之一格）。
    trail: HashMap<IVec3, (IVec3, u32, u32)>,
    pub brain_budget: i32,
}

/// [`Finder::search`] 找什么。
pub struct Search<'a> {
    /// 身子占几格高（`floor(getBbHeight() + 1)`，照现在的碰撞箱，小的矮）。
    pub tall: i32,
    pub from: IVec3,
    pub to: &'a [IVec3],
    /// 离目标几格（曼哈顿距离）算到。
    pub reach: i32,
    /// 路最长几格。
    pub length: f32,
    /// 最多展开几个格子。
    pub nodes: u32,
    /// 会不会开门。
    pub doors: bool,
}

impl Finder {
    /// `PathFinder.findPath`：给有 `Brain` 的生物找路。返回从 `from` 开始的路、去的是第几个目标、走不走得到。
    /// 好几个目标走得到时取路最短的；都走不到时取离得最近的，路停在离它最近的地方。
    /// 门：开着的能过，会开门的把能用手开的也当能过，这种关着的不斜着进、也不贴着它斜着走。水里、水边、火和仙人掌旁边加代价。
    pub fn search(&mut self, w: &Land<impl View>, s: &Search) -> (Vec<IVec3>, usize, bool) {
        let id = |p: IVec3| w.block(p.x, p.y, p.z);
        let on_rail = is_rail(id(s.from)) || is_rail(id(s.from - IVec3::Y));
        let cell = |p| walk_cell(w, p, s.doors, on_rail);
        let stand = |p| stand_by(w, &cell, p, s.tall, true, true);
        // WALKABLE_DOOR：走到跟前再开的
        let shut = |p: IVec3| is_door(id(p)) && !on(id(p), "open");
        let far = |a: IVec3, b: IVec3| ((a - b).as_vec3().length() * 10.0) as u32;
        let near = |p: IVec3, t: IVec3| {
            let d = (p - t).abs();
            d.x + d.y + d.z
        };
        let limit = (s.length * 10.0) as u32;
        // 每个目标：见过的格子里离它最近的
        let mut best: Vec<(u32, IVec3)> = s.to.iter().map(|&t| (far(s.from, t), s.from)).collect();
        let start = best.iter().map(|b| b.0).min().unwrap_or(0);
        self.open.clear();
        self.trail.clear();
        self.open.push(Reverse((start, 0, s.from.to_array())));
        self.trail.insert(s.from, (s.from, 0, 0));
        let (mut count, mut reached) = (0, Vec::new());
        while let Some(Reverse((_, g, p))) = self.open.pop() {
            let p = IVec3::from_array(p);
            let walked = match self.trail[&p] {
                (_, best_g, _) if best_g < g => continue, // 后来找到了更近的走法
                t => t.2,
            };
            count += 1;
            if count >= s.nodes {
                break;
            }
            reached.extend((0..s.to.len()).filter(|&i| near(p, s.to[i]) <= s.reach));
            if !reached.is_empty() {
                break;
            }
            if far(p, s.from) >= limit {
                continue;
            }
            let mut ok = [false; 4];
            for (k, (dx, dz)) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)].into_iter().enumerate() {
                if k >= 4 && !(ok[if dx > 0 { 0 } else { 1 }] && ok[if dz > 0 { 2 } else { 3 }]) {
                    continue;
                }
                let Some(y) = settle_by(&cell, &stand, p.x + dx, p.y, p.z + dz) else { continue };
                let q = IVec3::new(p.x + dx, y, p.z + dz);
                if shut(q) {
                    if k >= 4 {
                        continue;
                    }
                } else if k < 4 {
                    // 两边低下去的也能斜着走
                    ok[k] = y <= p.y;
                }
                let step = far(p, q);
                let walked2 = walked + step;
                // 不算格子的代价就已经不比原来的近：省得去看它周围
                let known = self.trail.get(&q).map(|t| t.1);
                if walked2 >= limit || known.is_some_and(|t| g + step >= t) {
                    continue;
                }
                let g2 = g + step + if cell(q) == 3 { 80 } else { malus(w, q, s.tall) };
                if known.is_some_and(|t| g2 >= t) {
                    continue;
                }
                let mut left = u32::MAX;
                for (b, &t) in best.iter_mut().zip(s.to) {
                    let d = far(q, t);
                    left = left.min(d);
                    if d < b.0 {
                        *b = (d, q);
                    }
                }
                self.trail.insert(q, (p, g2, walked2));
                self.open.push(Reverse((g2 + left * 3 / 2, g2, q.to_array())));
            }
        }
        self.brain_budget -= count as i32;
        let paths = |i: usize| {
            let mut l = vec![best[i].1];
            while let Some(&p) = l.last().filter(|p| **p != s.from) {
                l.push(self.trail[&p].0);
            }
            l.reverse();
            l
        };
        let all: Vec<usize> = (0..s.to.len()).collect();
        let arrived = !reached.is_empty();
        let (i, l) = if arrived { &reached } else { &all }
            .iter()
            .map(|&i| (i, paths(i)))
            .min_by_key(|(i, l)| (if arrived { 0 } else { near(l[l.len() - 1], s.to[*i]) }, l.len()))
            .expect("至少一个目标");
        (l, i, arrived)
    }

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
