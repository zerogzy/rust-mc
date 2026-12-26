//! 砍树会倒：一段枝干没了（挖、炸、烧、底下的地没了），看剩下的还接不接着树根；
//! 不接的那一截连着它的树叶变成一个整体，往离人远的方向倒下去，砸到东西就散成木头。

use glam::{DQuat, DVec3, IVec3};
use std::sync::Arc;
use world::blocks::reg;
use world::branch::{self, Branch, QUARTER};
use world::fast::{Map, Set};
use world::{AIR, BlockId};

use crate::item::Stack;
use crate::level::{Event, Kind, kind};
use crate::place::{DOWN, Edits, tag, vec};
use crate::rules::{Loot, rules};

/// 正在倒的树。
#[derive(Clone, Debug, PartialEq)]
pub struct Timber {
    pub id: u32,
    /// 绕着转的那一点（世界坐标），以及上一刻的。
    pub pos: DVec3,
    pub old: DVec3,
    /// 往哪边倒（水平单位向量）、倒了多少（弧度）、每刻多少。
    pub dir: DVec3,
    pub angle: f64,
    pub angle_o: f64,
    spin: f64,
    fall: f64,
    /// 各格相对 origin 的位置；枝干在前。
    pub cells: Arc<Vec<(IVec3, BlockId)>>,
    pub branches: usize,
    pub origin: IVec3,
    /// 转轴在格子坐标里的位置。
    pub hinge: DVec3,
    height: f64,
    age: u32,
}

impl Timber {
    /// 格子坐标 c → 世界坐标：位置 + 旋转 × (c − hinge)。
    pub fn pose(&self, pt: f64) -> (DVec3, DQuat) {
        let a = self.angle_o + (self.angle - self.angle_o) * pt;
        (self.old.lerp(self.pos, pt), DQuat::from_axis_angle(DVec3::new(self.dir.z, 0.0, -self.dir.x), a))
    }
}

impl Timber {
    /// 联机的副本：只用来画，不走。
    #[allow(clippy::too_many_arguments)]
    pub fn replica(id: u32, pos: DVec3, dir: DVec3, angle: f64, cells: Arc<Vec<(IVec3, BlockId)>>, branches: usize, origin: IVec3, hinge: DVec3) -> Timber {
        Timber { id, pos, old: pos, dir, angle, angle_o: angle, spin: 0.0, fall: 0.0, cells, branches, origin, hinge, height: 1.0, age: 0 }
    }

    /// 存档时还没倒完：当成已经散开的原木（落下的方块）。
    pub fn logs(&self) -> Vec<(DVec3, BlockId)> {
        let n = (self.cells[..self.branches].iter().map(|c| volume(branch::of(c.1).unwrap())).sum::<f32>().round() as usize).clamp(1, 64);
        let Some(id) = reg().item_id(self.cells[0].1) else { return Vec::new() };
        let h = (self.height as usize).max(1);
        (0..n).map(|k| ((self.pos + self.dir * (k % h) as f64).floor() + DVec3::new(0.5, 1.0 + (k / h) as f64, 0.5), id)).collect()
    }
}

/// 最多看这么多格枝干，再大当它倒不了。
const MOST: usize = 4000;

/// 这一段枝干合多少根原木。
pub fn volume(b: Branch) -> f32 {
    let r = b.radius() as f32;
    if b.part >= QUARTER { r * r / 256.0 } else { (r / 8.0).powf(1.4) }
}

/// 挖多硬：细枝一碰就断，粗树干要好几倍。
pub fn hardness(b: Branch) -> f32 {
    (2.0 * (0.12 + volume(b))).min(3.0)
}

