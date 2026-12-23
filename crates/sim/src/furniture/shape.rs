//! 家具怎么摆、怎么和旁边的连起来。

use crate::place::*;
use std::sync::LazyLock;
use world::blocks::{DIR_NAMES, Support, opposite, reg};
use world::{AIR, BlockId, WORLD_HEIGHT};
use glam::IVec3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Form {
    /// 不是家具，或者用现成的规则（凳子、灯、栅栏门、开关、顶灯）。
    None,
    Facing,
    Chair,
    Table,
    Desk,
    Sofa,
    Cabinetry,
    /// 和橱柜拼拐角，自己不变。
    Unit,
    Cabinet,
    Hedge,
    Lattice,
    Trampoline,
    Bath,
    Fridge,
    Freezer,
    Fan,
    Doorbell,
    Pan,
    Toaster,
}

static FORMS: LazyLock<Vec<Form>> = LazyLock::new(|| {
    use Form::*;
    #[rustfmt::skip]
    let table = [
        ("ChairBlock", Chair), ("TableBlock", Table), ("DeskBlock", Desk), ("SofaBlock", Sofa), ("KitchenCabinetryBlock", Cabinetry),
        ("KitchenDrawerBlock", Unit), ("KitchenSinkBlock", Unit), ("StorageCabinetBlock", Cabinet), ("HedgeBlock", Hedge),
        ("LatticeFenceBlock", Lattice), ("TrampolineBlock", Trampoline), ("BathBlock", Bath), ("FreezerBlock", Freezer), ("FridgeBlock", Fridge),
        ("CeilingFanBlock", Fan), ("DoorbellBlock", Doorbell), ("FryingPanBlock", Pan), ("ToasterBlock", Toaster),
        ("FurnitureHorizontalBlock", Facing), ("FurnitureHorizontalEntityBlock", Facing),
    ];
    reg().blocks.iter().map(|b| b.class.split('>').find_map(|c| table.iter().find(|t| t.0 == c)).map_or(None, |t| t.1)).collect()
});

#[inline]
pub(crate) fn form(id: BlockId) -> Form {
    FORMS[reg().state(id).block as usize]
}

/// 连着哪几边、哪几个角要画腿 → 样子的名字。
static BITS: LazyLock<[&str; 256]> = LazyLock::new(|| {
    let mut t = ["default"; 256];
    let shapes = reg().default_of("white_trampoline").and_then(|id| reg().block(id).props.iter().find(|p| p.name == "shape"));
    for &s in shapes.iter().flat_map(|p| &p.values) {
        let has = |w: &str| s.split('_').any(|x| x == w) as usize;
        let v = ["north", "east", "south", "west", "westnorth", "northeast", "eastsouth", "southwest"].iter().enumerate().map(|(i, w)| has(w) << i).sum::<usize>();
        t[v] = s;
    }
    t
});

/// 点在方块的哪一侧（0 左 1 右，从玩家看）。
fn click_side(u: &Use, pos: IVec3, f: usize) -> f64 {
    let q = u.point - pos.as_dvec3();
    let c = cw(f);
    let v = if axis(c) == 0 { q.x } else { q.z };
    if matches!(c, W | N) { 1.0 - v } else { v }
}

/// 一件占两格的（浴缸、冰箱）。
pub(crate) fn many(id: BlockId) -> bool {
    matches!(form(id), Form::Bath | Form::Freezer | Form::Fridge)
}

