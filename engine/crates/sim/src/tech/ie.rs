//! 沉浸工程的接线器、中继器、变压器、断路开关、电流表、电容，线圈连线、剪线钳，电网每刻传电。
//!
//! 照原版：EnergyConnectorBlockEntity、AbstractTransformerBlockEntity / TransformerBlockEntity / TransformerHVBlockEntity /
//! PostTransformerBlockEntity、BreakerSwitchBlockEntity / RedstoneBreakerBlockEntity、EnergyMeterBlockEntity、
//! ConnectorStructuralBlockEntity、CapacitorBlockEntity、WireCoilItem.doCoilUse、WirecutterItem、ConnectorBlockEntityHelper.remove、
//! WireCollisions.notifyBlockUpdate、EnergyTransferHandler。
//!
//! 接线器的 tech.v：0 pendingToNet，1 pendingToMachine，2 currentTickToMachine，3 currentTickToNet，4 directAvailableThisTick，
//! 5 sourceRoleThisTick，6 externalPullDemand，7 pullDemandThisTick。断路开关 v0 = inverted。电流表 v0 = compVal + 1。
//! 断路开关的转角是方块属性 rotation（原版存在方块实体里）；电容每面的设置也是方块属性。

use super::wire::{Conn, Cp, Plan, SinkPath, Wire};
use super::{Rs, Tk, Volt, tk};
use crate::item::Stack;
use crate::level::Event;
use crate::place::{DOWN, E, Edits, N, S, UP, Use, W, facing_of, from_yaw, horizontal, num, on, vec, with, withb};
use crate::uses::Hand;
use glam::{DMat4, DVec3, IVec3};
use std::collections::HashMap;
use world::blocks::{DIR_NAMES, flag, opposite, reg};
use world::{AIR, BlockId};

const RIGHT: u8 = 0;
const LEFT: u8 = 1;

/// EnergyConnectorBlockEntity.LENGTH。
fn conn_length(volt: Volt, relay: bool) -> f64 {
    match (volt, relay) {
        (Volt::Hv, false) => 0.75,
        (Volt::Hv, true) => 0.875,
        (Volt::Mv, false) => 0.5625,
        _ => 0.5,
    }
}

/// Matrix4(facing) / Matrix4.inverseFacing。
fn facing_mat(f: usize, factor: f64) -> DMat4 {
    use std::f64::consts::{FRAC_PI_2, PI};
    let r = match f {
        UP => DMat4::from_axis_angle(DVec3::X, factor * FRAC_PI_2),
        DOWN => DMat4::from_axis_angle(DVec3::X, -factor * FRAC_PI_2),
        S => DMat4::from_axis_angle(DVec3::Y, factor * PI),
        E => DMat4::from_axis_angle(DVec3::Y, -factor * FRAC_PI_2),
        W => DMat4::from_axis_angle(DVec3::Y, factor * FRAC_PI_2),
        _ => DMat4::IDENTITY,
    };
    DMat4::from_translation(DVec3::splat(0.5)) * r * DMat4::from_translation(DVec3::splat(-0.5))
}

/// 断路开关：Matrix4(facing).translate(.5,.5,0).rotate(π/2·rot, z).translate(-.5,-.5,0)。
fn breaker_mat(id: BlockId) -> DMat4 {
    let rot = num(id, "rotation") as f64;
    facing_mat(facing_of(id), 1.0)
        * DMat4::from_translation(DVec3::new(0.5, 0.5, 0.0))
        * DMat4::from_axis_angle(DVec3::Z, std::f64::consts::FRAC_PI_2 * rot)
        * DMat4::from_translation(DVec3::new(-0.5, -0.5, 0.0))
}

fn positive(d: usize) -> bool {
    matches!(d, E | UP | S)
}

fn step(d: usize) -> DVec3 {
    vec(d).as_dvec3()
}

/// 变压器是哪一种：(更高的电压, 能接的低电压, 高的那头偏多少, 低的那头偏多少)。
fn transformer_spec(t: Tk) -> (&'static str, &'static [&'static str], f64, f64) {
    match t {
        Tk::Transformer { hv: true } => ("HV", &["LV", "MV"], 0.75, 0.5625),
        Tk::Transformer { hv: false } => ("MV", &["LV"], 0.5625, 0.5),
        // PostTransformer 用 AbstractTransformer 的默认（偏移它自己算）
        _ => ("MV", &["LV"], 0.0, 0.0),
    }
}

/// 线圈拿着的那一头（WireLink）。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Link {
    pub cp: [i32; 3],
    pub idx: u8,
    /// 点的格子相对主方块（masterOffsetHere）。
    pub offset: [i32; 3],
    pub face: u8,
    pub hit: [f32; 3],
}

/// IConfigurableSides 的下一个设置（IOSideConfig.next）。
pub(crate) fn next_side(v: &str) -> &'static str {
    match v {
        "none" => "in",
        "in" => "out",
        _ => "none",
    }
}

