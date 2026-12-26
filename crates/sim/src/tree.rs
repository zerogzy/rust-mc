//! 树苗长成树，蘑菇长成巨型蘑菇。

use crate::place::{Edits, base, named, tag, withb};
use glam::IVec3;
use world::blocks::reg;
use world::{AIR, BlockId};

impl Edits<'_> {
    /// 树苗长成树。长不下返回 false（树苗留着）。有模组接管的听模组的（[`crate::hooks::TreeRules`]），不然照原版。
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
        let hooks = self.lv.hooks.clone();
        if let Some(done) = hooks.tree_rules().and_then(|t| t.sapling(self, p)) {
            return done;
        }
        self.grow_vanilla_tree(p)
    }

    /// 骨粉催蘑菇。
    pub fn grow_mushroom(&mut self, p: IVec3) -> bool {
        let red = named(self.get(p), "red_mushroom");
        let h = (self.int(3) + 4) * if self.int(12) == 0 { 2 } else { 1 };
        let ground = if red { "huge_red_mushroom_can_place_on" } else { "huge_brown_mushroom_can_place_on" };
        if p.y <= self.height.min_y() || p.y + h + 1 > self.height.end() ||!tag(self.get(p - IVec3::Y), ground) {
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
