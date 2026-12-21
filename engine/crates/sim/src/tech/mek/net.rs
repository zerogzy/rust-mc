//! 通用机械的传输网络（DynamicBufferedNetwork）：通用线缆（电）、机械管道（流体）；物流管道只用这里的连接。
//!
//! 原版每根管子是一个方块实体，挨着的同类管子合成一张网，网有一个缓冲（容量 = 各段容量之和），每刻把缓冲
//! 平分给接着的机器（EmitUtils.sendToAcceptors）。这里网放在 Level::mek_nets（不存档）；每段管子存档时存
//! 自己那份（updateSaveShares），读档后第一次用到时合成网。拓扑变了只重建受影响的那一片；邻居变了只重算
//! 那一格的接口。
//! 各面连接方式（ConnectionType）存在 Mek::n[0..6]：0 普通、1 只推、2 只拉、3 不连。

use std::collections::{HashMap, HashSet};

use glam::IVec3;
use world::BlockId;

use super::{Kind, Tier, kind};
use crate::place::{Edits, vec};
use crate::tech::fluid::{Fs, Tank};

pub const NORMAL: i64 = 0;
pub const PUSH: i64 = 1;
pub const PULL: i64 = 2;
pub const NONE: i64 = 3;

/// CableTier：每段容量 J。
pub const CABLE: [i64; 4] = [8_000, 128_000, 1_024_000, 8_192_000];
/// PipeTier：(每段容量, 每刻拉多少) mB。
pub const PIPE: [(i64, i32); 4] = [(2_000, 250), (8_000, 1_000), (32_000, 8_000), (128_000, 32_000)];

/// 网的种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Energy,
    Fluid,
    /// 物流管道（没有缓冲，东西一件件走，见 logistic.rs）。
    Item,
}

pub fn family(k: Kind) -> Option<Family> {
    match k {
        Kind::Cable(_) => Some(Family::Energy),
        Kind::Pipe(_) => Some(Family::Fluid),
        Kind::Transporter(_) => Some(Family::Item),
        _ => None,
    }
}

fn tier(k: Kind) -> Tier {
    match k {
        Kind::Cable(t) | Kind::Pipe(t) | Kind::Transporter(t) => t,
        _ => Tier::Basic,
    }
}

/// 一段的容量。
pub fn capacity(k: Kind) -> i64 {
    let t = tier(k).i().min(3);
    match k {
        Kind::Cable(_) => CABLE[t],
        Kind::Pipe(_) => PIPE[t].0,
        _ => 0,
    }
}

/// 一张网。
#[derive(Clone, Debug)]
pub struct Net {
    pub family: Family,
    pub cells: Vec<IVec3>,
    pub cap: i64,
    /// 缓冲：电（J）/ 流体。
    pub energy: i64,
    pub fluid: (u16, i64),
    /// 上一刻送出去多少（prevTransferAmount）。
    pub prev: i64,
    /// 接着的机器：(哪段管子, 往哪个方向)。
    pub acc: Vec<(IVec3, usize)>,
}

impl Net {
    pub fn stored(&self) -> i64 {
        match self.family {
            Family::Energy => self.energy,
            Family::Fluid => self.fluid.1,
            Family::Item => 0,
        }
    }
}

/// 全世界的网。
#[derive(Clone, Debug, Default)]
pub struct Nets {
    pub at: HashMap<IVec3, u32>,
    pub nets: HashMap<u32, Net>,
    next: u32,
    /// 拓扑变了要重建的格子。
    pub dirty: HashSet<IVec3>,
    /// 接口要重算的格子。
    pub refresh: HashSet<IVec3>,
}

impl Nets {
    pub fn of(&self, p: IVec3) -> Option<&Net> {
        self.at.get(&p).and_then(|i| self.nets.get(i))
    }
}