impl Edits<'_> {
    // ---------------- 几何 ----------------

    /// 这个格子是第几个占位格（变压器 0..2、电流表 0..1；其余 0）。
    pub(crate) fn ie_dummy(&self, p: IVec3, id: BlockId) -> i32 {
        if tk(id) == Tk::Feedthrough {
            return super::feedthrough::offset_of(id).abs();
        }
        if !on(id, "multiblockslave") {
            return 0;
        }
        match tk(id) {
            Tk::Transformer { .. } => {
                let below = self.get(p - IVec3::Y);
                if reg().same_block(below, id) && !on(below, "multiblockslave") { 1 } else { 2 }
            }
            Tk::Meter => 1,
            _ => 0,
        }
    }

    /// getConnectionMaster。
    pub(crate) fn conn_master(&self, p: IVec3, id: BlockId) -> IVec3 {
        if tk(id) == Tk::Feedthrough {
            return super::feedthrough::master(p, id);
        }
        p - IVec3::Y * self.ie_dummy(p, id)
    }

    /// 这个连接点上（不算内部连接）接的线。
    fn wire_at(&self, cp: Cp) -> Option<Wire> {
        let net = &self.lv.wirenet;
        net.at(cp).iter().filter_map(|&i| net.get(i)).find(|c| !c.internal_kind()).map(|c| c.wire)
    }

    /// getConnectionOffset：线头在主方块里的位置。
    pub(crate) fn conn_offset(&self, cp: Cp, other: IVec3, wire: Wire) -> DVec3 {
        let id = self.get(cp.pos);
        if matches!(tk(id), Tk::ELantern | Tk::Floodlight) {
            return self.light_offset(cp.pos, other);
        }
        let f = facing_of(id);
        let r = wire.diameter() / 2.0;
        match tk(id) {
            Tk::Conn { volt, relay } => {
                let side = step(opposite(f));
                DVec3::splat(0.5) + side * (conn_length(volt, relay) - r - 0.5)
            }
            Tk::Structural => DVec3::splat(0.5) + step(opposite(f)) * (-0.125 - 0.03125),
            // GasGeneratorTileEntity.getConnectionOffset
            Tk::GasGen => DVec3::new(step(f).x * 0.5 + 0.5, 0.5, step(f).z * 0.5 + 0.5),
            Tk::Balloon => super::balloon::conn_offset(cp.pos, other),
            Tk::RazorWire => self.razor_offset(cp.pos, other),
            Tk::Feedthrough => super::feedthrough::conn_offset(id, cp.idx),
            t @ Tk::Transformer { .. } => {
                let (higher, _, hi, lo) = transformer_spec(t);
                let off = if wire.category() == higher { hi } else { lo };
                let right = cp.idx == RIGHT;
                let y = 2.0 + off - r;
                match f {
                    N => DVec3::new(if right { 0.8125 } else { 0.1875 }, y, 0.5),
                    S => DVec3::new(if right { 0.1875 } else { 0.8125 }, y, 0.5),
                    W => DVec3::new(0.5, y, if right { 0.1875 } else { 0.8125 }),
                    E => DVec3::new(0.5, y, if right { 0.8125 } else { 0.1875 }),
                    _ => DVec3::splat(0.5),
                }
            }
            Tk::PostTransformer => {
                let s = |d: usize, v: f64| if f == d { v } else if f == opposite(d) { -v } else { 0.0 };
                if cp.idx == RIGHT {
                    DVec3::new(0.5 + s(E, 0.4375), 1.4375, 0.5 + s(S, 0.4375))
                } else {
                    DVec3::new(0.5 + s(E, -0.0625), 0.25, 0.5 + s(S, -0.0625))
                }
            }
            Tk::Breaker { rs } => {
                let left = cp.idx == 0;
                let v = if rs { DVec3::new(if left { 0.125 } else { 0.875 }, 0.5, 1.0) } else { DVec3::new(if left { 0.25 } else { 0.75 }, 0.5, 0.125) };
                breaker_mat(id).transform_point3(v)
            }
            // ConnectorRedstone / Bundled：贴着方块那面往外半根线粗；探针：伸出去 0.375
            Tk::Rs(Rs::Probe) => DVec3::splat(0.5) + step(opposite(f)) * (0.375 - r),
            Tk::Rs(Rs::Cell) => DVec3::splat(0.5) + step(opposite(f)) * (0.25 - r),
            Tk::Rs(Rs::Siren) => DVec3::new(0.5, 0.875, 0.5),
            Tk::Rs(Rs::Board) => {
                let right = cp.idx == 0;
                let (a, b) = (0.6875 - r, 0.3125 + r);
                match f {
                    N => DVec3::new(if right { a } else { b }, 0.875 - r, 0.1875),
                    S => DVec3::new(if right { b } else { a }, 0.875 - r, 0.8125),
                    W => DVec3::new(0.1875, 0.875 - r, if right { b } else { a }),
                    E => DVec3::new(0.8125, 0.875 - r, if right { a } else { b }),
                    _ => DVec3::splat(0.5),
                }
            }
            Tk::Rs(Rs::Timer) => {
                let side = opposite(f);
                let s = step(side);
                match side {
                    UP => DVec3::new(0.5, 0.375 - r, 0.1875 - r),
                    DOWN => DVec3::new(0.5, 0.625 - r, 0.8125 - r),
                    _ => DVec3::new(0.5 - s.x * (0.125 - r), 0.1875 - r, 0.5 - s.z * (0.125 - r)),
                }
            }
            Tk::Rs(_) => DVec3::splat(0.5) - step(opposite(f)) * r,
            Tk::Meter => {
                let z = if cp.idx == 0 { 0.8125 } else { 0.1875 };
                if f / 2 == 0 { DVec3::new(0.5, 1.4375, z) } else { DVec3::new(z, 1.4375, 0.5) }
            }
            _ => DVec3::splat(0.5),
        }
    }

    /// getTargetedPoint：点在哪个接头上。`hit` 相对点中的那一格，`offset` = 点中的格子 - 主方块。
    fn targeted(&self, master: IVec3, hit: DVec3, offset: IVec3) -> Option<Cp> {
        let id = self.get(master);
        let f = facing_of(id);
        let empty = |i: u8| !self.lv.wirenet.wired(Cp::new(master, i));
        Some(match tk(id) {
            Tk::Transformer { .. } => {
                if offset.y != 2 {
                    return None;
                }
                let (le, re) = (empty(LEFT), empty(RIGHT));
                if le && !re {
                    Cp::new(master, LEFT)
                } else if !le && re {
                    Cp::new(master, RIGHT)
                } else {
                    let h = if f / 2 == 0 { hit.z } else { 1.0 - hit.x };
                    Cp::new(master, if (h < 0.5) == positive(f) { LEFT } else { RIGHT })
                }
            }
            Tk::PostTransformer => Cp::new(master, if hit.y >= 0.5 { 0 } else { 1 }),
            Tk::Feedthrough => Cp::new(master, super::feedthrough::targeted(id, offset)?),
            Tk::Breaker { .. } => {
                let rot = num(id, "rotation") as f64;
                let m = DMat4::from_translation(DVec3::new(0.5, 0.5, 0.0))
                    * DMat4::from_axis_angle(DVec3::Z, -std::f64::consts::FRAC_PI_2 * rot)
                    * DMat4::from_translation(DVec3::new(-0.5, -0.5, 0.0))
                    * facing_mat(f, -1.0);
                Cp::new(master, if m.transform_point3(hit).x > 0.5 { 1 } else { 0 })
            }
            Tk::Meter => {
                let i = if f / 2 == 0 { if hit.z > 0.5 { 0 } else { 1 } } else if hit.x > 0.5 { 0 } else { 1 };
                if self.lv.wirenet.wired(Cp::new(master, i)) { Cp::new(master, 1 - i) } else { Cp::new(master, i) }
            }
            // RedstoneSwitchboardBlockEntity.getTargetedPoint：只有一头接了线就选另一头，否则按点在左半还是右半
            Tk::Rs(Rs::Board) => {
                let empty = |i: u8| !self.lv.wirenet.wired(Cp::new(master, i));
                let (le, re) = (empty(1), empty(0));
                if le && !re {
                    Cp::new(master, 1)
                } else if !le && re {
                    Cp::new(master, 0)
                } else {
                    let h = if f / 2 == 0 { hit.z } else { 1.0 - hit.x };
                    Cp::new(master, if (h < 0.5) == positive(f) { 1 } else { 0 })
                }
            }
            Tk::Conn { .. } | Tk::Structural | Tk::Rs(_) | Tk::ELantern | Tk::Floodlight | Tk::Balloon | Tk::RazorWire | Tk::GasGen => Cp::new(master, 0),
            _ => return None,
        })
    }

    /// canConnectCable。
    fn can_connect(&self, wire: Wire, cp: Cp) -> bool {
        let id = self.get(cp.pos);
        let p = cp.pos;
        let net = &self.lv.wirenet;
        // 同一个方块的两个接头上已经接的线：一头接过了不行，另一头的电压不一样也不行（断路开关、电流表）
        let pair_ok = |s: &Self| {
            [0u8, 1].iter().all(|&i| {
                let here = Cp::new(p, i);
                net.at(here).iter().filter_map(|&k| net.get(k)).filter(|c| !c.internal_kind()).all(|c| here != cp && c.wire.category() == wire.category())
            }) && s.ie_dummy(p, id) == 0
        };
        match tk(id) {
            Tk::Conn { volt, relay } => (relay || net.at_block(p).is_empty()) && volt.category() == wire.category(),
            // GasGeneratorTileEntity.canConnectCable：一根低压或中压线
            Tk::GasGen => net.at_block(p).is_empty() && matches!(wire.category(), "LV" | "MV"),
            Tk::Structural | Tk::Balloon => wire.category() == "STRUCTURE",
            Tk::Rs(_) => wire.category() == "REDSTONE",
            t @ (Tk::Transformer { .. } | Tk::PostTransformer) => {
                let (higher, lower, ..) = transformer_spec(t);
                let at = self.wire_at(cp);
                let other = self.wire_at(Cp::new(p, 1 - cp.idx));
                // AbstractTransformerBlockEntity.canAttach
                if at.is_some() {
                    return false;
                }
                let cat = wire.category();
                match other {
                    Some(o) => {
                        let (hi, ohi) = (higher == cat, higher == o.category());
                        if hi ^ ohi { hi || lower.contains(&cat) } else { false }
                    }
                    None => higher == cat || lower.contains(&cat),
                }
            }
            Tk::Breaker { rs } => !(wire.category() == "HV" && !rs) && pair_ok(self),
            Tk::Meter => wire.energy() && pair_ok(self),
            Tk::ELantern | Tk::Floodlight | Tk::RazorWire => wire.category() == "LV",
            // WireApi.canMix(reference, cableType) 且这一头没接外面的线
            Tk::Feedthrough => super::feedthrough::wire_of(id).category() == wire.category() && self.wire_at(cp).is_none(),
            _ => false,
        }
    }

    /// getIgnored：连线时这些格子挡着不算。
    fn ignored(&self, master: IVec3) -> Vec<IVec3> {
        match tk(self.get(master)) {
            Tk::Transformer { .. } => vec![master + IVec3::Y * 2],
            Tk::Meter => vec![master, master + IVec3::Y],
            Tk::Feedthrough => {
                let f = vec(facing_of(self.get(master)));
                vec![master + f, master - f]
            }
            _ => vec![master],
        }
    }

    /// getInternalConnections。
    fn internals(&self, master: IVec3, id: BlockId) -> Vec<Conn> {
        if self.ie_dummy(master, id) != 0 {
            return Vec::new();
        }
        match tk(id) {
            Tk::Transformer { .. } | Tk::PostTransformer | Tk::Meter => vec![Conn::internal(master, 1, 0)],
            Tk::Feedthrough => vec![Conn::internal(master, 0, 1)],
            Tk::Breaker { rs } if self.breaker_passes(master, id, rs) => vec![Conn::internal(master, 0, 1)],
            _ => Vec::new(),
        }
    }

    fn breaker_passes(&self, p: IVec3, id: BlockId, rs: bool) -> bool {
        let active = on(id, "active");
        if rs { active ^ self.tech_ref(p).is_some_and(|t| t.v[0] != 0) } else { active }
    }

    /// 内部连接跟着方块走：有该有的、没有不该有的。
    pub(crate) fn sync_internals(&mut self, p: IVec3) {
        let id = self.get(p);
        let want = if super::connectable(id) { self.internals(p, id) } else { Vec::new() };
        let net = &mut self.lv.wirenet;
        let have: Vec<u32> = net.at_block(p).into_iter().filter(|&i| net.get(i).is_some_and(|c| c.internal_kind() && c.a.pos == p)).collect();
        for i in have {
            let c = net.get(i).unwrap().clone();
            if !want.contains(&c) {
                net.remove(i);
            }
        }
        for c in want {
            if net.find(&c).is_none() {
                net.add(c);
            }
        }
    }

    /// AbstractTransformer.updateMirrorState / TransformerBlockEntity.updateMirrorState。
    fn transformer_mirror(&mut self, master: IVec3) {
        let id = self.get(master);
        let t = tk(id);
        if !matches!(t, Tk::Transformer { .. }) {
            return;
        }
        let (higher, ..) = transformer_spec(t);
        let (right, left) = (self.wire_at(Cp::new(master, RIGHT)), self.wire_at(Cp::new(master, LEFT)));
        if right.is_none() && left.is_none() {
            return;
        }
        let want = right.is_some_and(|w| w.category() == higher) || left.is_some_and(|w| w.category() != higher);
        for i in 0..3 {
            let q = master + IVec3::Y * i;
            let s = self.get(q);
            if reg().same_block(s, id) && on(s, "mirrored") != want {
                self.set(q, withb(s, "mirrored", want));
            }
        }
    }

    // ---------------- 线圈 ----------------

    /// WireCoilItem.useOn → doCoilUse。返回 None = 不是接线的方块（PASS）。
    pub(crate) fn ie_coil(&mut self, u: &Use, h: &mut Hand) -> Option<bool> {
        let Some(s) = *h.held else { return None };
        let wire = Wire::of_coil(s.name())?;
        let id = self.get(u.pos);
        if !super::connectable(id) {
            return None;
        }
        let hit = u.point - u.pos.as_dvec3();
        let master = self.conn_master(u.pos, id);
        if !super::connectable(self.get(master)) {
            return None;
        }
        let offset = u.pos - master;
        let here = match self.targeted(master, hit, offset) {
            Some(cp) if self.can_connect(wire, cp) => cp,
            _ => {
                h.say = Some(("chat.immersiveengineering.warning.wrongCable", Vec::new()));
                return Some(false);
            }
        };
        let Some(link) = super::item_data(s.tag).and_then(|d| if let super::ItemData::Link(l) = d { Some(l.clone()) } else { None }) else {
            let l = Link { cp: master.to_array(), idx: here.idx, offset: offset.to_array(), face: u.face as u8, hit: hit.as_vec3().to_array() };
            *h.held = Some(Stack { tag: super::data_tag(&super::ItemData::Link(l)), ..s });
            return Some(true);
        };
        let there = Cp::new(IVec3::from(link.cp), link.idx);
        let dist_sq = (there.pos - master).as_dvec3().length_squared().ceil() as i32;
        let max = wire.max_length();
        let say = |h: &mut Hand, k: &'static str| h.say = Some((k, Vec::new()));
        let there_id = self.get(there.pos);
        if there.pos == master {
            say(h, "chat.immersiveengineering.warning.sameConnection");
        } else if dist_sq > max * max {
            say(h, "chat.immersiveengineering.warning.tooFar");
        } else if !super::connectable(there_id)
            || !self.can_connect(wire, there)
            || self.conn_master(there.pos + IVec3::from(link.offset), self.get(there.pos + IVec3::from(link.offset))) != there.pos
        {
            say(h, "chat.immersiveengineering.warning.invalidPoint");
        } else if self.lv.wirenet.at(here).iter().filter_map(|&i| self.lv.wirenet.get(i)).any(|c| !c.internal_kind() && c.other(here) == there) {
            say(h, "chat.immersiveengineering.warning.connectionExists");
        } else {
            let mut ignore = self.ignored(master);
            ignore.extend(self.ignored(there.pos));
            let c = Conn::new(wire, here, there, self.conn_offset(here, there.pos, wire), self.conn_offset(there, here.pos, wire));
            if self.obstructions(&c, &ignore).is_empty() {
                self.lv.wirenet.add(c);
                self.transformer_mirror(master);
                self.transformer_mirror(there.pos);
                if !h.creative {
                    h.spend();
                }
            } else {
                say(h, "chat.immersiveengineering.warning.cantSee");
            }
        }
        // stack.remove(WIRE_LINK)
        if let Some(s) = *h.held {
            *h.held = Some(Stack { tag: 0, ..s });
        }
        Some(true)
    }

    /// 拿线圈先点 a 再点 b（摆场景用）：(格子, 点在格子里的位置)。返回没接上的原因。
    pub fn ie_connect(&mut self, wire: Wire, a: (IVec3, DVec3), b: (IVec3, DVec3)) -> Option<&'static str> {
        let mut held = Stack::named(wire.coil()?, 64);
        for (p, hit) in [a, b] {
            let u = Use { pos: p, face: UP, point: p.as_dvec3() + hit, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
            let mut h = Hand { held: &mut held, creative: true, hungry: false, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (crate::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
            if self.ie_coil(&u, &mut h) != Some(true) || h.say.is_some() {
                return Some(h.say.map_or("?", |s| s.0));
            }
        }
        None
    }

    /// WireUtils.findObstructingBlocks。
    fn obstructions(&self, c: &Conn, ignore: &[IVec3]) -> Vec<IVec3> {
        let mut out = Vec::new();
        for (cell, a, b) in c.catenary().segments() {
            let q = c.a.pos + cell;
            if ignore.contains(&q) || out.contains(&q) {
                continue;
            }
            if self.blocks_wire(self.get(q), a, b) {
                out.push(q);
            }
        }
        out
    }

    /// WireUtils.preventsConnection：碰撞箱（截在格子里、放大 1e-5）挡不挡这一段。
    fn blocks_wire(&self, id: BlockId, a: DVec3, b: DVec3) -> bool {
        reg().collision(id).iter().any(|bx| {
            let lo = DVec3::new(bx[0] as f64, bx[1] as f64, bx[2] as f64).max(DVec3::ZERO) - 1.0e-5;
            let hi = DVec3::new(bx[3] as f64, bx[4] as f64, bx[5] as f64).min(DVec3::ONE) + 1.0e-5;
            if lo.cmpgt(hi).any() {
                return false;
            }
            let inside = |v: DVec3| v.cmpge(lo).all() && v.cmplt(hi).all();
            inside(a) || inside(b) || crate::collide::Aabb::new(lo, hi).intersects_segment(a, b)
        })
    }

    /// 剪线钳点在接线的方块上（WirecutterItem.useOn）：剪掉这里所有的线，线圈掉在玩家脚下。
    pub(crate) fn ie_cut(&mut self, u: &Use, h: &mut Hand, feet: DVec3) -> Option<bool> {
        let id = self.get(u.pos);
        if !super::connectable(id) {
            return None;
        }
        let master = self.conn_master(u.pos, id);
        let mut cut = false;
        for i in self.lv.wirenet.at_block(master) {
            let Some(c) = self.lv.wirenet.get(i) else { continue };
            if c.internal_kind() {
                continue;
            }
            let c = self.lv.wirenet.remove(i).unwrap();
            if let Some(s) = c.wire.coil().and_then(|n| Stack::named(n, 1)) {
                self.lv.events.push(Event::Throw { pos: feet, vel: DVec3::ZERO, stack: s });
            }
            self.after_cut(&c);
            cut = true;
        }
        if cut && !h.creative {
            h.wear();
        }
        Some(true)
    }

    /// 剪掉一根线以后两头跟着变（removeCable → updateMirrorState）。
    fn after_cut(&mut self, c: &Conn) {
        for p in [c.a.pos, c.b.pos] {
            self.transformer_mirror(p);
        }
    }

    /// 剪线钳对着空中的线右键（WirecutterItem.use → WireUtils.getTargetConnection）：剪掉看着的那根，线圈给玩家。
    pub fn ie_cut_looked(&mut self, eye: DVec3, look: DVec3, reach: f64, creative: bool) -> Option<Stack> {
        let end = eye + look * reach;
        let mut best: Option<(f64, u32)> = None;
        for (i, c) in self.lv.wirenet.iter() {
            if c.internal_kind() {
                continue;
            }
            let base = c.a.pos.as_dvec3();
            let cat = c.catenary();
            for k in 0..16 {
                let (a, b) = (base + cat.render_point(k), base + cat.render_point(k + 1));
                let r = c.wire.diameter().max(0.0625) + 0.05;
                let bx = crate::collide::Aabb::new(a.min(b) - r, a.max(b) + r);
                if let Some(t) = bx.ray(eye, end)
                    && best.is_none_or(|(bt, _)| t < bt)
                {
                    best = Some((t, i));
                }
            }
        }
        let (_, i) = best?;
        let c = self.lv.wirenet.remove(i)?;
        self.after_cut(&c);
        let _ = creative;
        c.wire.coil().and_then(|n| Stack::named(n, 1))
    }

    // ---------------- 拆掉、挡住 ----------------

    /// 能接线的方块没了（ConnectorBlockEntityHelper.remove）：上面的线全拆，线圈往线那头掉。
    pub(crate) fn ie_removed(&mut self, p: IVec3, was: BlockId) {
        if self.ie_dummy(p, was) != 0 {
            return;
        }
        for i in self.lv.wirenet.at_block(p) {
            let Some(c) = self.lv.wirenet.remove(i) else { continue };
            if c.internal_kind() {
                continue;
            }
            let end = c.other(if c.a.pos == p { c.a } else { c.b }).pos;
            let d = (end - p).signum().as_dvec3();
            if let Some(s) = c.wire.coil().and_then(|n| Stack::named(n, 1)) {
                self.lv.events.push(Event::Throw { pos: p.as_dvec3() + 0.5 + d, vel: DVec3::ZERO, stack: s });
            }
            self.after_cut(&c);
        }
    }

    /// WireCollisions.notifyBlockUpdate：放下的方块挡住了线，线断开、掉一个线圈。
    pub(crate) fn ie_wire_blocked(&mut self, p: IVec3, id: BlockId) {
        if reg().collision(id).is_empty() || self.lv.wirenet.through(p).is_empty() {
            return;
        }
        let mut broke = Vec::new();
        for &i in self.lv.wirenet.through(p) {
            let Some(c) = self.lv.wirenet.get(i) else { continue };
            // 线头落在这一格的不算（Utils.isVecInBlock，0.001 余量）
            let cat = c.catenary();
            let in_block = |v: DVec3| {
                let r = v - p.as_dvec3();
                r.cmpge(DVec3::splat(-0.001)).all() && r.cmple(DVec3::splat(1.001)).all()
            };
            if in_block(c.a.pos.as_dvec3() + cat.point(0.0)) || in_block(c.a.pos.as_dvec3() + cat.point(1.0)) {
                continue;
            }
            for (cell, a, b) in c.catenary().segments() {
                if c.a.pos + cell == p && self.blocks_wire(id, a, b) {
                    broke.push(i);
                    break;
                }
            }
        }
        if broke.is_empty() {
            return;
        }
        let drop_at = (0..6).map(|d| p + vec(d)).find(|&q| self.get(q) == AIR).unwrap_or(p);
        for i in broke {
            if let Some(c) = self.lv.wirenet.remove(i) {
                if let Some(s) = c.wire.coil().and_then(|n| Stack::named(n, 1)) {
                    self.lv.events.push(Event::Throw { pos: drop_at.as_dvec3() + 0.5, vel: DVec3::ZERO, stack: s });
                }
                self.after_cut(&c);
            }
        }
    }

    // ---------------- 放下 ----------------

    /// 放下时朝向（PlacementLimitation + mirrorFacingOnPlacement）。None = 不是这几种。
    pub(crate) fn ie_facing(&self, id: BlockId, u: &Use, pos: IVec3) -> Option<BlockId> {
        let t = tk(id);
        let side = u.face;
        let hit = u.point - pos.as_dvec3();
        let f = match t {
            // PISTON_LIKE_NO_DOWN
            Tk::Rs(Rs::Siren) => {
                let f = crate::place::nearest(u.yaw, u.pitch)[0];
                if f == DOWN { UP } else { f }
            }
            // HORIZONTAL_PREFER_SIDE
            Tk::Rs(Rs::Board) => {
                if horizontal(side) {
                    opposite(side)
                } else {
                    from_yaw(u.yaw)
                }
            }
            Tk::Conn { .. } | Tk::Structural | Tk::Breaker { .. } | Tk::Rs(_) => opposite(side),
            Tk::Transformer { .. } => from_yaw(u.yaw),
            Tk::Meter => opposite(from_yaw(u.yaw)),
            Tk::PostTransformer => {
                if horizontal(side) {
                    opposite(side)
                } else {
                    from_yaw(u.yaw)
                }
            }
            // AttributeStateFacing.getStateForPlacement（PLAYER_LOCATION）：仰俯 65 度以上朝上 / 下，不然面朝玩家
            // ComputerBlock.getStateForPlacement：面朝玩家
            Tk::Computer => opposite(from_yaw(u.yaw)),
            Tk::Mek(_) if reg().get(id, "facing").is_some() => {
                let six = reg().block(id).props.iter().any(|pr| pr.name == "facing" && pr.values.iter().any(|v| *v == "up"));
                let pitch = u.pitch.round();
                if six && pitch >= 65.0 {
                    UP
                } else if six && pitch <= -65.0 {
                    DOWN
                } else {
                    opposite(from_yaw(u.yaw))
                }
            }
            Tk::Mek(_) => return None,
            t => return super::power::placed_facing(t, u).map(|f| super::power::face(id, f)),
        };
        let mut s = with(id, "facing", DIR_NAMES[f]);
        // BreakerSwitchBlockEntity.onDirectionalPlacement
        if let Tk::Breaker { .. } = t {
            let mut g = S;
            let mut sign: i32 = -1;
            if !horizontal(side) {
                let (x, z) = (hit.x - 0.5, hit.z - 0.5);
                g = if x.abs() >= z.abs() { if x < 0.0 { W } else { E } } else if z < 0.0 { N } else { S };
                if side == DOWN {
                    g = opposite(g);
                    sign = 1;
                }
            }
            let d2 = |d: usize| match d {
                S => 0,
                W => 1,
                N => 2,
                _ => 3,
            };
            let rot = (d2(N) + sign * d2(g) + 4).rem_euclid(4);
            s = with(s, "rotation", &rot.to_string());
        }
        Some(s)
    }

    /// 占位格放得下吗（变压器 3 高、电流表 2 高）。
    pub(crate) fn ie_room(&self, id: BlockId, p: IVec3, u: &Use) -> bool {
        // WatermillBlock.canIEBlockBePlaced：按玩家朝向（不是最后的朝向）的那个平面
        if tk(id) == Tk::Watermill {
            let z = matches!(from_yaw(u.yaw), N | S);
            return Self::watermill_cells(p, z).all(|(q, _, _)| {
                q.y >= 0 && q.y < world::WORLD_HEIGHT && {
                    let s = self.get(q);
                    s == AIR || reg().state(s).flag(flag::REPLACEABLE)
                }
            });
        }
        // areAllReplaceable(start, start.above(n))：变压器、预热器、岩芯钻、钟罩 3 格高，电流表、泵 2 格
        let n = match tk(id) {
            Tk::Transformer { .. } | Tk::Preheater | Tk::SampleDrill | Tk::Cloche | Tk::Seismic => 2,
            Tk::Meter | Tk::Pump | Tk::Flare | Tk::AutoLube => 1,
            _ => return true,
        };
        (1..=n).all(|i| {
            let q = p + IVec3::Y * i;
            q.y < world::WORLD_HEIGHT && {
                let s = self.get(q);
                s == AIR || reg().state(s).flag(flag::REPLACEABLE)
            }
        })
    }

    /// 放下以后（IHasDummyBlocks.placeDummies、电容带的电和面设置）。
    pub fn ie_placed(&mut self, p: IVec3, state: BlockId) {
        if let Tk::Mek(_) = tk(state) {
            return;
        }
        if matches!(tk(state), Tk::Desk | Tk::CircuitTable) {
            return self.desk_placed(p, state);
        }
        if tk(state) == Tk::Chute {
            return self.chute_walls(p);
        }
        if tk(state) == Tk::RazorWire {
            return self.razor_refresh(p);
        }
        if tk(state) == Tk::StripCurtain {
            return self.curtain_placed(p, state);
        }
        if tk(state) == Tk::Pipe {
            return self.pipe_placed(p);
        }
        if tk(state) == Tk::Seismic {
            return self.survey_placed(p, state);
        }
        if matches!(tk(state), Tk::Flare | Tk::AutoLube) {
            return self.ip_tall_placed(p, state);
        }
        // CagelampBlock.getStateForPlacement：不反过来、先灭着，再看红石
        if tk(state) == Tk::Cagelamp {
            self.set(p, withb(withb(state, "inverted", false), "active", false));
            return self.cagelamp_update(p);
        }
        if tk(state) == Tk::Floodlight {
            if let Some(u) = self.placer_use {
                self.floodlight_placed(p, facing_of(state), u.yaw, u.pitch);
            }
            return;
        }
        // FluidPumpBlockEntity.placeDummies
        if tk(state) == Tk::Pump {
            let q = p + IVec3::Y;
            let wet = reg().state(self.get(q)).water();
            self.set(q, withb(withb(state, "multiblockslave", true), "waterlogged", wet));
            return;
        }
        // WatermillBlockEntity.placeDummies
        if tk(state) == Tk::Watermill {
            let z = matches!(facing_of(state), N | S);
            let cells: Vec<_> = Self::watermill_cells(p, z).collect();
            for (q, ww, hh) in cells {
                let wet = reg().state(self.get(q)).water();
                self.set(q, withb(withb(state, "multiblockslave", true), "waterlogged", wet));
                let t = self.tech(q);
                t.v[0] = ww;
                t.v[1] = hh;
            }
            return;
        }
        let n = match tk(state) {
            Tk::Transformer { .. } | Tk::Preheater | Tk::SampleDrill | Tk::Cloche => 2,
            Tk::Meter => 1,
            _ => 0,
        };
        // 模型按格切开（basic_split）：getModelOffset —— 变压器 = 第几格，电流表主格在下、模型原点在上格
        let part = |i: i32| if n == 1 { 1 - i } else { i };
        if n > 0 {
            let s = self.get(p);
            self.set(p, with(s, "part", &part(0).to_string()));
        }
        for i in 1..=n {
            let q = p + IVec3::Y * i;
            let wet = reg().state(self.get(q)).water();
            self.set(q, with(withb(withb(state, "multiblockslave", true), "waterlogged", wet), "part", &part(i).to_string()));
        }
        self.sync_internals(p);
    }

    /// 电容放下：带的电和面设置装回去（CapacitorBlockEntity.onBEPlaced）。
    pub fn ie_unpack(&mut self, p: IVec3, item: Stack) {
        let state = self.get(p);
        if let Tk::Mek(_) = tk(state) {
            return self.mek_placed(p, item);
        }
        if tk(state) == Tk::Computer {
            return self.cc_placed(p, item);
        }
        if let Tk::Crate { .. } = tk(state) {
            return self.crate_placed(p, item);
        }
        if let Tk::Conveyor(_) = tk(state) {
            return self.conveyor_placed(p, item);
        }
        if let Tk::Barrel { .. } = tk(state) {
            return self.barrel_placed(p, item);
        }
        if matches!(tk(state), Tk::Sorter | Tk::FluidSorter) {
            return self.sorter_placed(p, item);
        }
        if tk(state) == Tk::LogicUnit {
            return self.logic_placed(p, item);
        }
        if tk(state) == Tk::StripCurtain {
            return self.curtain_unpack(p, item);
        }
        if tk(state) == Tk::Toolbox {
            return self.toolbox_placed(p, item);
        }
        if tk(state) == Tk::BpShelf {
            return self.bpshelf_placed(p, item);
        }
        if tk(state) == Tk::GasGen {
            return self.gasgen_placed(p, item);
        }
        if tk(state) == Tk::AutoLube {
            return self.lube_placed(p, item);
        }
        // WindmillBlockEntity.onBEPlaced：带着的帆
        if tk(state) == Tk::Windmill
            && let Some(super::ItemData::Sails(n)) = super::item_data(item.tag)
        {
            self.tech(p).v[0] = *n;
            return;
        }
        if let Tk::Capacitor { .. } = tk(state)
            && let Some(super::ItemData::Stored { energy, sides }) = super::item_data(item.tag)
        {
            let mut s = state;
            for d in 0..6 {
                s = with(s, DIR_NAMES[d], ["none", "in", "out"][sides[d] as usize % 3]);
            }
            self.set(p, s);
            self.tech(p).energy = *energy;
        }
    }

    /// breakDummies：一格没了，整个变压器 / 电流表都没了（别的格子不掉东西）。
    pub(crate) fn ie_break_dummies(&mut self, p: IVec3, was: BlockId) {
        if let Tk::Mek(_) = tk(was) {
            return;
        }
        if matches!(tk(was), Tk::Desk | Tk::CircuitTable) {
            return self.desk_broken(p, was);
        }
        if tk(was) == Tk::Seismic {
            return self.survey_broken(p, was);
        }
        if matches!(tk(was), Tk::Flare | Tk::AutoLube) {
            return self.ip_tall_broken(p, was);
        }
        if tk(was) == Tk::WellPipe {
            return self.well_pipe_removed(p, was);
        }
        // WatermillBlockEntity.breakDummies
        if tk(was) == Tk::Watermill {
            let m = self.watermill_master(p, was);
            let z = matches!(facing_of(was), N | S);
            let cells: Vec<IVec3> = std::iter::once(m).chain(Self::watermill_cells(m, z).map(|c| c.0)).collect();
            for q in cells {
                if q != p && tk(self.get(q)) == Tk::Watermill {
                    let left = self.leftover(self.get(q));
                    self.set(q, left);
                }
            }
            return;
        }
        let (n, d) = match tk(was) {
            Tk::Transformer { .. } => (2, self.ie_dummy_was(p, was)),
            Tk::Meter | Tk::Pump => (1, on(was, "multiblockslave") as i32),
            Tk::Preheater | Tk::SampleDrill | Tk::Cloche => (2, reg().get(was, "part").and_then(|v| v.parse().ok()).unwrap_or(0)),
            _ => return,
        };
        let base = p - IVec3::Y * d;
        for i in 0..=n {
            let q = base + IVec3::Y * i;
            if q != p && reg().same_block(self.get(q), was) {
                let left = self.leftover(self.get(q));
                self.set(q, left);
            }
        }
    }

    /// 已经拆掉的那格原来是第几个占位格（看下面还在不在）。
    fn ie_dummy_was(&self, p: IVec3, was: BlockId) -> i32 {
        if !on(was, "multiblockslave") {
            return 0;
        }
        let below = self.get(p - IVec3::Y);
        if reg().same_block(below, was) && !on(below, "multiblockslave") { 1 } else { 2 }
    }

    /// 电容打掉：带着电和面设置（CapacitorBlockEntity.getBlockEntityDrop）。
    pub(crate) fn ie_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        match tk(id) {
            Tk::Mek(_) => self.mek_drop(p, id),
            Tk::Computer => self.cc_drop(p, id),
            Tk::Crate { .. } => self.crate_drop(p, id),
            Tk::Conveyor(_) => self.conveyor_drop(p, id),
            Tk::Barrel { .. } => self.barrel_drop(p, id),
            Tk::Pipe => self.pipe_drop(p, id),
            Tk::Sorter | Tk::FluidSorter => self.sorter_drop(p, id),
            Tk::LogicUnit => self.logic_drop(p, id),
            Tk::StripCurtain => self.curtain_drop(p),
            Tk::Toolbox => self.toolbox_drop(p),
            Tk::BpShelf => self.bpshelf_drop(p, id),
            // getBlockEntityDrop：那份样本
            Tk::Seismic => self.survey_drop(p, id),
            // 油井、井管：noLootTable
            Tk::Well | Tk::WellPipe => Some(Vec::new()),
            Tk::GasGen => self.gasgen_drop(p),
            Tk::AutoLube => self.lube_drop(p, id),
            // FlarestackBlock.getDrops：上面那格不掉
            Tk::Flare if on(id, "slave") => Some(Vec::new()),
            Tk::Coresample => Some(self.lv.entities.get_mut(&p).and_then(|b| b.items.first_mut()?.take()).or_else(|| Stack::named("coresample", 1)).into_iter().collect()),
            // WindmillLootFunction：帆跟着走
            Tk::Windmill => {
                let n = self.tech_ref(p).map_or(0, |t| t.v[0]);
                let s = Stack::named("windmill", 1)?;
                Some(vec![if n > 0 { Stack { tag: super::data_tag(&super::ItemData::Sails(n)), ..s } } else { s }])
            }
            Tk::Capacitor { .. } => {
                let energy = self.tech_ref(p).map_or(0, |t| t.energy);
                let sides: [u8; 6] = std::array::from_fn(|d| super::fe::side_config(id, d));
                let s = Stack::named(reg().block(id).name, 1)?;
                Some(vec![Stack { tag: super::data_tag(&super::ItemData::Stored { energy, sides }), ..s }])
            }
            _ => None,
        }
    }

    // ---------------- 右键 ----------------

    /// IEEntityBlock.useItemOn 里方块自己的反应（IPlayerInteraction）。None = 交给物品。
    pub(crate) fn ie_use(&mut self, u: &Use, h: &mut Hand) -> Option<bool> {
        let p = u.pos;
        let id = self.get(p);
        let held = h.held.map_or("", |s| s.name());
        match tk(id) {
            // BreakerSwitchBlockEntity.interact：不是锤子就拨一下
            Tk::Breaker { rs: false } if held != "hammer" => {
                let active = !on(id, "active");
                self.set(p, withb(id, "active", active));
                self.lv.sound(p, "immersiveengineering:dire_switch", 2.5, 1.0);
                self.sync_internals(p);
                Some(true)
            }
            // EnergyMeterBlockEntity.interact：拿着线圈就让给线圈
            Tk::Meter if Wire::of_coil(held).is_none() => {
                let m = self.conn_master(p, id);
                let n = self.tech_ref(m).map_or(0, |t| t.hist.len());
                let avg = self.meter_average(m);
                h.say = Some(("chat.immersiveengineering.info.energyTransfered", vec![crate::uses::Arg::Num(n as i32), crate::uses::Arg::Text(avg.max(0).to_string())]));
                Some(true)
            }
            Tk::SampleDrill => self.drill_use(p, h).then_some(true),
            Tk::Seismic => self.survey_use(p, id, h).then_some(true),
            // 拿着线圈就让给线圈
            Tk::GasGen if Wire::of_coil(held).is_none() => self.gasgen_use(p, h).then_some(true),
            Tk::AutoLube => self.lube_use(p, id, h).then_some(true),
            Tk::BpShelf => self.bpshelf_use(p, id, u.face, u.point - p.as_dvec3(), h),
            Tk::Windmill => self.windmill_use(p, h).then_some(true),
            Tk::Charger => self.charger_use(p, h).then_some(true),
            Tk::Conveyor(_) => self.conveyor_use(p, h).then_some(true),
            Tk::Barrel { metal } => self.barrel_use(p, metal, h),
            Tk::Pipe => self.pipe_use(p, h).then_some(true),
            // 拿着线圈就让给线圈（ImmersiveConnectableBlockEntity 先于 interact 处理）
            Tk::Balloon if Wire::of_coil(held).is_none() => self.balloon_use(u, h),
            // CoresampleBlockEntity.interact：潜行拿回去（地图标记没做）
            Tk::Coresample if h.shift => {
                if let Some(s) = self.lv.entities.get_mut(&p).and_then(|b| b.items.first_mut()?.take()) {
                    h.give.push(s);
                }
                self.set(p, world::AIR);
                Some(true)
            }
            _ => None,
        }
    }

    /// 锤子（HammerItem.onItemUseFirst 成形以外的部分）。
    pub(crate) fn ie_hammer_use(&mut self, u: &Use, h: &mut Hand) -> bool {
        let p = u.pos;
        let id = self.get(p);
        // 成形的多方块不转（交给方块自己的右键，比如储油罐换口）
        if super::machine::mb_of(id).is_some() && reg().get(id, "multiblockslave").is_some() {
            return false;
        }
        match tk(id) {
            // IConfigurableSides.toggleSide：潜行改对面
            Tk::Capacitor { .. } => {
                let d = if u.shift { opposite(u.face) } else { u.face };
                let v = reg().get(id, DIR_NAMES[d]).unwrap_or("none");
                self.set(p, with(id, DIR_NAMES[d], next_side(v)));
                true
            }
            // BreakerSwitchBlockEntity.hammerUseSide：转 90°，线头跟着挪
            Tk::Breaker { .. } => {
                let r = (num(id, "rotation") + 3) % 4;
                self.set(p, with(id, "rotation", &r.to_string()));
                self.refresh_offsets(p);
                true
            }
            // ConnectorStructuralBlockEntity.hammerUseSide：转 22.5°，潜行倒着转（只是模型转，线头不动）
            Tk::Structural => {
                let r = (num(id, "rotation") as i32 + if u.shift { -1 } else { 1 }).rem_euclid(16);
                self.set(p, with(id, "rotation", &r.to_string()));
                true
            }
            // ConveyorBeltBlockEntity.hammerUseSide：潜行换坡；不潜行照常转（canHammerRotate = !潜行）
            Tk::Conveyor(_) if u.shift => self.conveyor_hammer(p, true).unwrap_or(false),
            // ChuteBlockEntity.hammerUseSide：潜行直 / 斜
            Tk::Chute if u.shift => self.chute_hammer(p),
            // IConfigurableSides.toggleSide：只有上下（潜行改对面）
            Tk::Barrel { .. } => self.barrel_hammer(p, if u.shift { opposite(u.face) } else { u.face }),
            Tk::Pipe => self.pipe_hammer(p, u.face, u.point),
            // TurntableBlockEntity：潜行改那面的转法，不潜行照常转
            Tk::Turntable if u.shift => self.turntable_hammer(p, u.face),
            // ElectricLanternBlockEntity.hammerUseSide：上下翻；探照灯：转灯头
            Tk::ELantern => self.elantern_hammer(p),
            Tk::Balloon => self.balloon_hammer(p),
            Tk::Floodlight => self.floodlight_hammer(p, u.face, u.shift),
            Tk::Pump => self.pump_hammer(p, if u.shift { opposite(u.face) } else { u.face }, u.shift, &mut h.say),
            Tk::Placer => self.placer_hammer(p, if u.shift { opposite(u.face) } else { u.face }),
            // FurnaceHeaterBlockEntity.hammerUseSide：朝向点的那面
            Tk::Heater => {
                self.set(p, with(id, "facing", DIR_NAMES[u.face]));
                true
            }
            // GasGeneratorTileEntity：HORIZONTAL，能转（线头跟着挪）
            Tk::GasGen => {
                let ccw = u.shift != (u.face == DOWN);
                let s = world::turn::rotate_state(id, if ccw { 3 } else { 1 });
                self.set(p, s);
                self.refresh_offsets(p);
                true
            }
            // 不是 IE 的方块实体：锤子没反应
            Tk::Flare | Tk::AutoLube => false,
            // 能转的方向方块实体：canHammerRotate = false
            Tk::Conn { .. } | Tk::Transformer { .. } | Tk::PostTransformer | Tk::Meter | Tk::Windmill | Tk::Watermill | Tk::StripCurtain | Tk::Toolbox | Tk::Feedthrough => false,
            // IEEntityBlock 锤子：PISTON_INVERTED 不在 switch 里，朝向不变但算用过
            Tk::Electromagnet => true,
            _ => {
                // RotationUtil.rotateBlock：别的方块按原版 rotate 转（潜行 != 点底面 → 逆时针）
                if crate::level::kind(id) == crate::level::Kind::Chest && !reg().is(id, "type", "single") {
                    return false;
                }
                let ccw = u.shift != (u.face == DOWN);
                let s = world::turn::rotate_state(id, if ccw { 3 } else { 1 });
                if s == id || !self.survives(s, p) {
                    return false;
                }
                self.set(p, s);
                true
            }
        }
    }

    /// 改了线头位置（断路开关转了）：重算这里所有线（GlobalWireNetwork.updateCatenaryData）。
    pub(crate) fn refresh_offsets(&mut self, p: IVec3) {
        for i in self.lv.wirenet.at_block(p) {
            let Some(c) = self.lv.wirenet.get(i).cloned() else { continue };
            if c.internal_kind() {
                continue;
            }
            self.lv.wirenet.remove(i);
            let n = Conn::new(c.wire, c.a, c.b, self.conn_offset(c.a, c.b.pos, c.wire), self.conn_offset(c.b, c.a.pos, c.wire));
            self.lv.wirenet.add(n);
        }
    }

    /// 螺丝刀（IScrewdriverInteraction）：断路开关信号反过来。
    pub(crate) fn ie_screwdriver(&mut self, u: &Use, h: &mut Hand) -> bool {
        let p = u.pos;
        let id = self.get(p);
        if matches!(tk(id), Tk::Pump | Tk::Placer) {
            return self.rs_invert(p, h);
        }
        if matches!(tk(id), Tk::Lantern | Tk::Cagelamp) {
            return self.light_screwdriver(p, u.shift);
        }
        if tk(id) == Tk::Floodlight {
            return self.floodlight_screwdriver(p, &mut h.say);
        }
        if tk(id) == Tk::StripCurtain {
            return self.curtain_screwdriver(p, id, &mut h.say);
        }
        if tk(id) == Tk::Electromagnet {
            return self.magnet_screwdriver(p, u.shift, &mut h.say);
        }
        if tk(id) == Tk::Flare {
            return self.flare_screwdriver(p, id, h);
        }
        let Tk::Breaker { rs } = tk(id) else { return false };
        let old = self.breaker_passes(p, id, rs);
        let t = self.tech(p);
        t.v[0] ^= 1;
        let inv = t.v[0] != 0;
        h.say = Some((if inv { "chat.immersiveengineering.info.rsSignal.invertedOn" } else { "chat.immersiveengineering.info.rsSignal.invertedOff" }, Vec::new()));
        for d in 0..6 {
            self.lv.mark(p + vec(d));
        }
        if old != self.breaker_passes(p, id, rs) {
            self.sync_internals(p);
        }
        true
    }

    // ---------------- 红石 ----------------

    /// 断路开关往外给的红石（getWeakRSOutput / getStrongRSOutput）。
    pub(crate) fn ie_signal(&self, p: IVec3, id: BlockId, d: usize, strong: bool) -> u8 {
        match tk(id) {
            Tk::Breaker { rs: false } => {
                let lit = on(id, "active") ^ self.tech_ref(p).is_some_and(|t| t.v[0] != 0);
                if lit && (!strong || opposite(d) == facing_of(id)) { 15 } else { 0 }
            }
            Tk::MachineInterface => super::mif::signal(id, self.tech_ref(p).map_or(0, |t| t.v[3]), d),
            Tk::StripCurtain => self.curtain_signal(p, id, d, strong),
            Tk::Computer => self.cc_signal(p, id, d),
            // ConnectorRedstoneBlockEntity.getWeakRSOutput / getStrongRSOutput
            Tk::Rs(Rs::Conn | Rs::Probe) if rs_output(id) => {
                let f = facing_of(id);
                let out = self.tech_ref(p).map_or(0, |t| t.v[0].clamp(0, 15) as u8);
                if d == f || strong && d != opposite(f) { 0 } else { out }
            }
            _ => 0,
        }
    }

    /// 比较器读数（IComparatorOverride）。
    pub(crate) fn ie_analog(&self, p: IVec3, id: BlockId) -> u8 {
        match tk(id) {
            Tk::Capacitor { .. } | Tk::Meter => self.tech_ref(p).map_or(0, |t| t.v[7].max(0) as u8),
            Tk::Charger => self.tech_ref(p).map_or(0, |t| t.v[1].clamp(0, 15) as u8),
            Tk::Barrel { .. } => self.barrel_analog(p),
            // Utils.calcRedstoneFromInventory
            Tk::Crate { .. } => self.lv.entities.get(&p).map_or(0, |b| crate::redstone::fullness(b.items.iter())),
            Tk::Mek(k) => self.mek_analog(p, k),
            _ => 0,
        }
    }

    // ---------------- 每刻 ----------------

    /// 科技方块的 tickServer。返回 false = 不用再叫了。
    pub(crate) fn tick_tech(&mut self, p: IVec3, id: BlockId) -> bool {
        match tk(id) {
            Tk::Conn { relay: false, .. } => self.conn_tick(p, id),
            Tk::Capacitor { volt, creative } => self.capacitor_tick(p, id, volt, creative),
            Tk::Breaker { rs: true } => {
                // RedstoneBreakerBlockEntity.tickServer
                let active = on(id, "active");
                if self.powered(p) == active {
                    self.set(p, withb(id, "active", !active));
                    self.sync_internals(p);
                }
            }
            Tk::Meter if self.ie_dummy(p, id) == 0 => self.meter_tick(p, id),
            Tk::Rs(k) => self.rs_tick(p, id, k),
            Tk::Desk => return self.desk_tick(p, id),
            // 电路台：产物格跟着料、电、选的指令变；逻辑单元：格子里的板换了就重算（doGraphicalUpdates）
            Tk::CircuitTable => {
                if on(id, "multiblockslave") {
                    return false;
                }
                self.table_tick(p);
            }
            Tk::LogicUnit => self.logic_update(p),
            Tk::MachineInterface => self.mif_tick(p, id),
            Tk::Cloche if super::fe::part(id) == 0 => self.cloche_tick(p, id),
            Tk::Cloche => return false,
            Tk::SampleDrill if super::fe::part(id) == 0 => return self.drill_tick(p),
            Tk::Thermo => self.thermo_tick(p),
            Tk::Windmill => self.windmill_tick(p, id),
            Tk::Watermill => return self.watermill_tick(p, id),
            Tk::Heater => self.heater_tick(p, id),
            Tk::Charger => self.charger_tick(p),
            Tk::Barrel { metal } => self.barrel_tick(p, id, metal),
            Tk::Pump => return self.pump_tick(p, id),
            Tk::Placer => self.placer_tick(p),
            Tk::Batcher => self.batcher_tick(p),
            Tk::ELantern => self.elantern_tick(p),
            Tk::Floodlight => self.floodlight_tick(p),
            Tk::StripCurtain => self.curtain_tick(p, id),
            Tk::Electromagnet => self.magnet_tick(p, id),
            Tk::Conveyor(super::conveyor::Conv::Extract) => return self.conveyor_tick(p),
            Tk::Well => return self.well_tick(p),
            Tk::Seismic => return self.survey_tick(p, id),
            Tk::GasGen => self.gasgen_tick(p),
            Tk::Flare => return self.flare_tick(p, id),
            Tk::Mek(k) => return self.mek_tick(p, id, k),
            Tk::Computer => self.cc_tick(p, id),
            Tk::None => return false,
            _ => return false,
        }
        true
    }

    fn capacitor_tick(&mut self, p: IVec3, id: BlockId, volt: Volt, creative: bool) {
        let (_, _, max_out) = super::fe::capacitor(volt, creative);
        for f in 0..6 {
            if super::fe::side_config(id, f) != 2 {
                continue;
            }
            let stored = if creative { i32::MAX as i64 } else { self.tech_ref(p).map_or(0, |t| t.energy) };
            let out = (max_out as i64).min(stored) as i32;
            let n = p + vec(f);
            if self.fe_cap(n, opposite(f)).is_some() {
                let put = self.fe_receive(n, opposite(f), out, false);
                if !creative && put > 0 {
                    self.tech(p).energy -= put as i64;
                }
            }
        }
        if self.lv.time as i64 % 32 == ((p.x ^ p.z) & 31) as i64 {
            let (e, cap) = self.fe_stored(p);
            let v = (15.0 * (e as f32 / cap as f32)) as i32;
            let t = self.tech(p);
            if t.v[7] != v {
                t.v[7] = v;
                self.analog_changed(p);
            }
        }
    }

    fn meter_tick(&mut self, p: IVec3, id: BlockId) {
        let key = (p.x as i64 & 0x3FFFFFF) << 38 | (p.z as i64 & 0x3FFFFFF) << 12 | (p.y as i64 & 0xFFF);
        if (self.lv.time as i64 & 31) == (key & 31) || self.tech_ref(p).is_none_or(|t| t.v[7] < 0) {
            self.meter_comparator(p, id);
        }
        let shunt = Conn::internal(p, 1, 0);
        let moved = self.lv.wirenet.find(&shunt).and_then(|i| self.lv.wirenet.last.get(&i).copied()).unwrap_or(0.0);
        let t = self.tech(p);
        let i = t.v[6] as usize;
        if i >= t.hist.len() {
            t.hist.push(moved);
        } else {
            t.hist[i] = moved;
        }
        t.v[6] = ((i + 1) % 20) as i32;
    }

    fn meter_average(&self, master: IVec3) -> i32 {
        let Some(t) = self.tech_ref(master) else { return 0 };
        if t.hist.is_empty() {
            return 0;
        }
        (t.hist.iter().sum::<f64>() / t.hist.len() as f64).round() as i32
    }

    fn meter_comparator(&mut self, p: IVec3, _id: BlockId) {
        let net = &self.lv.wirenet;
        let mut max = i32::MAX;
        for i in 0..2u8 {
            let mut sum = 0i64;
            for &k in net.at(Cp::new(p, i)) {
                if let Some(c) = net.get(k)
                    && !c.internal_kind()
                    && c.wire.energy()
                {
                    sum = (sum + c.wire.transfer_rate() as i64).min(i32::MAX as i64);
                }
            }
            max = max.min(sum as i32);
        }
        let v = if max == 0 { 0 } else { (15.0 * (self.meter_average(p) as f64 / max as f64)).ceil() as i32 };
        let old = self.tech_ref(p).map_or(-1, |t| t.v[7]);
        self.tech(p).v[7] = v;
        if self.lv.entities.contains_key(&(p + IVec3::Y)) {
            self.tech(p + IVec3::Y).v[7] = v;
        }
        if old != v {
            self.analog_changed(p);
            self.analog_changed(p + IVec3::Y);
        }
    }

    // ---------------- 接线器 ----------------

    fn conn_rate(id: BlockId) -> i32 {
        match tk(id) {
            Tk::Conn { volt, .. } => volt.wire().connector_rate(),
            _ => 0,
        }
    }

    /// getDirectTarget：贴着的那块（问它贴着我的那面）。
    fn conn_target(&self, p: IVec3, id: BlockId) -> Option<(IVec3, usize, super::fe::Cap)> {
        let f = facing_of(id);
        let n = p + vec(f);
        self.fe_cap(n, opposite(f)).map(|c| (n, opposite(f), c))
    }

    fn cv(&mut self, p: IVec3) -> &mut [i32; 8] {
        &mut self.tech(p).v
    }

    fn conn_tick(&mut self, p: IVec3, id: BlockId) {
        let rate = Self::conn_rate(id);
        let v = *self.cv(p);
        let max_out = v[1].min(rate - v[2]);
        if max_out > 0
            && let Some((n, side, _)) = self.conn_target(p, id)
        {
            let put = self.fe_receive(n, side, max_out, false);
            let v = self.cv(p);
            v[1] -= put;
            v[2] = v[2].saturating_add(put);
        }
    }

    /// canPullDirectlyFrom。
    fn pullable(c: Option<(IVec3, usize, super::fe::Cap)>) -> Option<(IVec3, usize)> {
        c.filter(|(_, _, c)| c.extract && !c.receive && !c.active).map(|(n, s, _)| (n, s))
    }

    fn conn_available(&mut self, p: IVec3, id: BlockId) -> i32 {
        let rate = Self::conn_rate(id);
        let v = *self.cv(p);
        let queued = v[0].min(rate);
        rate.min(queued.saturating_add(v[4]))
    }

    fn conn_requested(&mut self, p: IVec3, id: BlockId) -> i32 {
        let rate = Self::conn_rate(id);
        let v = *self.cv(p);
        if v[5] != 0 {
            return 0;
        }
        match self.conn_target(p, id) {
            Some((n, side, c)) if c.receive => {
                let total = self.fe_receive(n, side, rate, true);
                (rate - v[1]).max(0).min((total - v[1]).max(0))
            }
            Some((_, _, c)) if !c.extract => (rate - v[1]).max(0).min((v[7] - v[1]).max(0)),
            _ => 0,
        }
    }

    fn conn_insert(&mut self, p: IVec3, id: BlockId, amount: i32) {
        let rate = Self::conn_rate(id);
        let v = self.cv(p);
        let got = amount.min((rate - v[1]).max(0));
        if got > 0 {
            v[1] = v[1].saturating_add(got);
        }
    }

    fn conn_extract_checked(&mut self, p: IVec3, id: BlockId, amount: i32) -> i32 {
        let amount = amount.max(0);
        let v = self.cv(p);
        let from_queue = amount.min(v[0]);
        v[0] -= from_queue;
        let remaining = amount - from_queue;
        let direct_avail = v[4];
        let mut from_direct = 0;
        if remaining > 0
            && direct_avail > 0
            && let Some((n, side)) = Self::pullable(self.conn_target(p, id))
        {
            let want = remaining.min(direct_avail);
            from_direct = want.min(self.fe_extract(n, side, want, false)).max(0);
            let v = self.cv(p);
            v[4] -= from_direct;
            v[3] = v[3].saturating_add(from_direct);
        }
        from_queue + from_direct
    }

    fn conn_start(&mut self, p: IVec3, id: BlockId) {
        let rate = Self::conn_rate(id);
        let v = self.cv(p);
        v[2] = 0;
        v[3] = 0;
        v[7] = v[6];
        v[6] = 0;
        let queued = v[0].min(rate);
        v[4] = 0;
        let limit = (rate - queued).max(0);
        let mut direct = 0;
        if limit > 0
            && let Some((n, side)) = Self::pullable(self.conn_target(p, id))
        {
            direct = limit.min(self.fe_extract(n, side, limit, true)).max(0);
        }
        let v = self.cv(p);
        v[4] = direct;
        v[5] = (queued > 0 || direct > 0) as i32;
    }

    /// receiveEnergyFromMachine：贴着的机器往网里送。
    pub(crate) fn conn_receive(&mut self, p: IVec3, amount: i32, simulate: bool) -> i32 {
        let id = self.get(p);
        let rate = Self::conn_rate(id);
        let v = *self.cv(p);
        let max = (rate - v[3]).min(amount);
        if max <= 0 {
            return 0;
        }
        let mut got = rate.min(max);
        got = (rate - v[0]).min(got);
        if got <= 0 {
            return 0;
        }
        let demand = self.visible_demand(Cp::new(p, 0), rate);
        let v = self.cv(p);
        got = got.min((demand - v[0]).max(0));
        if got <= 0 {
            return 0;
        }
        if !simulate {
            v[0] = v[0].saturating_add(got);
            v[3] = v[3].saturating_add(got);
            v[5] = 1;
        }
        got
    }

    /// extractEnergyForMachine：贴着的机器从网里拿。
    pub(crate) fn conn_extract(&mut self, p: IVec3, amount: i32, simulate: bool) -> i32 {
        let id = self.get(p);
        let rate = Self::conn_rate(id);
        let v = self.cv(p);
        let got = amount.min(v[1]).min((rate - v[2]).max(0));
        let unmet = rate.min(amount) - got;
        if unmet > 0 {
            v[6] = v[6].max(unmet);
        }
        if !simulate && got > 0 {
            v[1] -= got;
            v[2] += got;
        }
        got
    }

    /// getVisibleNetworkDemand → EnergyTransferHandler.getRequestedEnergyForSource。
    fn visible_demand(&mut self, source: Cp, max: i32) -> i32 {
        if max <= 0 || self.querying.contains(&source.pos) {
            return 0;
        }
        self.querying.push(source.pos);
        self.ensure_plans();
        let paths: Option<Vec<(Cp, f64)>> = self
            .lv
            .wirenet
            .plans
            .values()
            .flat_map(|pl| pl.sources.iter())
            .find(|(s, _)| *s == source)
            .map(|(_, ps)| ps.iter().map(|sp| (sp.sink, sp.loss)).collect());
        let mut out = 0;
        if let Some(paths) = paths {
            let mut sum = 0.0;
            out = -1;
            for (sink, loss) in paths {
                let sid = self.get(sink.pos);
                let want = if matches!(tk(sid), Tk::ELantern | Tk::Floodlight | Tk::RazorWire) { self.light_requested(sink.pos) } else { self.conn_requested(sink.pos, sid) };
                let kept = 1.0 - loss;
                if want > 0 && kept > 0.0 {
                    sum += want as f64 / kept;
                }
                if sum >= max as f64 {
                    out = max;
                    break;
                }
            }
            if out < 0 {
                out = max.min(sum.ceil() as i32);
            }
        }
        self.querying.retain(|q| *q != source.pos);
        out
    }

    // ---------------- 红石线（RedstoneNetworkHandler） ----------------
    // 红石接头的 v：0 输出、1 rsDirty、2 上次看到的最大红石输入、3 探针阈值、4 探针 lastOutput、5 看过的电线网版本。
    // 输入输出、频道在方块属性里（io / channel，探针 rx / tx）。

    /// getRSInput：这一面进来的红石。同一个网、同一频道的红石接线器给的不算（acceptSignalFrom）；
    /// 旁边的红石线没朝这边也算它的强度（updateRSForSide）。
    fn rs_side_input(&mut self, p: IVec3, id: BlockId, d: usize) -> u8 {
        let q = p + vec(d);
        let qid = self.get(q);
        if matches!(tk(qid), Tk::Rs(Rs::Conn | Rs::Probe)) && rs_rx(qid) == rs_rx(id) && self.lv.wirenet.members(Cp::new(p, 0)).iter().any(|c| c.pos == q) {
            return 0;
        }
        let mut v = self.emitted(q, d);
        if v == 0 && d != opposite(facing_of(id)) && crate::level::kind(qid) == crate::level::Kind::Wire {
            v = num(qid, "power") as u8;
        }
        v
    }

    fn rs_max_input(&mut self, p: IVec3, id: BlockId) -> u8 {
        (0..6).map(|d| self.rs_side_input(p, id, d)).max().unwrap_or(0)
    }

    /// onNeighborBlockChange：输入的红石变了就标脏。
    pub(crate) fn ie_neighbor(&mut self, p: IVec3, id: BlockId) {
        match tk(id) {
            Tk::Thermo => return self.thermo_recalc(p),
            Tk::Watermill => return self.watermill_changed(p, id),
            Tk::Conveyor(_) => return self.conveyor_neighbor(p),
            Tk::Chute => return self.chute_walls(p),
            Tk::RazorWire => return self.razor_refresh(p),
            Tk::Pipe => return self.pipe_refresh(p),
            Tk::Turntable => return self.turntable_neighbor(p),
            Tk::Cagelamp => return self.cagelamp_update(p),
            Tk::Mek(_) => return self.mek_neighbor(p, id),
            _ => {}
        }
        if let Tk::Rs(Rs::Conn | Rs::Probe) = tk(id) {
            let now = self.rs_max_input(p, id) as i32;
            let v = &mut self.tech(p).v;
            if v[2] != now {
                v[2] = now;
                if rs_input(id) {
                    v[1] = 1;
                }
            }
        }
    }

    fn rs_tick(&mut self, p: IVec3, id: BlockId, k: Rs) {
        let version = self.lv.wirenet.version as i32 & i32::MAX;
        let time = self.lv.time;
        let mut dirty = {
            let v = &mut self.tech(p).v;
            // 接上、拆掉线，小网变了（setLocalNet / onConnectorLoaded / onConnectorRemoved）
            v[1] != 0 || v[5] != version
        };
        // RedstoneTimerBlockEntity.tickServer：先走计时，再 super（脏了就重算网）
        if k == Rs::Timer {
            let v = &mut self.tech(p).v;
            let set_out = |v: &mut [i32; 8], o: i32, dirty: &mut bool| {
                if v[0] != o {
                    v[0] = o;
                    *dirty = true;
                }
            };
            if v[3] > 0 && v[0] > 0 {
                set_out(v, 0, &mut dirty);
            }
            v[3] += 1;
            if v[3] >= timer_setting(v) {
                let active = timer_active(v);
                set_out(v, if active { 15 } else { 0 }, &mut dirty);
                if active {
                    v[3] = 0;
                }
            }
        }
        // ConnectorProbeBlockEntity.tickServer：每 8 刻读一次比较器
        if k == Rs::Probe && time % 8 == ((p.x ^ p.z) & 7) as u64 {
            let read = self.probe_reading(p, id) as i32;
            let v = &mut self.tech(p).v;
            let out = if read >= v[3] { read } else { 0 };
            if out != v[4] {
                v[4] = out;
                dirty = true;
            }
        }
        if dirty {
            // 配线盘左边那头是另一张网（线变了两张都重算）
            let stale = self.tech(p).v[5] != version;
            self.rs_update(p);
            if k == Rs::Board && stale {
                self.rs_update_cp(Cp::new(p, 1));
            }
        }
        // SirenBlockEntity.tickServer：响着每 160 刻放一次声（音量 4）。
        // （每 80 刻让 48 格内的生物记住听到钟声、袭击者发光：没有村民和袭击者，不做）
        if k == Rs::Siren {
            let v = &mut self.tech(p).v;
            if v[0] != 0 {
                let ring = v[4] % 160 == 0;
                v[4] += 1;
                if ring {
                    let name = ["siren", "klaxon", "buzzer"][v[3].clamp(0, 2) as usize];
                    self.lv.events.push(Event::Sound { pos: p.as_dvec3() + 0.5, name: format!("immersiveengineering:{name}"), volume: 4.0, pitch: 1.0 });
                }
            } else {
                v[4] = 0;
            }
        }
        // RedstoneStateCellBlockEntity.tickServer：有输出时每 32 刻冒 4 颗小红尘
        if k == Rs::Cell && self.tech(p).v[0] > 0 && time % 32 == ((p.x ^ p.z) & 31) as u64 {
            let at = p.as_dvec3() + 0.5 + step(facing_of(id)) * 0.25;
            self.lv.events.push(Event::Puff { kind: "ie_rs_dust", pos: at, spread: DVec3::splat(0.05), count: 4 });
        }
    }

    /// getComparatorSignal：对着的方块的比较器读数；隔一块能导电的方块也能读。
    /// （原版隔着方块对着空气时还会读展示框；这里的展示框是方块不是实体，按方块的比较器读数走。）
    fn probe_reading(&self, p: IVec3, id: BlockId) -> u8 {
        let f = facing_of(id);
        let q = p + vec(f);
        let qid = self.get(q);
        if let Some(v) = self.analog(qid, q) {
            return v;
        }
        if crate::place::conductor(qid) {
            let r = q + vec(f);
            if let Some(v) = self.analog(self.get(r), r) {
                return v;
            }
        }
        0
    }

    /// updateInput：这个接头往网里送的 16 个频道。
    fn rs_emitted(&mut self, cp: Cp) -> [u8; 16] {
        let (p, id) = (cp.pos, self.get(cp.pos));
        let mut out = [0u8; 16];
        match tk(id) {
            // RedstoneSwitchboardBlockEntity.updateInput：右边那头送配好的 16 个输出
            Tk::Rs(Rs::Board) => {
                if cp.idx != 0 {
                    return out;
                }
                let v = self.tech(p).v;
                for (i, o) in out.iter_mut().enumerate() {
                    *o = board_out(&v, i);
                }
            }
            Tk::Rs(Rs::Siren) => return out,
            Tk::Rs(Rs::Conn) => {
                let now = self.rs_max_input(p, id);
                if rs_input(id) {
                    out[rs_rx(id)] = now;
                }
                self.tech(p).v[2] = now as i32;
            }
            Tk::Rs(Rs::Probe) => out[rs_tx(id)] = self.tech(p).v[4].clamp(0, 15) as u8,
            // updateInput：signals[redstoneChannel] = output
            Tk::Rs(Rs::Cell | Rs::Timer) => out[rs_rx(id)] = self.tech(p).v[0].clamp(0, 15) as u8,
            Tk::Rs(Rs::Bundled) => {
                if let Some(b) = self.bundle_input(p, id) {
                    for i in 0..16 {
                        out[i] = out[i].max(b[i]);
                    }
                }
            }
            _ => {}
        }
        self.tech(p).v[1] = 0;
        out
    }

    /// RedstoneNetworkHandler.updateValues：网里每个红石接头送的取最大，再告诉每个接头（onChange）。
    fn rs_update(&mut self, p: IVec3) {
        self.rs_update_cp(Cp::new(p, 0));
    }

    fn rs_update_cp(&mut self, cp: Cp) {
        let version = self.lv.wirenet.version as i32 & i32::MAX;
        let all: Vec<Cp> = self.lv.wirenet.members(cp).into_iter().filter(|c| matches!(tk(self.get(c.pos)), Tk::Rs(k) if c.idx == 0 || k == Rs::Board)).collect();
        let mut sent = Vec::with_capacity(all.len());
        let mut total = [0u8; 16];
        for &c in &all {
            let e = self.rs_emitted(c);
            for i in 0..16 {
                total[i] = total[i].max(e[i]);
            }
            sent.push(e);
        }
        for (k, &c) in all.iter().enumerate() {
            let q = c.pos;
            let id = self.get(q);
            self.tech(q).v[5] = version;
            match tk(id) {
                // RedstoneSwitchboardBlockEntity.onChange：左边那头的网变了，按配线算 16 个输出，下一刻重算右边那张网
                Tk::Rs(Rs::Board) => {
                    if c.idx == 1 {
                        let v = &mut self.tech(q).v;
                        for o in 0..16 {
                            if let Some((input, invert)) = board_setting(v, o) {
                                let x = total[input];
                                set_board_out(v, o, if invert { 15 - x } else { x });
                            }
                        }
                        v[1] = 1;
                    }
                }
                // SirenBlockEntity.onChange：自己那个频道有信号就响
                Tk::Rs(Rs::Siren) => {
                    let v = &mut self.tech(q).v;
                    v[0] = (total[v[2].clamp(0, 15) as usize] > 0) as i32;
                }
                Tk::Rs(Rs::Conn | Rs::Probe) => {
                    let out = total[rs_rx(id)] as i32;
                    let v = &mut self.tech(q).v;
                    if v[0] != out {
                        v[0] = out;
                        if rs_output(id) {
                            // markContainingBlockForUpdate + updateNeighborsAt(贴着的那格)：两格的邻居都通知
                            self.rs_notify(q, id);
                        }
                    }
                }
                // RedstoneStateCellBlockEntity.onChange：置位 / 复位；同一个频道就是翻转（要先松开才能再翻）
                Tk::Rs(Rs::Cell) => {
                    let v = &mut self.tech(q).v;
                    let (set, reset) = (total[v[2].clamp(0, 15) as usize] as i32, total[v[3].clamp(0, 15) as usize] as i32);
                    let old = v[0];
                    if v[2] == v[3] {
                        if set <= 0 {
                            v[4] = 0;
                        } else if v[4] == 0 {
                            v[0] = if v[0] > 0 { 0 } else { set };
                            v[4] = 1;
                        }
                    } else if set > 0 {
                        v[0] = set;
                    } else if reset > 0 {
                        v[0] = 0;
                    }
                    if v[0] != old {
                        v[1] = 1;
                    }
                }
                // RedstoneTimerBlockEntity.onChange：控制频道来了信号就从头计
                Tk::Rs(Rs::Timer) => {
                    let v = &mut self.tech(q).v;
                    let had = v[6] != 0;
                    v[6] = (total[v[7].clamp(0, 15) as usize] > 0) as i32;
                    if v[6] != 0 && !had && timer_active(v) {
                        v[3] = 0;
                    }
                }
                Tk::Rs(Rs::Bundled) => {
                    // 给贴着的 CC 电脑读的（ComputerCraftCompatModule：getValue(color) > 0 的位）
                    self.tech(q).v[6] = (0..16).filter(|&i| total[i] > 0).fold(0, |b, i| b | 1 << i);
                    // getValuesExcluding(自己)
                    let mut others = [0u8; 16];
                    for (j, e) in sent.iter().enumerate() {
                        if j != k {
                            for i in 0..16 {
                                others[i] = others[i].max(e[i]);
                            }
                        }
                    }
                    self.bundle_change(q, id, others);
                    self.rs_notify(q, id);
                }
                _ => {}
            }
        }
    }

    /// 螺丝刀界面改了红石接头的设置（receiveMessageFromClient → updateAfterConfigure）：
    /// state = 新的 io / channel / rx / tx；field = 改方块实体里的一个数（见 RS_FIELDS）。
    pub fn ie_configure_rs(&mut self, p: IVec3, state: BlockId, field: Option<(usize, i32)>) {
        let k = tk(state);
        if !matches!(k, Tk::Rs(_)) || !reg().same_block(self.get(p), state) {
            return;
        }
        self.set(p, state);
        if let Some((i, x)) = field {
            let Tk::Rs(r) = k else { return };
            let Some(&(_, lo, hi)) = RS_FIELDS.iter().find(|f| f.0 == (r, i)) else { return };
            self.tech(p).v[i] = x.clamp(lo, hi);
        }
        // SirenBlockEntity.receiveMessageFromClient 不调 updateAfterConfigure：等网下回变了才按新频道响
        if k == Tk::Rs(Rs::Siren) {
            return;
        }
        // RedstoneTimerBlockEntity.updateAfterConfigure：resetTimer
        if k == Tk::Rs(Rs::Timer) {
            let v = &mut self.tech(p).v;
            if timer_active(v) {
                v[3] = 0;
            }
        }
        self.rs_update(p);
    }

    /// 配线盘界面（receiveMessageFromClient）：接一根线（addSetting：同输入或同输出的旧线拔掉）或拔掉某个输出上的线。
    /// （原版拔线时那个输出的值不清，留着上次的；照抄）
    pub fn ie_switchboard(&mut self, p: IVec3, out: usize, set: Option<(usize, bool)>) {
        if tk(self.get(p)) != Tk::Rs(Rs::Board) || out > 15 {
            return;
        }
        let v = &mut self.tech(p).v;
        if let Some((input, _)) = set {
            for o in 0..16 {
                if board_setting(v, o).is_some_and(|(i, _)| i == input) {
                    put_board_setting(v, o, None);
                }
            }
        }
        put_board_setting(v, out, set.map(|(i, inv)| (i.min(15), inv)));
        v[1] = 1;
    }

    fn rs_notify(&mut self, q: IVec3, id: BlockId) {
        let a = q + vec(facing_of(id));
        for d in 0..6 {
            self.lv.mark(q + vec(d));
            self.lv.mark(a + vec(d));
        }
    }

    /// 捆绑接线器贴着的东西送进网的（RedstoneBundleConnection.updateInput + EXTRA_SOURCES）：
    /// 逻辑单元、物品分批器、机器接口、无线电塔、CC 电脑做到时接上。
    fn bundle_input(&mut self, p: IVec3, id: BlockId) -> Option<[u8; 16]> {
        let f = facing_of(id);
        if tk(self.get(p + vec(f))) == Tk::Batcher {
            return Some(self.batcher_bundle(p + vec(f)));
        }
        if tk(self.get(p + vec(f))) == Tk::LogicUnit {
            return Some(self.logic_bundle(p + vec(f)));
        }
        if tk(self.get(p + vec(f))) == Tk::MachineInterface {
            return Some(self.mif_bundle(p + vec(f)));
        }
        if tk(self.get(p + vec(f))) == Tk::Computer {
            return self.cc_bundle_source(p + vec(f), opposite(f));
        }
        self.radio_bundle_input(p + vec(f), opposite(f))
    }

    /// 网里别的接头的值告诉捆绑接线器贴着的东西（RedstoneBundleConnection.onChange）。
    fn bundle_change(&mut self, p: IVec3, id: BlockId, values: [u8; 16]) {
        let f = facing_of(id);
        if tk(self.get(p + vec(f))) == Tk::LogicUnit {
            return self.logic_change(p + vec(f), opposite(f), values);
        }
        if tk(self.get(p + vec(f))) == Tk::MachineInterface {
            return self.mif_change(p + vec(f), values);
        }
        self.radio_bundle_change(p + vec(f), opposite(f), values);
    }

    /// 贴着的东西 markDirty：这个红石接头所在的网重算。
    /// （原版 pollDirty / dirtyExtraSource：标脏，下回 tick 再重算，不在别人的 onChange 里套着算）
    pub(crate) fn rs_refresh(&mut self, p: IVec3) {
        if matches!(tk(self.get(p)), Tk::Rs(_)) {
            self.tech(p).v[1] = 1;
        }
    }

    // ---------------- 电网 ----------------

    /// updateSourcesAndSinks：每个小网的电源、用电处、限流线、各条路。
    fn ensure_plans(&mut self) {
        if !self.lv.wirenet.plans_stale() {
            return;
        }
        let comps = self.lv.wirenet.components();
        let mut plans = HashMap::new();
        for (n, cps) in comps.iter().enumerate() {
            let mut plan = Plan::default();
            let mut ends = Vec::new();
            for &cp in cps {
                let id = self.get(cp.pos);
                match tk(id) {
                    Tk::Conn { relay: false, .. } | Tk::ELantern | Tk::Floodlight | Tk::RazorWire | Tk::GasGen if cp.idx == 0 && self.loaded_at(cp.pos) => ends.push(cp),
                    t @ (Tk::Transformer { .. } | Tk::PostTransformer) if self.ie_dummy(cp.pos, id) == 0 => {
                        // getPowerLimit：两头都接了才有，取小的
                        let _ = t;
                        let (r, l) = (self.wire_at(Cp::new(cp.pos, RIGHT)), self.wire_at(Cp::new(cp.pos, LEFT)));
                        let lim = match (r, l) {
                            (Some(a), Some(b)) => a.transfer_rate().min(b.transfer_rate()) as f64,
                            _ => 0.0,
                        };
                        for &i in self.lv.wirenet.at(cp) {
                            plan.limits.insert(i, (lim, lim));
                        }
                    }
                    _ => {}
                }
            }
            plan.phase = ends.clone();
            for &src in &ends {
                let paths = self.lv.wirenet.dijkstra(src);
                let mut list = Vec::new();
                for &sink in &ends {
                    if sink == src {
                        continue;
                    }
                    let Some((conns, loss)) = paths.get(&sink) else { continue };
                    let mut f = 1.0;
                    let factors = conns
                        .iter()
                        .map(|&i| {
                            f *= 1.0 - self.lv.wirenet.get(i).map_or(0.0, |c| c.basic_loss());
                            f
                        })
                        .collect();
                    let limiting = conns.iter().copied().filter(|i| plan.limits.contains_key(i)).collect();
                    list.push(SinkPath { sink, conns: conns.clone(), loss: *loss, factors, limiting, planned: 0.0 });
                }
                plan.sources.push((src, list));
            }
            plans.insert(n as u32, plan);
        }
        self.lv.wirenet.set_plans(plans);
    }

    /// EnergyTransferHandler.update：每刻在方块实体之后走一次。
    pub(crate) fn tick_wires(&mut self) {
        if self.lv.wirenet.is_empty() {
            return;
        }
        self.ensure_plans();
        let mut plans = std::mem::take(&mut self.lv.wirenet.plans);
        for plan in plans.values_mut() {
            for v in plan.limits.values_mut() {
                v.1 = v.0;
            }
            let phase: Vec<Cp> = plan.phase.iter().copied().filter(|cp| self.loaded_at(cp.pos)).collect();
            for &cp in &phase {
                let id = self.get(cp.pos);
                if matches!(tk(id), Tk::Conn { relay: false, .. }) {
                    self.conn_start(cp.pos, id);
                }
            }
            self.transfer(plan);
            for &cp in &phase {
                if matches!(tk(self.get(cp.pos)), Tk::Conn { relay: false, .. }) {
                    self.cv(cp.pos)[4] = 0;
                }
            }
        }
        // 计划没被别的东西作废就放回去
        if !self.lv.wirenet.plans_stale() {
            self.lv.wirenet.plans = plans;
        }
        let net = &mut self.lv.wirenet;
        net.last = std::mem::take(&mut net.next);
        self.burn_overloaded();
    }

    /// transferPowerBetweenConnectors。
    fn transfer(&mut self, plan: &mut Plan) {
        for si in 0..plan.sources.len() {
            let src = plan.sources[si].0;
            let sid = self.get(src.pos);
            if !matches!(tk(sid), Tk::Conn { relay: false, .. } | Tk::GasGen) || !self.loaded_at(src.pos) {
                continue;
            }
            let available = if tk(sid) == Tk::GasGen { self.gasgen_available(src.pos) } else { self.conn_available(src.pos, sid) };
            if available <= 0 {
                continue;
            }
            let mut max_sum = 0.0;
            let mut active = Vec::new();
            for pi in 0..plan.sources[si].1.len() {
                let (sink, loss) = (plan.sources[si].1[pi].sink, plan.sources[si].1[pi].loss);
                let kid = self.get(sink.pos);
                let light = matches!(tk(kid), Tk::ELantern | Tk::Floodlight | Tk::RazorWire);
                if !(matches!(tk(kid), Tk::Conn { relay: false, .. }) || light) || !self.loaded_at(sink.pos) {
                    continue;
                }
                let base = if light { self.light_requested(sink.pos) } else { self.conn_requested(sink.pos, kid) };
                if base <= 0 {
                    continue;
                }
                let mut limit = f64::MAX;
                let mut conn = None;
                for &c in &plan.sources[si].1[pi].limiting {
                    if let Some(l) = plan.limits.get(&c) {
                        let t = l.1.min(limit);
                        if t < limit {
                            conn = Some(c);
                            limit = t;
                        }
                    }
                }
                let requested = (base as f64).min(limit * (1.0 - loss)) as i32;
                if requested > 0 {
                    let need = (requested as f64 / (1.0 - loss)).min(available as f64);
                    if let Some(c) = conn {
                        plan.limits.get_mut(&c).unwrap().1 = limit - need.min((available as f64 - max_sum).max(0.0));
                    }
                    plan.sources[si].1[pi].planned = need;
                    active.push(pi);
                    max_sum += need;
                }
            }
            if max_sum == 0.0 {
                continue;
            }
            let allowed = (available as f64 / max_sum).min(1.0);
            let planned = if allowed < 1.0 { available } else { max_sum.ceil() as i32 };
            let got = planned.min(if tk(sid) == Tk::GasGen { self.gasgen_extract(src.pos, planned) } else { self.conn_extract_checked(src.pos, sid, planned) }).max(0);
            if got <= 0 {
                continue;
            }
            let factor = allowed * (got as f64 / planned as f64);
            for pi in active {
                let sp = &plan.sources[si].1[pi];
                let at_source = factor * sp.planned;
                for (k, &c) in sp.conns.iter().enumerate() {
                    *self.lv.wirenet.next.entry(c).or_insert(0.0) += at_source * sp.factors[k];
                }
                let sink_factor = sp.factors.last().copied().unwrap_or(1.0);
                let (sink, amount) = (sp.sink, (at_source * sink_factor + 0.01) as i32);
                let kid = self.get(sink.pos);
                if matches!(tk(kid), Tk::ELantern | Tk::Floodlight | Tk::RazorWire) {
                    self.light_insert(sink.pos, amount);
                } else {
                    self.conn_insert(sink.pos, kid, amount);
                }
            }
        }
    }

    /// WireCollisions.handleEntityCollision → WireDamageHandler.onCollided：身子碰到的每一格里、每根带电的裸线电一下。
    /// 从网里能拿到的电（扣掉路上的损耗，不超过线的额定）算伤害，并真的从各个电源扣掉、记进这一刻的传电量
    /// （所以电人也可能把线烧断）。返回每一下的伤害；伤害和击退（朝看的反方向，伤害 / 10）由调用的地方做。
    pub fn ie_shock(&mut self, body: crate::collide::Aabb) -> Vec<f32> {
        let mut out = Vec::new();
        if self.lv.wirenet.is_empty() {
            return out;
        }
        let b = body.deflate(1.0e-5);
        let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let cell = IVec3::new(x, y, z);
                    for i in self.lv.wirenet.through(cell).to_vec() {
                        if let Some(d) = self.shock_one(&body, cell, i) {
                            out.push(d);
                        }
                    }
                }
            }
        }
        out
    }

    fn shock_one(&mut self, body: &crate::collide::Aabb, cell: IVec3, i: u32) -> Option<f32> {
        let c = self.lv.wirenet.get(i)?.clone();
        let extra = c.wire.damage_radius();
        if extra <= 0.0 {
            return None;
        }
        let near = body.inflate(DVec3::splat(extra)).offset(-cell.as_dvec3());
        let inside = |v: DVec3| v.cmpge(near.min).all() && v.cmplt(near.max).all();
        let hit = c.catenary().segments().into_iter().filter(|s| s.0 == cell - c.a.pos).any(|(_, a, b)| inside(a) || inside(b) || near.intersects_segment(a, b));
        if !hit {
            return None;
        }
        // getAvailableEnergy：网里每个有电的电源，沿最短路走到这根线的 A 端
        self.ensure_plans();
        let comp = self.lv.wirenet.component(c.a)?;
        let sources: Vec<Cp> = self.lv.wirenet.plans.get(&comp)?.sources.iter().map(|s| s.0).collect();
        let mut avail = Vec::new();
        let mut paths = None;
        for src in sources {
            let sid = self.get(src.pos);
            if !matches!(tk(sid), Tk::Conn { relay: false, .. } | Tk::GasGen) || !self.loaded_at(src.pos) {
                continue;
            }
            let e = if tk(sid) == Tk::GasGen { self.gasgen_available(src.pos) } else { self.conn_available(src.pos, sid) };
            if e <= 0 {
                continue;
            }
            let paths = paths.get_or_insert_with(|| self.lv.wirenet.dijkstra(c.a));
            if let Some((conns, loss)) = paths.get(&src) {
                avail.push((src, sid, e, conns.clone(), *loss));
            }
        }
        if avail.is_empty() {
            return None;
        }
        let mut total = 0i32;
        for a in &avail {
            total = (total as f64 + a.2 as f64 * (1.0 - a.4)) as i32;
        }
        let total = total.min(c.wire.transfer_rate());
        let dmg = c.wire.damage(total);
        if dmg <= 0.0 {
            return None;
        }
        // ElectricDamageSource.apply 只要伤害大于 0 就算电到（哪怕在无敌时间里没扣血），factor = 1
        for (src, sid, e, conns, _) in avail {
            if tk(sid) == Tk::GasGen {
                self.gasgen_extract(src.pos, e);
            } else {
                self.conn_extract_checked(src.pos, sid, e);
            }
            for k in conns {
                *self.lv.wirenet.next.entry(k).or_insert(0.0) += e as f64;
            }
        }
        Some(dmg)
    }

    /// burnOverloaded：上一刻走的电超过线的上限就烧断（不掉线圈），沿线冒 15 个火星。
    fn burn_overloaded(&mut self) {
        let net = &self.lv.wirenet;
        let burn: Vec<u32> = net.last.iter().filter(|&(&i, &v)| net.get(i).is_some_and(|c| c.wire.energy() && v > c.wire.transfer_rate() as f64)).map(|(&i, _)| i).collect();
        for i in burn {
            let Some(c) = self.lv.wirenet.remove(i) else { continue };
            let cat = c.catenary();
            let base = c.a.pos.as_dvec3();
            for k in 1..16 {
                self.lv.puff("flame", base + cat.point(k as f64 / 16.0), DVec3::ZERO, 1);
            }
            self.after_cut(&c);
        }
    }
}