impl Edits<'_> {
    fn joined(&self, p: IVec3, d: usize, f: Form) -> Option<usize> {
        let n = self.get(p + vec(d));
        (form(n) == f).then(|| facing_of(n))
    }

    /// 绿篱、格子栅栏这一面连不连。
    fn crosses(&self, f: Form, p: IVec3, d: usize) -> bool {
        let n = self.get(p + vec(d));
        !no_connect(n) && reg().state(n).sturdy(opposite(d), Support::Full)
            || form(n) == f
            || if f == Form::Hedge { is(n, "LeavesBlock") } else { is(n, "LatticeFenceGateBlock") && gate_connects(n, opposite(d)) }
    }

    /// 按旁边的方块算出样子。
    fn joined_up(&self, id: BlockId, p: IVec3) -> BlockId {
        let f = facing_of(id);
        match form(id) {
            Form::Table => HORIZONTAL.iter().fold(id, |s, &d| withb(s, DIR_NAMES[d], self.joined(p, d, Form::Table).is_some())),
            Form::Hedge | Form::Lattice => HORIZONTAL.iter().fold(id, |s, &d| withb(s, DIR_NAMES[d], self.crosses(form(id), p, d))),
            Form::Desk => {
                let s = withb(id, "left", self.joined(p, cw(f), Form::Desk) == Some(f));
                withb(s, "right", self.joined(p, ccw(f), Form::Desk) == Some(f))
            }
            Form::Sofa => {
                let side = |d: usize| match self.joined(p, d, Form::Sofa) {
                    Some(o) => o == f || o == d,
                    None => self.sturdy(p + vec(d), opposite(d), Support::Full),
                };
                let shape = match self.joined(p, opposite(f), Form::Sofa) {
                    Some(o) if o == cw(f) => "corner_right",
                    Some(o) if o == ccw(f) => "corner_left",
                    _ => match (side(ccw(f)), side(cw(f))) {
                        (true, true) => "middle",
                        (true, false) => "right",
                        (false, true) => "left",
                        _ => "default",
                    },
                };
                with(id, "shape", shape)
            }
            Form::Cabinetry => {
                let at = |d: usize| self.joined(p, d, Form::Cabinetry).or(self.joined(p, d, Form::Unit));
                let shape = match at(opposite(f)) {
                    Some(o) if o == cw(f) => "inside_corner_right",
                    Some(o) if o == ccw(f) => "inside_corner_left",
                    _ => match at(f) {
                        Some(o) if o == cw(f) => "outside_corner_left",
                        Some(o) if o == ccw(f) => "outside_corner_right",
                        _ => "default",
                    },
                };
                with(id, "shape", shape)
            }
            Form::Trampoline => {
                let at = |x: i32, z: i32| form(self.get(p + IVec3::new(x, 0, z))) == Form::Trampoline;
                let (n, e, s, w) = (at(0, -1), at(1, 0), at(0, 1), at(-1, 0));
                let bits = [n, e, s, w, n && w && !at(-1, -1), n && e && !at(1, -1), s && e && !at(1, 1), s && w && !at(-1, 1)];
                with(id, "shape", BITS[bits.iter().enumerate().map(|(i, &b)| (b as usize) << i).sum::<usize>()])
            }
            _ => id,
        }
    }

    /// 家具放下去是什么状态。外层 None = 不归这里管，里层 None = 放不下。
    pub(crate) fn home_placement(&self, id: BlockId, c: &Ctx) -> Option<Option<BlockId>> {
        let (p, f) = (c.pos, c.facing());
        let turned = face(id, f);
        Some(match form(id) {
            Form::None => return None,
            Form::Table | Form::Hedge | Form::Lattice | Form::Trampoline => Some(self.joined_up(id, p)),
            Form::Desk | Form::Sofa | Form::Cabinetry => Some(self.joined_up(turned, p)),
            Form::Facing | Form::Chair | Form::Unit | Form::Fridge => Some(turned),
            Form::Cabinet => Some(with(turned, "hinge", if click_side(&c.u, p, f) > 0.5 { "right" } else { "left" })),
            Form::Bath => self.replaceable(self.get(p + vec(f)), c).then_some(turned),
            Form::Freezer => (p.y + 1 < WORLD_HEIGHT && self.replaceable(self.get(p + vec(UP)), c)).then_some(turned),
            Form::Fan => Some(face(id, opposite(c.u.face))),
            Form::Doorbell => horizontal(c.u.face).then(|| face(id, opposite(c.u.face))),
            Form::Pan => Some(face(id, if click_side(&c.u, p, f) < 0.5 { opposite(f) } else { f })),
            Form::Toaster => Some(face(id, if click_side(&c.u, p, f) < 0.5 { f } else { opposite(f) })),
        })
    }

    /// 站不站得住（只有门铃、平底锅挑地方）。
    pub(crate) fn home_survives(&self, id: BlockId, p: IVec3) -> bool {
        match form(id) {
            Form::Doorbell => self.sturdy(p + vec(facing_of(id)), opposite(facing_of(id)), Support::Full),
            Form::Pan => is(self.get(p + vec(DOWN)), "StoveBlock"),
            _ => true,
        }
    }

    /// 旁边变了。
    pub(crate) fn home_shape(&self, id: BlockId, p: IVec3, d: usize, n: BlockId) -> Option<BlockId> {
        Some(match form(id) {
            Form::None => return None,
            Form::Table => if horizontal(d) { withb(id, DIR_NAMES[d], form(n) == Form::Table) } else { id },
            Form::Hedge | Form::Lattice => if horizontal(d) { withb(id, DIR_NAMES[d], self.crosses(form(id), p, d)) } else { id },
            Form::Desk | Form::Sofa | Form::Cabinetry | Form::Trampoline => self.joined_up(id, p),
            Form::Chair if on(id, "tucked") && d == opposite(facing_of(id)) && !tag(n, "refurbished_furniture:tuckable") => withb(id, "tucked", false),
            Form::Doorbell if !self.home_survives(id, p) => AIR,
            // 底下的灶台烧着就热着
            Form::Pan if d == DOWN => withb(id, "lit", on(n, "lit") && is(n, "StoveBlock")),
            Form::Bath => {
                let (f, head) = (facing_of(id), reg().is(id, "type", "head"));
                let pair = reg().same_block(n, id) && facing_of(n) == f && reg().get(n, "type") != reg().get(id, "type");
                if d == if head { opposite(f) } else { f } && !pair { AIR } else { id }
            }
            Form::Freezer if d == UP && form(n) != Form::Fridge => AIR,
            Form::Fridge if d == DOWN && form(n) != Form::Freezer => AIR,
            _ => id,
        })
    }

    /// 蹦床的腿看斜对角，斜对角不会通知，自己补上。
    pub(crate) fn home_changed(&mut self, p: IVec3, was: BlockId, id: BlockId) {
        if (form(was) == Form::Trampoline) == (form(id) == Form::Trampoline) {
            return;
        }
        for (x, z) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let q = p + IVec3::new(x, 0, z);
            let s = self.get(q);
            if form(s) == Form::Trampoline {
                let t = self.joined_up(s, q);
                if t != s {
                    self.set(q, t);
                }
            }
        }
    }

    /// 放好以后补上另一半。
    pub(crate) fn home_rest(&mut self, p: IVec3, id: BlockId) {
        match form(id) {
            Form::Bath => self.set(p + vec(facing_of(id)), with(id, "type", "head")),
            Form::Freezer => {
                let name = reg().block(id).name.replace("freezer", "fridge");
                self.set(p + vec(UP), face(base(&name), facing_of(id)));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每种样子都用得上，没有两种撞到一起。
    #[test]
    fn trampolines() {
        let n = reg().block(base("white_trampoline")).props.iter().find(|p| p.name == "shape").unwrap().values.len();
        assert_eq!(BITS.iter().collect::<std::collections::HashSet<_>>().len(), n);
    }
}