impl Edits<'_> {
    fn same_wood(&self, p: IVec3, wood: u8) -> Option<Branch> {
        branch::of(self.get(p)).filter(|b| b.wood == wood)
    }

    /// 扎在地上：树干底、粗树干，底下是实的。
    fn rooted(&self, p: IVec3, b: Branch) -> bool {
        if !b.rooted() && b.part < QUARTER {
            return false;
        }
        let below = self.get(p + vec(DOWN));
        branch::of(below).is_none() && kind(below) != Kind::Leaves && !reg().collision(below).is_empty()
    }

    /// 从 q 连出去的同种枝干；down 时只往一样粗或更细的走。太大或没加载全时没有。
    fn clump(&self, q: IVec3, b: Branch, down: bool) -> Option<Map<IVec3, Branch>> {
        let mut all: Map<IVec3, Branch> = Default::default();
        let mut todo = vec![(q, b.radius())];
        all.insert(q, b);
        while let Some((c, r)) = todo.pop() {
            if all.len() > MOST || !self.loaded_at(c) {
                return None;
            }
            for d in 0..6 {
                let n = c + vec(d);
                if let Some(nb) = self.same_wood(n, b.wood).filter(|o| !(down && o.radius() > r) && !all.contains_key(&n)) {
                    all.insert(n, nb);
                    todo.push((n, nb.radius()));
                }
            }
        }
        Some(all)
    }

    /// 处理这一批断口（Edits::flush 里调用）。
    pub(crate) fn fell(&mut self) {
        let cuts = std::mem::take(&mut self.lv.cut);
        let mut seen: Set<IVec3> = Default::default();
        for &p in &cuts {
            for d in 0..6 {
                let q = p + vec(d);
                let Some(b) = branch::of(self.get(q)).filter(|_| !seen.contains(&q)) else { continue };
                // 整个连在一起的一团
                // 密林里一片树全连着，太大了就只看断口往梢去、越走越细的这部分
                let Some(all) = self.clump(q, b, false).or_else(|| self.clump(q, b, true)) else {
                    seen.insert(q);
                    continue;
                };
                seen.extend(all.keys());
                // 从扎根的地方往梢走，只能越走越细：旁边另一棵树的细枝碰着，撑不住这边的树干
                // （没收进来的更粗的枝干当它是撑得住的）
                let propped = |p: IVec3, b: Branch| (0..6).map(|d| p + vec(d)).any(|n| !all.contains_key(&n) && self.same_wood(n, b.wood).is_some_and(|o| o.radius() >= b.radius()));
                let mut todo: Vec<IVec3> = all.iter().filter(|(p, b)| self.rooted(**p, **b) || propped(**p, **b)).map(|(p, _)| *p).collect();
                let mut held: Set<IVec3> = todo.iter().copied().collect();
                while let Some(c) = todo.pop() {
                    let r = all[&c].radius();
                    for d in 0..6 {
                        let n = c + vec(d);
                        if all.get(&n).is_some_and(|b| b.radius() <= r) && held.insert(n) {
                            todo.push(n);
                        }
                    }
                }
                let mut loose: Vec<IVec3> = all.keys().filter(|p| !held.contains(*p)).copied().collect();
                loose.sort_by_key(|p| (p.y, p.x, p.z));
                // 掉下来的可能是互不相连的几截
                let mut left: Set<IVec3> = loose.iter().copied().collect();
                for p0 in loose {
                    if !left.remove(&p0) {
                        continue;
                    }
                    let mut part = vec![p0];
                    let mut i = 0;
                    while i < part.len() {
                        for d in 0..6 {
                            let n = part[i] + vec(d);
                            if left.remove(&n) {
                                part.push(n);
                            }
                        }
                        i += 1;
                    }
                    // 密林里树和树穿插着长，本来就有接不上的零碎；只管接着断口的
                    if part.iter().any(|q| (*q - p).abs().element_sum() == 1) {
                        self.topple(p, part);
                    }
                }
            }
        }
        // 上面搬走方块又会记下断口，都是自己弄的
        self.lv.cut.clear();
    }

    /// 离这些枝干比离别的枝干近的树叶。
    fn crown(&self, wood: &[IVec3]) -> Vec<IVec3> {
        let mine: Set<IVec3> = wood.iter().copied().collect();
        let leaf = |p: IVec3| {
            let id = self.get(p);
            kind(id) == Kind::Leaves && !reg().is(id, "persistent", "true")
        };
        let spread = |from: Vec<IVec3>, within: Option<&Map<IVec3, u32>>| {
            let mut dist: Map<IVec3, u32> = Default::default();
            let mut edge = from;
            for k in 1..=6 {
                let mut next = Vec::new();
                for p in edge {
                    for d in 0..6 {
                        let q = p + vec(d);
                        if !dist.contains_key(&q) && within.map_or_else(|| leaf(q), |w| w.contains_key(&q)) {
                            dist.insert(q, k);
                            next.push(q);
                        }
                    }
                }
                edge = next;
            }
            dist
        };
        let near = spread(wood.to_vec(), None);
        let mut others: Set<IVec3> = Default::default();
        for &p in near.keys() {
            for d in 0..6 {
                let q = p + vec(d);
                if !mine.contains(&q) && tag(self.get(q), "logs") {
                    others.insert(q);
                }
            }
        }
        let theirs = spread(others.into_iter().collect(), Some(&near));
        let mut out: Vec<IVec3> = near.iter().filter(|(p, k)| theirs.get(*p).is_none_or(|t| *k <= t)).map(|(p, _)| *p).collect();
        out.sort_by_key(|p| (p.y, p.x, p.z));
        out
    }

    fn topple(&mut self, cut: IVec3, wood: Vec<IVec3>) {
        let leaves = self.crown(&wood);
        if wood.len() <= 1 && leaves.is_empty() {
            let id = self.get(wood[0]);
            return self.destroy(wood[0], id, None, true);
        }
        let low = wood.iter().map(|p| p.y).min().unwrap();
        let mid = |it: &mut dyn Iterator<Item = &IVec3>| {
            let (mut s, mut n) = (DVec3::ZERO, 0.0);
            for p in it {
                (s, n) = (s + p.as_dvec3() + 0.5, n + 1.0);
            }
            s / f64::max(n, 1.0)
        };
        // 断口上面接着的那几格是转轴；断口不在底下的（折断的树杈）绕断口转
        let standing = wood.iter().any(|p| p.y == low && p.y >= cut.y && (*p - cut).abs().max_element() <= 2);
        let hinge = if standing {
            mid(&mut wood.iter().filter(|p| p.y == low)).with_y(low as f64)
        } else {
            wood.iter().min_by_key(|p| (**p - cut).abs().element_sum()).unwrap().as_dvec3() + 0.5
        };
        let body = mid(&mut wood.iter()) - hinge;
        let flat = |v: DVec3| v.with_y(0.0);
        // 朝离得最近的玩家（砍树的那个）的反方向倒
        let away = self.lv.bodies.iter().filter(|b| b.is_player()).map(|b| hinge - DVec3::new((b.bbox.min.x + b.bbox.max.x) / 2.0, hinge.y, (b.bbox.min.z + b.bbox.max.z) / 2.0));
        let away = away.min_by(|a, b| flat(*a).length_squared().total_cmp(&flat(*b).length_squared()));
        let turn = (self.float() as f64 - 0.5) * 0.7;
        let any = DVec3::new((turn * 9.0).cos(), 0.0, (turn * 9.0).sin());
        let dir = if standing { flat(away.filter(|v| flat(*v).length() < 16.0).unwrap_or(any)) } else { flat(body) };
        // 本来就往一边长的，偏向那边
        let dir = DQuat::from_rotation_y(turn) * (dir.normalize_or(any) + flat(body) * 0.15).normalize_or(any);

        let origin = IVec3::new(hinge.x.floor() as i32, low, hinge.z.floor() as i32);
        let cells: Vec<(IVec3, BlockId)> = wood.iter().chain(&leaves).map(|&p| (p - origin, self.dry(p))).collect();
        let height = wood.iter().map(|p| (p.as_dvec3() + 0.5 - hinge).length()).fold(1.0, f64::max);
        for p in leaves.iter().chain(wood.iter().rev()) {
            let left = self.leftover(self.get(*p));
            self.set(*p, left);
        }
        self.lv.next_timber += 1;
        self.lv.sound(origin, "block.wood.break", 1.5, 0.5);
        self.lv.timber.push(Timber {
            id: self.lv.next_timber,
            pos: hinge,
            old: hinge,
            dir,
            angle: 0.0,
            angle_o: 0.0,
            spin: 0.004,
            fall: 0.0,
            cells: Arc::new(cells),
            branches: wood.len(),
            origin,
            hinge: hinge - origin.as_dvec3(),
            height,
            age: 0,
        });
    }

    fn dry(&self, p: IVec3) -> BlockId {
        let id = self.get(p);
        if reg().block(id).has("waterlogged") { reg().with_bool(id, "waterlogged", false) } else { id }
    }

    /// 这一点在实心的东西里（树叶、花草不算）。
    fn inside(&self, p: DVec3) -> bool {
        let c = p.floor().as_ivec3();
        let id = self.get(c);
        if id == AIR || kind(id) == Kind::Leaves {
            return false;
        }
        let f = (p - c.as_dvec3()).as_vec3();
        reg().collision(id).iter().any(|b| (0..3).all(|a| f[a] >= b[a] && f[a] <= b[a + 3]))
    }

    pub(crate) fn tick_timber(&mut self) {
        for mut t in std::mem::take(&mut self.lv.timber) {
            if !self.loaded_at(t.pos.floor().as_ivec3()) {
                self.lv.timber.push(t);
                continue;
            }
            t.age += 1;
            (t.old, t.angle_o) = (t.pos, t.angle);
            // 一根立着的杆子往下倒：越歪越快，越高越慢
            t.spin = (t.spin + 0.07 / t.height.max(3.0) * (t.angle + 0.04).sin()) * 0.995;
            t.angle += t.spin;
            // 底下空着就往下掉
            if !self.inside(t.pos - DVec3::Y * 0.06) {
                t.fall = (t.fall + 0.04) * 0.98;
                let mut step = t.fall;
                while step > 0.0 && !self.inside(t.pos - DVec3::Y * step.min(0.25)) {
                    t.pos.y -= step.min(0.25);
                    step -= 0.25;
                }
                if step > 0.0 {
                    t.fall = 0.0;
                }
            } else {
                t.fall = 0.0;
            }
            let (at, q) = t.pose(1.0);
            let place = |c: IVec3| at + q * (c.as_dvec3() + 0.5 - t.hinge);
            let wood = &t.cells[..t.branches];
            let every = wood.len() / 80 + 1;
            let hit = t.angle > 0.12 && wood.iter().step_by(every).any(|&(c, _)| {
                let p = place(c);
                p.distance(at) > 1.6 && self.inside(p)
            });
            if !(hit || t.angle > 1.75 || t.age > 600 || t.pos.y < self.height.min_y() as f64 + 1.0) {
                self.lv.timber.push(t);
                continue;
            }
            self.crash(&t, &wood.iter().chain(&t.cells[t.branches..]).map(|&(c, id)| (place(c), id)).collect::<Vec<_>>());
        }
    }

    /// 砸到地上：伤人、散成木头。
    fn crash(&mut self, t: &Timber, cells: &[(DVec3, BlockId)]) {
        let (wood, leaves) = cells.split_at(t.branches);
        for (i, b) in self.lv.bodies.iter().enumerate().filter(|(_, b)| b.living) {
            let bb = b.bbox.inflate(DVec3::splat(0.45));
            let hit = wood.iter().filter(|(p, _)| p.cmpge(bb.min).all() && p.cmple(bb.max).all()).map(|(p, id)| (p.distance(t.pos) * t.spin, volume(branch::of(*id).unwrap()))).fold(0.0f64, |m, (v, w)| m.max(v * (0.4 + w as f64)));
            if hit > 0.02 {
                self.lv.events.push(Event::Crush { body: i, damage: (hit * 24.0).clamp(1.0, 14.0) as f32 });
            }
        }
        let far = wood.iter().map(|w| w.0).max_by(|a, b| a.distance(t.pos).total_cmp(&b.distance(t.pos))).unwrap_or(t.pos);
        let mid = (t.pos + far) / 2.0;
        let loud = (t.height as f32 / 8.0).clamp(0.5, 2.5);
        for (name, volume, pitch) in [("block.wood.break", loud, 0.55), ("block.wood.fall", loud, 0.5), ("block.grass.break", loud, 0.6)] {
            self.lv.events.push(Event::Sound { pos: mid, name: name.into(), volume, pitch });
        }
        self.lv.events.push(Event::Crash { wood: wood.to_vec(), leaves: leaves.to_vec() });
        // 木头沿着树干散开，树叶的东西照战利品表抽
        let logs = (wood.iter().map(|(_, id)| volume(branch::of(*id).unwrap())).sum::<f32>().round() as u32).max(1);
        if let Some(i) = reg().item_id(wood[0].1) {
            let piles = logs.div_ceil(6).min(8);
            for k in 0..piles {
                let n = logs * (k + 1) / piles - logs * k / piles;
                let mut p = t.pos.lerp(far, (k as f64 + 0.5) / piles as f64);
                while self.inside(p) && p.y < t.pos.y + 4.0 {
                    p.y += 0.5;
                }
                self.pop(p.floor().as_ivec3(), Stack::new(i, n.min(64) as u8));
            }
        }
        let mut loot: Vec<(Stack, DVec3)> = Vec::new();
        for &(p, id) in leaves {
            let lv = &mut *self.lv;
            for s in rules().drops(Loot { block: id, tool: None, above: &|_| AIR, random: &mut || lv.float() as f64 }) {
                match loot.iter_mut().find(|(l, _)| l.same(&s) && l.count + s.count <= l.max().min(16)) {
                    Some((l, _)) => l.count += s.count,
                    None => loot.push((s, p)),
                }
            }
        }
        for (s, mut p) in loot {
            while self.inside(p) && p.y < t.pos.y + 4.0 {
                p.y += 0.5;
            }
            self.pop(p.floor().as_ivec3(), s);
        }
    }
}

/// 枝干单独断一截时掉什么：够一根算一根，零头看运气，太细的有时掉木棍。
pub(crate) fn drops(id: BlockId, b: Branch, luck: f32) -> Option<Stack> {
    let v = volume(b);
    let n = v as u32 + (luck < v.fract()) as u32;
    if n > 0 {
        return Some(Stack::new(reg().item_id(id)?, n as u8));
    }
    if luck > 0.6 { Stack::named("stick", 1) } else { None }
}
