//! 树苗一段段长成树（外形在引擎的 `world::trees`，真实地球的树也用它）。

use modapi::trees::branch::{self, BIG, Branch, QUARTER, YOUNG};
use modapi::trees::trees::{self, Kind, STAGES};
use modapi::trees::{Edits, Map, Set, View, vec};
use modapi::{AIR, BlockId, IVec3, reg};

/// 树干底长到第几段用什么部位。
fn root(b: Branch, big: bool, stage: u8) -> Branch {
    if stage >= STAGES { b } else { Branch { part: if big { BIG } else { YOUNG } + stage - 1, ..b } }
}

pub trait Grow {
    /// 树苗冒出第一段。None = 没有这种树的样子；`Some(false)` = 长不下，树苗留着。
    fn sprout(&mut self, p: IVec3) -> Option<bool>;
    /// 还没长成的树再长一段（p = 树干底）。
    fn grow_more(&mut self, p: IVec3) -> bool;
    fn place_tree(&mut self, o: IVec3, kind: Kind, stage: u8) -> bool;
}

impl Grow for Edits<'_> {
    fn sprout(&mut self, p: IVec3) -> Option<bool> {
        let id = self.get(p);
        let wood = match reg().block(id).name {
            "azalea" | "flowering_azalea" => "azalea",
            "mangrove_propagule" => "mangrove",
            n => n.trim_end_matches("_sapling"),
        };
        const CELLS: [(i32, i32); 4] = [(0, 0), (1, 0), (0, 1), (1, 1)];
        let square = |e: &Self| {
            let same = |q: IVec3| CELLS.iter().all(|&(x, z)| reg().same_block(e.get(q + IVec3::new(x, 0, z)), id));
            [(0, 0), (0, -1), (-1, 0), (-1, -1)].into_iter().map(|(x, z)| p + IVec3::new(x, 0, z)).find(|&q| same(q))
        };
        let (kind, o) = match Kind::of(wood, true).and_then(|k| Some((k, square(self)?))) {
            Some(b) => b,
            None => match Kind::of(wood, false) {
                Some(k) => (k, p),
                None => return Kind::of(wood, true).map(|_| false),
            },
        };
        if !self.place_tree(o, kind, 1) {
            return Some(false);
        }
        if kind.big() {
            for (x, z) in CELLS {
                let q = o + IVec3::new(x, 0, z);
                if reg().same_block(self.get(q), id) {
                    let left = self.leftover(id);
                    self.set(q, left);
                }
            }
        }
        Some(true)
    }

    /// 还没长成的树再长一段（p = 树干底）。
    fn grow_more(&mut self, p: IVec3) -> bool {
        let Some(b) = branch::of(self.get(p)) else { return false };
        let Some((stage, big)) = b.young() else { return false };
        let wood = branch::WOODS[b.wood as usize].0;
        let Some(mut kind) = Kind::of(wood, big) else { return false };
        if kind == Kind::Oak {
            // 杜鹃用的也是橡木，看叶子分
            let s = trees::shape(Kind::Azalea, stage, trees::variant_at(p));
            let azalea = s.cells[s.branches..].iter().filter(|(q, _)| reg().block(self.get(p + *q)).name.contains("azalea")).count();
            if azalea * 4 > s.cells.len() - s.branches {
                kind = Kind::Azalea;
            }
        }
        self.place_tree(p, kind, stage + 1)
    }

    fn place_tree(&mut self, o: IVec3, kind: Kind, stage: u8) -> bool {
        let v = trees::variant_at(o);
        let new = trees::shape(kind, stage, v);
        if o.y <= View::height(self).min_y() || o.y + new.high + 2 > View::height(self).end() {
            return false;
        }
        // 上一段还在的格子：可以占，也要收掉
        let r = reg();
        let mut mine: Map<IVec3, BlockId> = Default::default();
        if stage > 1 {
            for &(q, id) in &trees::shape(kind, stage - 1, v).cells {
                let here = self.get(o + q);
                if r.same_block(here, id) && !r.is(here, "persistent", "true") {
                    mine.insert(q, here);
                }
            }
        }
        // 从树根顺着枝干往外走，被挡住的枝不长；挡掉太多就先不长
        let free = |e: &Self, q: IVec3| {
            let id = e.get(o + q);
            e.loaded_at(o + q) && (id == AIR || mine.contains_key(&q) || q == IVec3::ZERO || r.tag(id, "replaceable_by_trees") || r.tag(id, "leaves") || r.block(id).class.contains("SaplingBlock"))
        };
        let wood: Map<IVec3, BlockId> = new.cells[..new.branches].iter().copied().collect();
        let mut placed: Set<IVec3> = Default::default();
        let mut todo = vec![IVec3::ZERO];
        placed.insert(IVec3::ZERO);
        while let Some(q) = todo.pop() {
            for d in 0..6 {
                let n = q + vec(d);
                if wood.contains_key(&n) && !placed.contains(&n) && free(self, n) {
                    placed.insert(n);
                    todo.push(n);
                }
            }
        }
        // 红树的支柱根本来就扎进地里，不算
        let up = |n: usize, it: &mut dyn Iterator<Item = &IVec3>| it.filter(|q| q.y >= 0).count() * n;
        if up(10, &mut placed.iter()) < up(7, &mut wood.keys()) {
            return false;
        }
        for (i, &(q, id)) in new.cells.iter().enumerate() {
            let at = o + q;
            let here = self.get(at);
            let wet = r.state(here).water();
            let id = if i < new.branches {
                if !placed.contains(&q) {
                    continue;
                }
                let b = branch::of(id).unwrap();
                let b = if i == 0 && b.part < QUARTER { root(b, kind.big(), stage) } else { b };
                if here != AIR && !mine.contains_key(&q) && i > 0 && !wet && !r.tag(here, "leaves") {
                    // 顶掉的草、花：整株收走
                    self.set(at, AIR);
                }
                Branch { wet, ..b }.id()
            } else {
                if here != AIR && !mine.contains_key(&q) {
                    continue;
                }
                r.with_bool(id, "waterlogged", wet)
            };
            self.put(at, id);
        }
        // 老样子里有、新样子里没有的收掉。不算砍，别触发倒下
        let cut = self.lv.cut.len();
        for (&q, &id) in &mine {
            if self.get(o + q) == id && !placed.contains(&q) && !new.cells[new.branches..].iter().any(|c| c.0 == q) {
                let left = self.leftover(id);
                self.set(o + q, left);
            }
        }
        self.lv.cut.truncate(cut);
        true
    }
}