impl Edits<'_> {
    /// 这一面的连接方式。
    pub fn conn_type(&self, p: IVec3, d: usize) -> i64 {
        self.mek_ref(p).map_or(NORMAL, |m| m.n(d))
    }

    /// 两段管子在这一面连得上（同一类、两边都不是“不连”）。
    pub fn transmitters_link(&self, p: IVec3, d: usize) -> bool {
        let (Some(a), Some(b)) = (kind(self.get(p)), kind(self.get(p + vec(d)))) else { return false };
        let (Some(fa), Some(fb)) = (family(a), family(b)) else { return false };
        if fa == Family::Item && fb == Family::Item {
            return self.tp_link(p, d);
        }
        fa == fb && self.conn_type(p, d) != NONE && self.conn_type(p + vec(d), world::blocks::opposite(d)) != NONE
    }

    /// 这一面接着一台能收 / 能出的机器（AcceptorCache）。
    pub fn transmitter_acceptor(&self, p: IVec3, d: usize, f: Family) -> bool {
        if self.conn_type(p, d) == NONE {
            return false;
        }
        let q = p + vec(d);
        if f == Family::Item {
            // 物流管道：能放东西的方块（箱子、机器……）
            if !self.tp_can_connect(p, d) {
                return false;
            }
            return match kind(self.get(q)) {
                Some(k) if super::logistic::is_transporter(k) => false,
                _ => self.is_container(q),
            };
        }
        if kind(self.get(q)).and_then(family) == Some(f) {
            return false;
        }
        let back = world::blocks::opposite(d);
        match f {
            Family::Energy => self.mek_energy_side(q, back).is_some() || self.fe_cap(q, back).is_some(),
            Family::Fluid => kind(self.get(q)).is_some_and(|_| self.mek_fluid_side(q, back).is_some()) || self.fluid_cap(q, back),
            Family::Item => false,
        }
    }

    /// 客户端画连接用：六个方向各连没连（连管子或连机器）。
    pub fn transmitter_sides(&self, p: IVec3) -> [bool; 6] {
        let Some(f) = kind(self.get(p)).and_then(family) else { return [false; 6] };
        std::array::from_fn(|d| self.transmitters_link(p, d) || self.transmitter_acceptor(p, d, f))
    }

    /// 画出来的各面（TransmitterModelData.getConnectionType）：连着就是这面的连接方式，没连 = 不连。
    /// 存在 Mek::n[6]，每面 2 位。
    pub fn transmitter_look(&mut self, p: IVec3) {
        if kind(self.get(p)).and_then(family).is_none() {
            return;
        }
        let sides = self.transmitter_sides(p);
        let mut v = 0i64;
        for (d, &on) in sides.iter().enumerate() {
            let c = if on { self.conn_type(p, d) } else { NONE };
            v |= c << (2 * d);
        }
        self.mek(p).set_n(6, v);
    }

    /// 拓扑变了（放下、拆掉、改连接方式）。
    pub fn mek_net_touch(&mut self, p: IVec3) {
        let is_tx = kind(self.get(p)).and_then(family).is_some();
        if is_tx {
            self.lv.mek_nets.dirty.insert(p);
            self.lv.tickers.insert(p);
        }
        // 旁边的管子：接口可能变了
        for d in 0..6 {
            let q = p + vec(d);
            if kind(self.get(q)).and_then(family).is_some() {
                if is_tx {
                    self.lv.mek_nets.dirty.insert(q);
                } else {
                    self.lv.mek_nets.refresh.insert(q);
                }
            }
        }
    }

    /// 一段管子没了。
    pub(crate) fn mek_removed(&mut self, p: IVec3, was: BlockId) {
        let Some(k) = kind(was) else { return };
        if family(k).is_none() {
            // 机器没了：旁边的管子重算接口
            for d in 0..6 {
                let q = p + vec(d);
                if kind(self.get(q)).and_then(family).is_some() {
                    self.lv.mek_nets.refresh.insert(q);
                }
            }
            return;
        }
        // 拆掉的那段：网先散开（各段存回自己那份），剩下的重建
        if let Some(&id) = self.lv.mek_nets.at.get(&p) {
            self.dissolve(id);
        }
        for d in 0..6 {
            let q = p + vec(d);
            if kind(self.get(q)).and_then(family).is_some() {
                self.lv.mek_nets.dirty.insert(q);
            }
        }
    }

    /// 网散开：缓冲按容量分回各段（EnergyTransmitterSaveTarget 等）。返回原来那些格子。
    fn dissolve(&mut self, id: u32) -> Vec<IVec3> {
        let Some(net) = self.lv.mek_nets.nets.remove(&id) else { return Vec::new() };
        for c in &net.cells {
            self.lv.mek_nets.at.remove(c);
        }
        self.write_shares(&net);
        net.cells
    }

    /// 把网的缓冲平分回各段（不超过各段容量）。
    fn write_shares(&mut self, net: &Net) {
        let cells: Vec<(IVec3, i64)> = net.cells.iter().filter_map(|&c| kind(self.get(c)).map(|k| (c, capacity(k)))).collect();
        let mut left = net.stored();
        let total: i64 = cells.iter().map(|c| c.1).sum::<i64>().max(1);
        for (i, &(c, cap)) in cells.iter().enumerate() {
            let share = if i + 1 == cells.len() { left.min(cap) } else { ((net.stored() as i128 * cap as i128 / total as i128) as i64).min(left).min(cap) };
            left -= share;
            match net.family {
                Family::Energy => self.mek(c).energy = share,
                Family::Fluid => {
                    let t = &mut self.tech(c).tanks;
                    t.clear();
                    if share > 0 {
                        t.push(Tank { fluid: net.fluid.0, amount: share as i32 });
                    }
                }
                Family::Item => {}
            }
        }
    }

    /// 存档前：各张网把缓冲写回各段。
    pub fn mek_net_flush(&mut self) {
        let ids: Vec<u32> = self.lv.mek_nets.nets.keys().copied().collect();
        for id in ids {
            if let Some(net) = self.lv.mek_nets.nets.get(&id).cloned() {
                self.write_shares(&net);
            }
        }
    }

    /// 这一格要拆了：它那张网先写回（拆下的管子不带东西，其余各段留着）。
    pub(crate) fn mek_net_flush_at(&mut self, _p: IVec3) {}

    /// 这一段的份额（读档后 / 散开后存的）。
    fn share(&self, c: IVec3, f: Family) -> (u16, i64) {
        match f {
            Family::Energy => (0, self.mek_ref(c).map_or(0, |m| m.energy)),
            Family::Fluid => self.tech_ref(c).and_then(|t| t.tanks.first()).map_or((0, 0), |t| (t.fluid, t.amount as i64)),
            Family::Item => (0, 0),
        }
    }

    /// 重建要重建的网。
    pub(crate) fn mek_nets_rebuild(&mut self) {
        if self.lv.mek_nets.dirty.is_empty() {
            return;
        }
        let dirty: Vec<IVec3> = self.lv.mek_nets.dirty.drain().collect();
        for &p in &dirty {
            self.transmitter_look(p);
        }
        // 先把碰到的旧网都散开
        let mut seeds: Vec<IVec3> = Vec::new();
        for p in dirty {
            if let Some(&id) = self.lv.mek_nets.at.get(&p) {
                seeds.extend(self.dissolve(id));
            }
            seeds.push(p);
        }
        let mut done: HashSet<IVec3> = HashSet::new();
        for s in seeds {
            if done.contains(&s) || self.lv.mek_nets.at.contains_key(&s) {
                continue;
            }
            let Some(k) = kind(self.get(s)) else { continue };
            let Some(f) = family(k) else { continue };
            // 连通的一片（流体：装着不同东西的不连，canHaveIncompatibleNetworks）
            let mut kind_in: (u16, i64) = self.share(s, f);
            let mut cells = vec![s];
            done.insert(s);
            let mut i = 0;
            while i < cells.len() {
                let c = cells[i];
                i += 1;
                for d in 0..6 {
                    let q = c + vec(d);
                    if done.contains(&q) || !self.transmitters_link(c, d) {
                        continue;
                    }
                    let sh = self.share(q, f);
                    if f != Family::Energy && sh.1 > 0 && kind_in.1 > 0 && sh.0 != kind_in.0 {
                        continue;
                    }
                    if kind_in.1 == 0 && sh.1 > 0 {
                        kind_in = sh;
                    }
                    done.insert(q);
                    cells.push(q);
                }
            }
            let mut net = Net { family: f, cells: Vec::new(), cap: 0, energy: 0, fluid: (0, 0), prev: 0, acc: Vec::new() };
            for &c in &cells {
                let k = kind(self.get(c)).unwrap();
                net.cap = net.cap.saturating_add(capacity(k));
                let (t, n) = self.share(c, f);
                match f {
                    Family::Energy => net.energy += n,
                    Family::Fluid if n > 0 => net.fluid = (t, net.fluid.1 + n),
                    _ => {}
                }
            }
            net.energy = net.energy.min(net.cap);
            net.fluid.1 = net.fluid.1.min(net.cap);
            for &c in &cells {
                for d in 0..6 {
                    if self.transmitter_acceptor(c, d, f) {
                        net.acc.push((c, d));
                    }
                }
            }
            net.cells = cells;
            let id = self.lv.mek_nets.next;
            self.lv.mek_nets.next += 1;
            for &c in &net.cells {
                self.lv.mek_nets.at.insert(c, id);
            }
            self.lv.mek_nets.nets.insert(id, net);
        }
    }

    /// 邻居变了：只重算这一格的接口。
    fn mek_nets_refresh(&mut self) {
        if self.lv.mek_nets.refresh.is_empty() {
            return;
        }
        let list: Vec<IVec3> = self.lv.mek_nets.refresh.drain().collect();
        for c in list {
            self.transmitter_look(c);
            let Some(&id) = self.lv.mek_nets.at.get(&c) else { continue };
            let Some(f) = self.lv.mek_nets.nets.get(&id).map(|n| n.family) else { continue };
            let fresh: Vec<(IVec3, usize)> = (0..6).filter(|&d| self.transmitter_acceptor(c, d, f)).map(|d| (c, d)).collect();
            let net = self.lv.mek_nets.nets.get_mut(&id).unwrap();
            net.acc.retain(|a| a.0 != c);
            net.acc.extend(fresh);
        }
    }

    /// 这一格的网（没建就现在建）。
    fn net_id(&mut self, p: IVec3) -> Option<u32> {
        if !self.lv.mek_nets.at.contains_key(&p) {
            self.lv.mek_nets.dirty.insert(p);
            self.mek_nets_rebuild();
        }
        self.lv.mek_nets.at.get(&p).copied()
    }

    /// 每刻：重建、各张网往外送（EnergyNetwork / FluidNetwork / ChemicalNetwork.onUpdate）。
    pub(crate) fn tick_mek_nets(&mut self) {
        self.mek_nets_rebuild();
        self.mek_nets_refresh();
        let ids: Vec<u32> = self.lv.mek_nets.nets.keys().copied().collect();
        for id in ids {
            let Some(net) = self.lv.mek_nets.nets.get(&id) else { continue };
            if net.stored() <= 0 || net.acc.is_empty() {
                if let Some(n) = self.lv.mek_nets.nets.get_mut(&id) {
                    n.prev = 0;
                }
                continue;
            }
            let (f, acc, amount, fl) = (net.family, net.acc.clone(), net.stored(), net.fluid.0);
            // 每个接口要多少
            let mut want: Vec<((IVec3, usize), i64)> = Vec::new();
            for &(c, d) in &acc {
                if !super::net::sends_to(self.conn_type(c, d)) {
                    continue;
                }
                let n = self.net_push(f, c, d, amount, fl, false);
                if n > 0 {
                    want.push(((c, d), n));
                }
            }
            let sent = split_evenly(amount, &mut want, |e, (c, d), n| e.net_push(f, c, d, n, fl, true), self);
            if let Some(n) = self.lv.mek_nets.nets.get_mut(&id) {
                n.prev = sent;
                match f {
                    Family::Energy => n.energy -= sent,
                    Family::Fluid => {
                        n.fluid.1 -= sent;
                        if n.fluid.1 <= 0 {
                            n.fluid = (0, 0);
                        }
                    }
                    Family::Item => {}
                }
            }
        }
    }

    /// 网往一台机器送：返回送出去多少。
    fn net_push(&mut self, f: Family, c: IVec3, d: usize, amount: i64, fluid: u16, exec: bool) -> i64 {
        match f {
            Family::Energy => self.mek_push_energy(c, d, amount, exec),
            Family::Fluid => {
                let q = c + vec(d);
                self.fluid_fill(q, world::blocks::opposite(d), Fs::new(fluid, amount.min(i32::MAX as i64) as i32), exec) as i64
            }
            Family::Item => 0,
        }
    }

    // ---------------- 一段管子 ----------------

    /// 管子走一刻：只拉的面从机器里拉（pullFromAcceptors）。没有要拉的面就不用走。
    pub(crate) fn transmitter_tick(&mut self, p: IVec3, _id: BlockId, k: Kind) -> bool {
        let Some(f) = family(k) else { return false };
        if f == Family::Item {
            return self.tp_tick(p, k);
        }
        if !self.lv.mek_nets.at.contains_key(&p) {
            self.lv.mek_nets.dirty.insert(p);
        }
        let pulls: Vec<usize> = (0..6).filter(|&d| self.conn_type(p, d) == PULL).collect();
        if pulls.is_empty() {
            return false;
        }
        let Some(id) = self.net_id(p) else { return true };
        let t = tier(k).i().min(3);
        for d in pulls {
            if !self.transmitter_acceptor(p, d, f) {
                continue;
            }
            let Some(net) = self.lv.mek_nets.nets.get(&id) else { break };
            let need = net.cap - net.stored();
            let q = p + vec(d);
            let back = world::blocks::opposite(d);
            match f {
                Family::Energy => {
                    let avail = need.min(CABLE[t]);
                    if avail <= 0 {
                        continue;
                    }
                    let got = if kind(self.get(q)).is_some() {
                        self.mek_extract_energy(q, back, avail, true)
                    } else {
                        let fe = super::j_to_fe(avail).min(i32::MAX as i64) as i32;
                        super::fe_to_j(self.fe_extract(q, back, fe, false) as i64)
                    };
                    self.lv.mek_nets.nets.get_mut(&id).unwrap().energy += got;
                }
                Family::Fluid => {
                    let avail = need.min(PIPE[t].1 as i64) as i32;
                    if avail <= 0 {
                        continue;
                    }
                    let have = net.fluid;
                    let sim = self.fluid_drain(q, back, avail, false);
                    if sim.is_empty() || (have.1 > 0 && sim.fluid != have.0) {
                        continue;
                    }
                    let got = self.fluid_drain(q, back, sim.amount, true);
                    let n = self.lv.mek_nets.nets.get_mut(&id).unwrap();
                    n.fluid = (got.fluid, n.fluid.1 + got.amount as i64);
                }
                Family::Item => {}
            }
        }
        true
    }

    /// 线缆这一面收不收电、出不出电（能接受：普通 / 只拉；能送：普通 / 只推）。
    pub(crate) fn cable_energy_side(&self, p: IVec3, side: usize) -> Option<(bool, bool)> {
        let c = self.conn_type(p, side);
        (c != NONE).then_some((accepts(c), sends_to(c)))
    }

    pub(crate) fn pipe_fluid_side(&self, p: IVec3, side: usize) -> Option<(bool, bool)> {
        let c = self.conn_type(p, side);
        (c != NONE).then_some((accepts(c), sends_to(c)))
    }

    /// 机器往线缆里送电：进网的缓冲。返回没收下的。
    pub(crate) fn cable_insert_energy(&mut self, p: IVec3, side: usize, amount: i64, exec: bool) -> i64 {
        if !accepts(self.conn_type(p, side)) {
            return amount;
        }
        let Some(id) = self.net_id(p) else { return amount };
        let net = self.lv.mek_nets.nets.get_mut(&id).unwrap();
        let n = amount.min(net.cap - net.energy).max(0);
        if exec {
            net.energy += n;
        }
        amount - n
    }

    pub(crate) fn mek_pipe_fill(&mut self, p: IVec3, side: usize, f: Fs, exec: bool) -> i32 {
        if !accepts(self.conn_type(p, side)) || f.is_empty() {
            return 0;
        }
        let Some(id) = self.net_id(p) else { return 0 };
        let net = self.lv.mek_nets.nets.get_mut(&id).unwrap();
        if net.fluid.1 > 0 && net.fluid.0 != f.fluid {
            return 0;
        }
        let n = (f.amount as i64).min(net.cap - net.fluid.1).max(0);
        if exec && n > 0 {
            net.fluid = (f.fluid, net.fluid.1 + n);
        }
        n as i32
    }

    /// 网里装着多少（客户端画管子里的东西、网络读取器）。
    pub fn transmitter_contents(&self, p: IVec3) -> Option<(Family, u16, i64, i64, i64)> {
        let net = self.lv.mek_nets.of(p)?;
        let id = match net.family {
            Family::Fluid => net.fluid.0,
            _ => 0,
        };
        Some((net.family, id, net.stored(), net.cap, net.prev))
    }
}

