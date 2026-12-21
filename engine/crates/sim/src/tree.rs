//! 树苗一段段长成树（外形在 world::trees），蘑菇长成巨型蘑菇。

use crate::place::{Edits, base, named, tag, vec, withb};
use glam::IVec3;
use world::blocks::reg;
use world::branch::{self, BIG, Branch, QUARTER, YOUNG};
use world::trees::{self, Kind, STAGES};
use world::{AIR, BlockId, WORLD_HEIGHT};

/// 树干底长到第几段用什么部位。
fn root(b: Branch, big: bool, stage: u8) -> Branch {
    if stage >= STAGES { b } else { Branch { part: if big { BIG } else { YOUNG } + stage - 1, ..b } }
}

impl Edits<'_> {
    /// 树苗冒出第一段。长不下返回 false（树苗留着）。
    pub fn grow_tree(&mut self, p: IVec3) -> bool {
        let id = self.get(p);
        // PepperSaplingBlock.advanceTree：先拿掉树苗再长，长不出来放回去
        if reg().block(id).name == "pepper_sapling" {
            self.set(p, world::AIR);
            if self.pepper_tree(p) {
                return true;
            }
            self.set(p, id);
            return false;
        }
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
                None => return false,
            },
        };
        if !self.place_tree(o, kind, 1) {
            return false;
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
        true
    }

    /// 还没长成的树再长一段（p = 树干底）。
    pub(crate) fn grow_more(&mut self, p: IVec3) -> bool {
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
        if o.y < 1 || o.y + new.high + 2 > WORLD_HEIGHT {
            return false;
        }
        // 上一段还在的格子：可以占，也要收掉
        let r = reg();
        let mut mine: world::fast::Map<IVec3, BlockId> = Default::default();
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
            e.loaded_at(o + q) && (id == AIR || mine.contains_key(&q) || q == IVec3::ZERO || tag(id, "replaceable_by_trees") || tag(id, "leaves") || r.block(id).class.contains("SaplingBlock"))
        };
        let wood: world::fast::Map<IVec3, BlockId> = new.cells[..new.branches].iter().copied().collect();
        let mut placed: world::fast::Set<IVec3> = Default::default();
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
                if here != AIR && !mine.contains_key(&q) && i > 0 && !wet && !tag(here, "leaves") {
                    // 顶掉的草、花：整株收走
                    self.set(at, AIR);
                }
                Branch { wet, ..b }.id()
            } else {
                if here != AIR && !mine.contains_key(&q) {
                    continue;
                }
                withb(id, "waterlogged", wet)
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

    /// 骨粉催蘑菇。
    pub fn grow_mushroom(&mut self, p: IVec3) -> bool {
        let red = named(self.get(p), "red_mushroom");
        let h = (self.int(3) + 4) * if self.int(12) == 0 { 2 } else { 1 };
        let ground = if red { "huge_red_mushroom_can_place_on" } else { "huge_brown_mushroom_can_place_on" };
        if p.y < 1 || p.y + h + 1 > WORLD_HEIGHT || !tag(self.get(p - IVec3::Y), ground) {
            return false;
        }
        let r = if red { 2 } else { 3 };
        for y in 0..=h {
            let w = if red && y < h - 3 || !red && y <= 3 { 0 } else { r };
            for x in -w..=w {
                for z in -w..=w {
                    let q = p + IVec3::new(x, y, z);
                    let b = self.get(q);
                    if q != p && b != AIR && !tag(b, "leaves") {
                        return false;
                    }
                }
            }
        }
        self.put(p, AIR);
        let cap = base(if red { "red_mushroom_block" } else { "brown_mushroom_block" });
        let side = |id: BlockId, w: bool, e: bool, n: bool, s: bool| [("down", false), ("west", w), ("east", e), ("north", n), ("south", s)].iter().fold(id, |i, (k, v)| withb(i, k, *v));
        let mut put = |q: IVec3, id: BlockId| {
            let old = self.get(q);
            if old == AIR || tag(old, "replaceable_by_mushrooms") {
                self.put(q, id);
            }
        };
        for y in if red { h - 3 } else { h }..=h {
            let w = if red && y == h { r - 1 } else { r };
            for x in -w..=w {
                for z in -w..=w {
                    let (xe, ze) = (x.abs() == w, z.abs() == w);
                    let q = p + IVec3::new(x, y, z);
                    if red {
                        if y >= h || xe != ze {
                            put(q, withb(side(cap, x < 0, x > 0, z < 0, z > 0), "up", y >= h - 1));
                        }
                    } else if !xe || !ze {
                        put(q, side(cap, x == -w || ze && x == 1 - w, x == w || ze && x == w - 1, z == -w || xe && z == 1 - w, z == w || xe && z == w - 1));
                    }
                }
            }
        }
        for y in 0..h {
            put(p + IVec3::Y * y, withb(side(base("mushroom_stem"), true, true, true, true), "up", false));
        }
        true
    }
}