/// 红石频道（DyeColor 顺序）。
pub const DYES: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

fn dye(id: BlockId, prop: &str) -> usize {
    reg().get(id, prop).and_then(|v| DYES.iter().position(|d| *d == v)).unwrap_or(0)
}

/// redstoneChannel：红石接线器的频道 / 探针收的频道。
pub fn rs_rx(id: BlockId) -> usize {
    dye(id, if tk(id) == Tk::Rs(Rs::Probe) { "rx" } else { "channel" })
}

/// redstoneChannelSending：探针发的频道。
pub fn rs_tx(id: BlockId) -> usize {
    dye(id, "tx")
}

/// 螺丝刀点了开设置界面的（红石接线器、红石探针、状态单元、计时器、警报器、配线盘）。
pub fn has_config(id: BlockId) -> bool {
    matches!(tk(id), Tk::Rs(Rs::Conn | Rs::Probe | Rs::Cell | Rs::Timer | Rs::Siren | Rs::Board))
}

// 配线盘的方块实体：v2 v3 v4 v6 存 16 根配线（每个输出 8 位：bit7 = 有线、bit4 = 反相、低 4 位 = 输入频道），
// v0 / v7 存 16 个输出（每个 4 位），v1 = rsDirty，v5 = 看过的电线网版本。
const BOARD_SET: [usize; 4] = [2, 3, 4, 6];