pub fn accepts(c: i64) -> bool {
    c == NORMAL || c == PULL
}

pub fn sends_to(c: i64) -> bool {
    c == NORMAL || c == PUSH
}

/// EmitUtils.sendToAcceptors：amount 平分给各个目标；要得比平分少的先给满，剩下的再分。返回一共送出去多少。
pub fn split_evenly<T: Copy, E>(amount: i64, want: &mut Vec<(T, i64)>, mut give: impl FnMut(&mut E, T, i64) -> i64, e: &mut E) -> i64 {
    let mut left = amount;
    let mut sent = 0;
    while left > 0 && !want.is_empty() {
        let share = left / want.len() as i64;
        let small: Vec<usize> = (0..want.len()).filter(|&i| want[i].1 <= share).collect();
        if !small.is_empty() {
            for &i in small.iter().rev() {
                let (t, n) = want.remove(i);
                let got = give(e, t, n);
                left -= got;
                sent += got;
            }
            continue;
        }
        let rem = left % want.len() as i64;
        for (i, &(t, _)) in want.iter().enumerate() {
            let g = share + if (i as i64) < rem { 1 } else { 0 };
            if g <= 0 {
                continue;
            }
            let got = give(e, t, g);
            sent += got;
        }
        break;
    }
    sent
}
