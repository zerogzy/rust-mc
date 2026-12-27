//! 穿墙接线器（FeedthroughBlockEntity / FeedthroughMultiblock / FeedthroughBlock.onRemove）。
//!
//! 一个接线器贴着一块整方块、方块另一面有个对着的同种接线器：拿锤子敲 → 三格都变成穿墙接线器，
//! 两头的线挪到中间那格的两个接头上（正方向那头 = 接头 0，反方向 = 接头 1），两个接头内部连通。
//! 偏移（-1 / 0 / 1）和线种放在方块状态里（原版在方块实体里），被穿过的方块存在方块实体的 names[0]。
//! 中间那格画被穿过的方块：记进 `Level::cover_changes`，由画面一侧交给 `world::mesher::Mesher::cover`，网格化时当那块方块画。

use super::wire::{Conn, Cp, Wire};
use super::{Rs, Tk, Volt, tk};
use crate::item::Stack;
use crate::place::{Edits, facing_of, vec, with};
use glam::{DVec3, IVec3};
use world::blocks::{opposite, reg};
use world::{AIR, BlockId};

/// 状态里的 wire 值 ↔ 线种（WireApi.INFOS 登记的四种）。
pub fn wire_of(id: BlockId) -> Wire {
    match reg().get(id, "wire") {
        Some("electrum") => Wire::Electrum,
        Some("steel") => Wire::Steel,
        Some("redstone") => Wire::Redstone,
        _ => Wire::Copper,
    }
}

fn wire_value(w: Wire) -> &'static str {
    match w {
        Wire::Electrum => "electrum",
        Wire::Steel => "steel",
        Wire::Redstone => "redstone",
        _ => "copper",
    }
}

