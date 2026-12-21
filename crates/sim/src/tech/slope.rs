//! 斜坡（StructuralArmBlock / StructuralArmBlockEntity）：一串同向、同材料、同样贴地 / 贴顶的斜坡连成一条，
//! 整条从低到高（朝 facing 升高）。原版把 totalLength / slopePosition / onCeiling 存在方块实体里；
//! 这里存在方块属性 slope = "<总长>_<第几块>"、ceiling，模型、碰撞箱按属性走。最长 MAX 块，再长就不接上。

use crate::level::{Kind, kind};
use crate::place::{Edits, facing_of, vec, with};
use glam::IVec3;
use world::BlockId;
use world::blocks::reg;

pub const MAX: i32 = 32;

pub fn is_slope(id: BlockId) -> bool {
    kind(id) == Kind::IeSlope
}

fn lp(id: BlockId) -> (i32, i32) {
    let v = reg().get(id, "slope").unwrap_or("1_0");
    let (l, p) = v.split_once('_').unwrap_or(("1", "0"));
    (l.parse().unwrap_or(1), p.parse().unwrap_or(0))
}

fn set_lp(id: BlockId, l: i32, p: i32) -> BlockId {
    with(id, "slope", &format!("{l}_{p}"))
}

impl Edits<'_> {
    /// 和 here 能连成一条的斜坡（同一种方块、同朝向、同 ceiling）。
    fn slope_match(&self, here: BlockId, q: IVec3) -> Option<BlockId> {
        let n = self.get(q);
        (is_slope(n) && reg().same_block(n, here) && facing_of(n) == facing_of(here) && reg().get(n, "ceiling") == reg().get(here, "ceiling")).then_some(n)
    }

    /// StructuralArmBlockEntity.onNeighborBlockChange：前后两头各看一次（原版只看变了的那头，另一头本来就对得上）。
    pub(crate) fn slope_neighbor(&mut self, p: IVec3) {
        for positive in [true, false] {
            let id = self.get(p);
            if !is_slope(id) {
                return;
            }
            self.slope_side(p, id, positive);
        }
    }

    fn slope_side(&mut self, p: IVec3, id: BlockId, positive: bool) {
        let f = vec(facing_of(id));
        let (len, pos) = lp(id);
        let other = self.slope_match(id, p + if positive { f } else { -f });
        let at_end = if positive { pos == len - 1 } else { pos == 0 };
        if at_end == other.is_none() {
            return;
        }
        // forEachSlopeBlockBeyond：一头往外走（removing = 只要和自己对得上的）
        let beyond = |s: &Self, len: i32, pos: i32, positive: bool, removing: bool| -> Vec<(IVec3, BlockId)> {
            let range: Vec<i32> = if positive { (1..len - pos).collect() } else { (1..=pos).map(|i| -i).collect() };
            range
                .into_iter()
                .filter_map(|i| {
                    let q = p + f * i;
                    let n = s.slope_match(id, q)?;
                    (!removing || lp(n) == (len, pos + i)).then_some((q, n))
                })
                .collect()
        };
        match other {
            // 断开：这头往外的成一条，自己和另一头的成一条
            None => {
                let to_end = if positive { len - pos - 1 } else { pos };
                for (q, n) in beyond(self, len, pos, positive, true) {
                    let (_, np) = lp(n);
                    self.set(q, set_lp(n, to_end - 1, if positive { np - (pos + 2) } else { np }));
                }
                for (q, n) in beyond(self, len, pos, !positive, true) {
                    let (_, np) = lp(n);
                    self.set(q, set_lp(n, len - to_end, if !positive { np - pos } else { np }));
                }
                self.set(p, set_lp(id, len - to_end, if !positive { 0 } else { pos }));
            }
            // 接上：总长相加，自己这条的位置往后挪
            Some(o) => {
                let (ol, _) = lp(o);
                if len + ol > MAX {
                    return;
                }
                let old = len;
                let pos = if positive { pos } else { pos + ol };
                let len = len + ol;
                for (q, n) in beyond(self, len, pos, positive, false) {
                    let (_, np) = lp(n);
                    self.set(q, set_lp(n, len, if positive { np + old } else { np }));
                }
                for (q, n) in beyond(self, len, pos, !positive, false) {
                    let (_, np) = lp(n);
                    self.set(q, set_lp(n, len, if !positive { np + (len - old) } else { np }));
                }
                self.set(p, set_lp(id, len, pos));
            }
        }
    }
}