/// SwitchboardSetting：这个输出接着哪个输入、反不反相。
pub fn board_setting(v: &[i32; 8], out: usize) -> Option<(usize, bool)> {
    let b = (v[BOARD_SET[out / 4]] as u32 >> (out % 4 * 8)) & 0xFF;
    (b & 0x80 != 0).then_some(((b & 15) as usize, b & 0x10 != 0))
}

fn put_board_setting(v: &mut [i32; 8], out: usize, s: Option<(usize, bool)>) {
    let b = s.map_or(0, |(i, inv)| 0x80 | (inv as u32) << 4 | i as u32 & 15);
    let k = BOARD_SET[out / 4];
    let sh = out % 4 * 8;
    v[k] = ((v[k] as u32 & !(0xFF << sh)) | b << sh) as i32;
}

fn board_out(v: &[i32; 8], o: usize) -> u8 {
    let k = if o < 8 { 0 } else { 7 };
    ((v[k] as u32 >> (o % 8 * 4)) & 15) as u8
}

fn set_board_out(v: &mut [i32; 8], o: usize, x: u8) {
    let k = if o < 8 { 0 } else { 7 };
    let sh = o % 8 * 4;
    v[k] = ((v[k] as u32 & !(15 << sh)) | (x as u32 & 15) << sh) as i32;
}