pub fn offset_of(id: BlockId) -> i32 {
    reg().get(id, "offset").and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// IEWireTypes.setup：(接线器方块, connLength, connOffset)。
fn info(w: Wire) -> (&'static str, f64, f64) {
    match w {
        Wire::Electrum => ("connector_mv", 0.5625, 0.5625),
        Wire::Steel => ("connector_hv", 0.75, 0.75),
        Wire::Redstone => ("connector_redstone", 0.5625, 0.5),
        _ => ("connector_lv", 0.5, 0.5),
    }
}

/// WireApi.getWireType：只认这四种接线器（不认中继器）。
fn wire_of_connector(id: BlockId) -> Option<Wire> {
    match tk(id) {
        Tk::Conn { volt, relay: false } => Some(match volt {
            Volt::Lv => Wire::Copper,
            Volt::Mv => Wire::Electrum,
            Volt::Hv => Wire::Steel,
        }),
        Tk::Rs(Rs::Conn) if reg().block(id).name == "connector_redstone" => Some(Wire::Redstone),
        _ => None,
    }
}

/// getIndexForOffset。
pub fn index_for_offset(offset: i32) -> u8 {
    if offset == -1 { 1 } else { 0 }
}

/// 方块实体存的被穿过的方块。
pub fn middle_of(t: Option<&super::Tech>) -> BlockId {
    t.and_then(|t| t.names.first()).and_then(|n| reg().parse(n)).unwrap_or(world::STONE)
}

/// getConnectionMaster：中间那格。
pub fn master(p: IVec3, id: BlockId) -> IVec3 {
    p - vec(facing_of(id)) * offset_of(id)
}

/// getConnectionOffset：正方向那头 factor 1，反方向 -1。
pub fn conn_offset(id: BlockId, idx: u8) -> DVec3 {
    let l = info(wire_of(id)).2;
    let factor = if idx == index_for_offset(1) { 1.0 } else { -1.0 };
    DVec3::splat(0.5) + vec(facing_of(id)).as_dvec3() * (0.5 + l) * factor
}

/// getTargetedPoint：点在哪一头的格子上（中间那格不算）。
pub fn targeted(id: BlockId, offset: IVec3) -> Option<u8> {
    let f = vec(facing_of(id));
    if offset == f {
        Some(index_for_offset(1))
    } else if offset == -f {
        Some(index_for_offset(-1))
    } else {
        None
    }
}

/// 这一格要画成哪个方块：中间那格画被穿过的，别的照自己的（`None`）。
pub fn cover(id: BlockId, t: Option<&super::Tech>) -> Option<BlockId> {
    (tk(id) == Tk::Feedthrough && offset_of(id) == 0).then(|| middle_of(t))
}

impl Edits<'_> {
    /// checkValidConnector：只接了 ≤1 根线、朝着 `expected` 的那四种接线器。
    fn feedthrough_connector(&self, p: IVec3, expected: usize) -> Option<Wire> {
        let id = self.get(p);
        let w = wire_of_connector(id)?;
        let n = self.lv.wirenet.at_block(p).len();
        (n <= 1 && facing_of(id) == expected).then_some(w)
    }

    /// FeedthroughMultiblock.createStructure（锤子点在接线器上）。
    pub fn feedthrough_form(&mut self, p: IVec3) -> bool {
        let here = self.get(p);
        if wire_of_connector(here).is_none() {
            return false;
        }
        let side = facing_of(here);
        let Some(wire) = self.feedthrough_connector(p, side) else { return false };
        let mid_pos = p + vec(side);
        let middle = self.get(mid_pos);
        // 整方块形状、不是方块实体、按模型画
        let full = matches!(reg().outline(middle), [b] if *b == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        if !full || crate::level::has_entity(crate::level::kind(middle)) {
            return false;
        }
        let other = p + vec(side) * 2;
        if self.feedthrough_connector(other, opposite(side)) != Some(wire) {
            return false;
        }
        let (cp_here, cp_other) = (Cp::new(p, 0), Cp::new(other, 0));
        let net = &self.lv.wirenet;
        let conns = |cp: Cp| -> Vec<Conn> { net.at(cp).iter().filter_map(|&i| net.get(i)).filter(|c| !c.internal_kind()).cloned().collect() };
        let (conns_here, conns_other) = (conns(cp_here), conns(cp_other));
        if conns_other.iter().any(|c| c.a == cp_here || c.b == cp_here) {
            return false;
        }
        for c in &conns_other {
            let end = c.other(cp_other);
            if conns_here.iter().any(|c2| c2.a == end || c2.b == end) {
                return false;
            }
        }
        let name = reg().full_name(middle);
        let Some(base) = reg().default_of("feedthrough") else { return false };
        let state = |o: i32| with(with(with(base, "facing", world::blocks::DIR_NAMES[side]), "offset", &o.to_string()), "wire", wire_value(wire));
        // 先放中间那格，线挪过去，再放两头（两头的接线器没了时上面已经没线）
        self.feedthrough_set(mid_pos, state(0), &name);
        self.move_ends(&conns_other, cp_other, Cp::new(mid_pos, index_for_offset(1)));
        self.move_ends(&conns_here, cp_here, Cp::new(mid_pos, index_for_offset(-1)));
        self.feedthrough_set(p, state(-1), &name);
        self.feedthrough_set(other, state(1), &name);
        self.sync_internals(mid_pos);
        true
    }

    fn feedthrough_set(&mut self, p: IVec3, state: BlockId, middle: &str) {
        self.set(p, state);
        self.tech(p).names = vec![middle.to_string()];
        if let Some(c) = cover(state, self.tech_ref(p)) {
            self.lv.cover_changes.insert(p, Some(c));
        }
    }

    /// WireUtils.moveConnectionEnd。
    fn move_ends(&mut self, conns: &[Conn], old: Cp, new: Cp) {
        for c in conns {
            let Some(i) = self.lv.wirenet.find(c) else { continue };
            self.lv.wirenet.remove(i);
            let end = c.other(old);
            let n = Conn::new(c.wire, new, end, self.conn_offset(new, end.pos, c.wire), self.conn_offset(end, new.pos, c.wire));
            self.lv.wirenet.add(n);
        }
    }

    /// FeedthroughBlock.onRemove：拆掉一格，另外两格还原（两头变回接线器、线挪回去；中间变回原来的方块）。
    pub(crate) fn feedthrough_removed(&mut self, p: IVec3, was: BlockId) {
        let dir = facing_of(was);
        let off = offset_of(was);
        let center = p - vec(dir) * off;
        let wire = wire_of(was);
        let middle = middle_of(self.tech_ref(p));
        if off == 0 {
            self.lv.cover_changes.insert(p, None);
        }
        for o in [-1, 1, 0] {
            if o == off {
                continue;
            }
            let q = center + vec(dir) * o;
            if tk(self.get(q)) != Tk::Feedthrough {
                continue;
            }
            if o == 0 {
                self.lv.cover_changes.insert(q, None);
                self.set(q, middle);
            } else {
                let Some(conn) = reg().default_of(info(wire).0) else { continue };
                let conn = with(conn, "facing", world::blocks::DIR_NAMES[if o < 0 { dir } else { opposite(dir) }]);
                let cp = Cp::new(center, index_for_offset(o));
                let net = &mut self.lv.wirenet;
                let removed: Vec<Conn> = net.at(cp).to_vec().into_iter().filter_map(|i| net.remove(i)).filter(|c| !c.internal_kind()).collect();
                self.set(q, conn);
                let new = Cp::new(q, 0);
                for c in removed {
                    let end = c.other(cp);
                    let n = Conn::new(c.wire, new, end, self.conn_offset(new, end.pos, c.wire), self.conn_offset(end, new.pos, c.wire));
                    self.lv.wirenet.add(n);
                }
            }
        }
    }

    /// getBlockEntityDrop：中间掉被穿过方块的东西，两头掉接线器。
    pub(crate) fn feedthrough_drops(&mut self, p: IVec3, id: BlockId, tool: crate::item::Slot) -> Vec<Stack> {
        if offset_of(id) == 0 {
            let m = middle_of(self.tech_ref(p));
            if m == AIR { Vec::new() } else { self.drops(p, m, tool) }
        } else {
            Stack::named(info(wire_of(id)).0, 1).into_iter().collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indices() {
        assert_eq!(index_for_offset(-1), 1);
        assert_eq!(index_for_offset(1), 0);
    }
}