/// 设置界面能改的方块实体字段：(种类, v 的第几个), 最小, 最大。
/// 探针 v3 = 输出阈值；状态单元 v2 = 置位频道、v3 = 复位频道；计时器 v2 = 间隔（刻，0 当 80）、v4 = 要控制信号、v7 = 控制频道。
pub const RS_FIELDS: [((Rs, usize), i32, i32); 8] = [
    ((Rs::Siren, 2), 0, 15),
    ((Rs::Siren, 3), 0, 2),
    ((Rs::Probe, 3), 0, 15),
    ((Rs::Cell, 2), 0, 15),
    ((Rs::Cell, 3), 0, 15),
    ((Rs::Timer, 2), 8, 200),
    ((Rs::Timer, 4), 0, 1),
    ((Rs::Timer, 7), 0, 15),
];

/// RedstoneTimerBlockEntity.timerSetting（默认 80）。
pub fn timer_setting(v: &[i32; 8]) -> i32 {
    if v[2] == 0 { 80 } else { v[2] }
}

/// isActive：不要控制信号，或者有控制信号。
fn timer_active(v: &[i32; 8]) -> bool {
    v[4] == 0 || v[6] != 0
}

/// isRSInput：红石接线器在输入模式；探针一直是。
fn rs_input(id: BlockId) -> bool {
    match tk(id) {
        Tk::Rs(Rs::Conn) => reg().is(id, "io", "in"),
        Tk::Rs(Rs::Probe) => true,
        _ => false,
    }
}

/// isRSOutput：红石接线器在输出模式；探针一直是。
fn rs_output(id: BlockId) -> bool {
    match tk(id) {
        Tk::Rs(Rs::Conn) => reg().is(id, "io", "out"),
        Tk::Rs(Rs::Probe) => true,
        _ => false,
    }
}
