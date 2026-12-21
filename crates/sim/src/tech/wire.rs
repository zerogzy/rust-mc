//! 沉浸工程的电线：电线种类（IEWireTypes + IEServerConfig.Wires）、悬链线（Connection.makeCatenaryData / CatenaryTracer）、
//! 全局电线网（GlobalWireNetwork + LocalWireNetwork），电能怎么在网里走（EnergyTransferHandler）。
//!
//! 和原版的差别（只是写法）：原版每个连通的小网各自一个对象，连接器方块实体登记进去；这里整个世界一张表，
//! 连接点 → 它上面的连接；小网（连通块）按需算，网一变就作废重算。路径（Dijkstra）按小网缓存，规则和原版一样。

use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::collections::{BinaryHeap, HashMap};

/// 电线种类，顺序 = IEWireTypes.IEWireType 的 ordinal（渲染粗细按它取）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Wire {
    Copper,
    Electrum,
    Steel,
    Rope,
    Cable,
    Redstone,
    CopperIns,
    ElectrumIns,
    /// 方块内部的连接（变压器两头、合上的断路开关）：不画、不掉、不损耗。
    Internal,
}

pub const LV: &str = "LV";
pub const MV: &str = "MV";
pub const HV: &str = "HV";

impl Wire {
    pub const ALL: [Wire; 8] = [Wire::Copper, Wire::Electrum, Wire::Steel, Wire::Rope, Wire::Cable, Wire::Redstone, Wire::CopperIns, Wire::ElectrumIns];

    /// getCategory。
    pub fn category(self) -> &'static str {
        match self {
            Wire::Copper | Wire::CopperIns => LV,
            Wire::Electrum | Wire::ElectrumIns => MV,
            Wire::Steel => HV,
            Wire::Rope | Wire::Cable => "STRUCTURE",
            Wire::Redstone => "REDSTONE",
            Wire::Internal => "INTERNAL",
        }
    }

    /// IEClientConfig.wireColors 的默认值。
    pub fn color(self) -> u32 {
        match self {
            Wire::Copper => 11758655,
            Wire::Electrum => 15573061,
            Wire::Steel | Wire::Cable => 7303023,
            Wire::Rope => 9862765,
            Wire::Redstone => 16723759,
            Wire::CopperIns => 16445918,
            Wire::ElectrumIns => 10323322,
            Wire::Internal => 0,
        }
    }

    /// IEServerConfig.Wires 的 maxLength 默认值。
    pub fn max_length(self) -> i32 {
        match self {
            Wire::Copper | Wire::Electrum | Wire::CopperIns | Wire::ElectrumIns => 16,
            Wire::Steel | Wire::Rope | Wire::Cable | Wire::Redstone => 32,
            Wire::Internal => 0,
        }
    }

    pub fn slack(self) -> f64 {
        if self == Wire::Internal { 1.001 } else { 1.005 }
    }

    /// IEWireTypes.renderDiameter[ordinal % 6]。
    pub fn diameter(self) -> f64 {
        const D: [f64; 6] = [0.03125, 0.03125, 0.0625, 0.0625, 0.0625, 0.03125];
        if self == Wire::Internal { 0.0 } else { D[self as usize % 6] }
    }

    /// 线圈物品。
    pub fn coil(self) -> Option<&'static str> {
        Some(match self {
            Wire::Copper => "wirecoil_copper",
            Wire::Electrum => "wirecoil_electrum",
            Wire::Steel => "wirecoil_steel",
            Wire::Rope => "wirecoil_structure_rope",
            Wire::Cable => "wirecoil_structure_steel",
            Wire::Redstone => "wirecoil_redstone",
            Wire::CopperIns => "wirecoil_copper_ins",
            Wire::ElectrumIns => "wirecoil_electrum_ins",
            Wire::Internal => return None,
        })
    }

    pub fn of_coil(item: &str) -> Option<Wire> {
        Wire::ALL.into_iter().find(|w| w.coil() == Some(item))
    }

    /// 能导电（EnergyWire）：铜、琥珀金、钢和两种绝缘线。
    pub fn energy(self) -> bool {
        matches!(self, Wire::Copper | Wire::Electrum | Wire::Steel | Wire::CopperIns | Wire::ElectrumIns)
    }

    /// 能量线的基础种类（绝缘线按没绝缘的算）。
    fn base(self) -> Wire {
        match self {
            Wire::CopperIns => Wire::Copper,
            Wire::ElectrumIns => Wire::Electrum,
            w => w,
        }
    }

    /// IShockingWire.getDamageRadius：只有裸的铜、琥珀金、钢线电人。
    pub fn damage_radius(self) -> f64 {
        match self {
            Wire::Copper => 0.05,
            Wire::Electrum => 0.1,
            Wire::Steel => 0.3,
            _ => 0.0,
        }
    }

    /// ShockingWire.getDamageAmount：系数 × 电 / 线的额定 × 8。
    pub fn damage(self, energy: i32) -> f32 {
        let f = match self {
            Wire::Copper => 2.0,
            Wire::Electrum => 5.0,
            _ => 15.0,
        };
        f * energy as f32 / self.transfer_rate() as f32 * 8.0
    }

    /// getTransferRate：钢线不限。
    pub fn transfer_rate(self) -> i32 {
        match self.base() {
            Wire::Copper => 2048,
            Wire::Electrum => 8192,
            Wire::Steel => i32::MAX,
            _ => 0,
        }
    }

    /// EnergyWireConfig.lossRatio。
    fn loss_ratio(self) -> f64 {
        match self.base() {
            Wire::Copper => 0.0125,
            Wire::Electrum => 0.003,
            Wire::Steel => 8.0e-4,
            _ => 0.0,
        }
    }

    /// 连接器的进出速度（wireConnectorInput = transferRate / 8；钢线不限）。
    pub fn connector_rate(self) -> i32 {
        match self.base() {
            Wire::Steel => i32::MAX,
            w => w.transfer_rate() / 8,
        }
    }

    /// 带电的线碰到人有多远会电（ShockingWire.getDamageRadius）。
    pub fn shock_radius(self) -> f64 {
        match self {
            Wire::Copper => 0.05,
            Wire::Electrum => 0.1,
            Wire::Steel => 0.3,
            _ => 0.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Wire::Copper => "COPPER",
            Wire::Electrum => "ELECTRUM",
            Wire::Steel => "STEEL",
            Wire::Rope => "STRUCTURE_ROPE",
            Wire::Cable => "STRUCTURE_STEEL",
            Wire::Redstone => "REDSTONE",
            Wire::CopperIns => "COPPER_INS",
            Wire::ElectrumIns => "ELECTRUM_INS",
            Wire::Internal => "INTERNAL",
        }
    }
}

/// 连接点：哪个方块的第几个接头（ConnectionPoint）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cp {
    pub pos: IVec3,
    pub idx: u8,
}

impl Cp {
    pub fn new(pos: IVec3, idx: u8) -> Self {
        Cp { pos, idx }
    }
    /// ConnectionPoint.compareTo：BlockPos（Vec3i.compareTo：y、z、x）再比序号。
    fn key(&self) -> (i32, i32, i32, u8) {
        (self.pos.y, self.pos.z, self.pos.x, self.idx)
    }
}

/// 悬链线（Connection.CatenaryData）：从 a 头出发的相对坐标。
#[derive(Clone, Copy, Debug)]
pub struct Catenary {
    pub vertical: bool,
    pub off_x: f64,
    pub off_y: f64,
    pub scale: f64,
    pub delta: DVec3,
    pub hor: f64,
    pub start: DVec3,
}

impl Catenary {
    /// Connection.makeCatenaryData。
    pub fn new(a: DVec3, b: DVec3, slack: f64) -> Catenary {
        let delta = b - a;
        let hor = (delta.x * delta.x + delta.z * delta.z).sqrt();
        if delta.x.abs() < 0.05 && delta.z.abs() < 0.05 {
            return Catenary { vertical: true, off_x: 0.0, off_y: 0.0, scale: 1.0, delta, hor: 0.0, start: a };
        }
        let wire = delta.length() * slack;
        let goal = (wire * wire - delta.y * delta.y).sqrt() / hor;
        let (mut lower, mut upper) = (0.0f64, 1.0f64);
        while upper.sinh() / upper < goal {
            lower = upper;
            upper *= 2.0;
        }
        for _ in 0..20 {
            let mid = (lower + upper) / 2.0;
            let v = mid.sinh() / mid;
            if v < goal {
                lower = mid;
            } else if v > goal {
                upper = mid;
            } else {
                lower = mid;
                upper = mid;
                break;
            }
        }
        let l = (lower + upper) / 2.0;
        let scale = hor / (2.0 * l);
        let off_x = (hor - scale * ((wire + delta.y) / (wire - delta.y)).ln()) * 0.5;
        let off_y = (delta.y - wire * l.cosh() / l.sinh()) * 0.5;
        Catenary { vertical: false, off_x, off_y, scale, delta, hor, start: a }
    }

    /// getPoint：沿线 0..1 的位置。
    pub fn point(&self, t: f64) -> DVec3 {
        if t == 1.0 {
            return self.start + self.delta;
        }
        let y = if self.vertical { self.delta.y * t } else { self.scale * ((self.hor * t - self.off_x) / self.scale).cosh() + self.off_y };
        self.start + DVec3::new(self.delta.x * t, y, self.delta.z * t)
    }

    /// getRenderPoint：分 16 段。
    pub fn render_point(&self, i: usize) -> DVec3 {
        self.point(i as f64 / 16.0)
    }

    /// CatenaryTracer.calculateIntegerIntersections：线和整数格子面相交的位置（0..1，排好、去掉挨得太近的）。
    pub fn crossings(&self) -> Vec<f64> {
        let mut v = vec![0.0, 1.0];
        let start = self.start;
        let end = start + self.delta;
        let across = DVec3::new(self.delta.x, 0.0, self.delta.z);
        let hor = across.length();
        for dim in [0usize, 2] {
            let (s, e, a) = (start[dim], end[dim], across[dim]);
            let lo = s.min(e).ceil() as i32;
            let hi = s.max(e).floor() as i32;
            for i in lo..=hi {
                v.push((i as f64 - s) / a);
            }
        }
        if self.vertical {
            let (min, max) = (start.y.min(end.y), start.y.max(end.y));
            let mut y = min.ceil();
            while y <= max.floor() {
                v.push((y - min) / (max - min));
                y += 1.0;
            }
        } else {
            let pos = self.off_x <= self.hor;
            let neg = self.off_x >= 0.0;
            let min = if pos && neg { self.scale + self.off_y + start.y } else { start.y.min(end.y) };
            for (exists, sign, max) in [(pos, 1.0, end.y), (neg, -1.0, start.y)] {
                if !exists {
                    continue;
                }
                let mut y = min.ceil();
                while y <= max.floor() {
                    let arg = (y - start.y - self.off_y) / self.scale;
                    let acosh = (arg + sign * (arg * arg - 1.0).sqrt()).ln();
                    let rel = (acosh * self.scale + self.off_x) / hor;
                    if (0.0..=1.0).contains(&rel) {
                        v.push(rel);
                    }
                    y += 1.0;
                }
            }
        }
        v.retain(|x| x.is_finite());
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut out: Vec<f64> = Vec::with_capacity(v.len());
        for x in v {
            if out.last().is_some_and(|&l| x > 0.0 && x - l < 1.0e-5) {
                continue;
            }
            out.push(x);
        }
        out
    }

    /// CatenaryTracer.forEachSegment 里“在格子里”的那些段：(格子（相对 a 头所在方块）, 段起点, 段终点)，起止点是相对格子的坐标。
    pub fn segments(&self) -> Vec<(IVec3, DVec3, DVec3)> {
        let xs = self.crossings();
        let mut out = Vec::new();
        let mut last = self.point(xs[0]);
        for &t in &xs[1..] {
            let next = self.point(t);
            let mut cells: Vec<IVec3> = Vec::new();
            for p in [last, next] {
                let e = 1.0e-5;
                for x in (p.x - e).floor() as i32..(p.x + e).ceil() as i32 {
                    for y in (p.y - e).floor() as i32..(p.y + e).ceil() as i32 {
                        for z in (p.z - e).floor() as i32..(p.z + e).ceil() as i32 {
                            let c = IVec3::new(x, y, z);
                            if !cells.contains(&c) {
                                cells.push(c);
                            }
                        }
                    }
                }
            }
            for c in cells {
                let o = c.as_dvec3();
                out.push((c, last - o, next - o));
            }
            last = next;
        }
        out
    }
}

/// 一根线（Connection）。a 头 = 两个连接点里“大”的那个（原版构造时排好）。
#[derive(Clone, Debug, PartialEq)]
pub struct Conn {
    pub a: Cp,
    pub b: Cp,
    pub wire: Wire,
    /// 两头在各自方块里的位置（getConnectionOffset）。
    pub off_a: DVec3,
    pub off_b: DVec3,
}

impl Conn {
    pub fn new(wire: Wire, x: Cp, y: Cp, off_x: DVec3, off_y: DVec3) -> Conn {
        if x.key() < y.key() { Conn { a: y, b: x, wire, off_a: off_y, off_b: off_x } } else { Conn { a: x, b: y, wire, off_a: off_x, off_b: off_y } }
    }

    pub fn internal(pos: IVec3, i: u8, j: u8) -> Conn {
        Conn::new(Wire::Internal, Cp::new(pos, i), Cp::new(pos, j), DVec3::ZERO, DVec3::ZERO)
    }

    pub fn other(&self, cp: Cp) -> Cp {
        if cp == self.a { self.b } else { self.a }
    }

    pub fn internal_kind(&self) -> bool {
        self.wire == Wire::Internal
    }

    /// 两个方块中心距离（Connection.length）。
    pub fn length(&self) -> f64 {
        (self.a.pos - self.b.pos).as_dvec3().length()
    }

    /// getCatenaryData：坐标相对 a 头所在方块。
    pub fn catenary(&self) -> Catenary {
        Catenary::new(self.off_a, (self.b.pos - self.a.pos).as_dvec3() + self.off_b, self.wire.slack())
    }

    /// EnergyTransferHandler.getBasicLoss。
    pub fn basic_loss(&self) -> f64 {
        if self.internal_kind() {
            return 0.0;
        }
        if !self.wire.energy() {
            return f64::INFINITY;
        }
        if self.wire.base() == Wire::Steel { 0.0 } else { self.wire.loss_ratio() * self.length() / self.wire.max_length() as f64 }
    }
}

/// 存档里的一根线。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedConn {
    pub a: [i32; 3],
    pub ai: u8,
    pub b: [i32; 3],
    pub bi: u8,
    pub wire: Wire,
    pub off_a: [f64; 3],
    pub off_b: [f64; 3],
}

/// 一条从电源到用电处的路（EnergyTransferHandler.Path / SinkPath）。
#[derive(Clone, Debug)]
pub(crate) struct SinkPath {
    pub sink: Cp,
    pub conns: Vec<u32>,
    pub loss: f64,
    /// 走到第 i 根线还剩多少（availableFactors）。
    pub factors: Vec<f64>,
    /// 路上限流的线（变压器两头的）。
    pub limiting: Vec<u32>,
    pub planned: f64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    /// 电源 → 到各用电处的路。
    pub sources: Vec<(Cp, Vec<SinkPath>)>,
    /// 限流：线 → (上限, 这一刻还剩)。
    pub limits: HashMap<u32, (f64, f64)>,
    /// 网里所有既是电源又是用电处的连接点（onEnergyTransferTickStart / Complete 要叫的）。
    pub phase: Vec<Cp>,
}

/// 整个世界的电线。
#[derive(Clone, Debug, Default)]
pub struct Net {
    conns: Vec<Option<Conn>>,
    free: Vec<u32>,
    at: HashMap<Cp, Vec<u32>>,
    /// 每改一次加一（小网、路径、渲染缓存跟着作废）。
    pub version: u64,
    /// 连接点 → 小网编号（version 对上才有效）。
    comp: HashMap<Cp, u32>,
    /// 小网编号 → 里面的连接点（和 comp 一起重建）。
    groups: Vec<Vec<Cp>>,
    comp_version: u64,
    /// 小网编号 → 传电计划。
    pub(crate) plans: HashMap<u32, Plan>,
    plans_version: u64,
    /// 上一刻每根线走了多少电（transferredLastTick）；这一刻正在记的。
    pub last: HashMap<u32, f64>,
    pub(crate) next: HashMap<u32, f64>,
    /// 线穿过的格子 → 线（WireCollisionData）。
    cells: HashMap<IVec3, Vec<u32>>,
}

impl Net {
    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    /// 接线的方块变了：传电计划作废。
    pub fn touch(&mut self) {
        self.version += 1;
    }

    pub fn get(&self, id: u32) -> Option<&Conn> {
        self.conns.get(id as usize)?.as_ref()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &Conn)> {
        self.conns.iter().enumerate().filter_map(|(i, c)| c.as_ref().map(|c| (i as u32, c)))
    }

    pub fn at(&self, cp: Cp) -> &[u32] {
        self.at.get(&cp).map_or(&[], |v| v.as_slice())
    }

    /// 这个连接点有没有真正的线（不算内部连接）。
    pub fn wired(&self, cp: Cp) -> bool {
        self.at(cp).iter().any(|&i| self.get(i).is_some_and(|c| !c.internal_kind()))
    }

    /// 某个方块上的所有线（不管第几个接头）。
    pub fn at_block(&self, pos: IVec3) -> Vec<u32> {
        (0..4u8).flat_map(|i| self.at(Cp::new(pos, i)).to_vec()).collect()
    }

    pub fn find(&self, c: &Conn) -> Option<u32> {
        self.at(c.a).iter().copied().find(|&i| self.get(i).is_some_and(|x| x.a == c.a && x.b == c.b && x.wire == c.wire))
    }

    pub fn add(&mut self, c: Conn) -> u32 {
        if let Some(i) = self.find(&c) {
            return i;
        }
        let id = match self.free.pop() {
            Some(i) => i,
            None => {
                self.conns.push(None);
                self.conns.len() as u32 - 1
            }
        };
        self.at.entry(c.a).or_default().push(id);
        self.at.entry(c.b).or_default().push(id);
        if !c.internal_kind() {
            for (cell, ..) in c.catenary().segments() {
                self.cells.entry(c.a.pos + cell).or_default().push(id);
            }
        }
        self.conns[id as usize] = Some(c);
        self.version += 1;
        id
    }

    pub fn remove(&mut self, id: u32) -> Option<Conn> {
        let c = self.conns.get_mut(id as usize)?.take()?;
        for cp in [c.a, c.b] {
            if let Some(v) = self.at.get_mut(&cp) {
                v.retain(|&x| x != id);
                if v.is_empty() {
                    self.at.remove(&cp);
                }
            }
        }
        self.cells.retain(|_, v| {
            v.retain(|&x| x != id);
            !v.is_empty()
        });
        self.free.push(id);
        self.last.remove(&id);
        self.next.remove(&id);
        self.version += 1;
        Some(c)
    }

    /// 穿过这一格的线。
    /// 盒子碰到的格子里有没有线（电人之前先便宜地看一眼）。
    pub fn touches(&self, b: &crate::collide::Aabb) -> bool {
        if self.cells.is_empty() {
            return false;
        }
        let b = b.deflate(1.0e-5);
        let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
        (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| self.cells.contains_key(&IVec3::new(x, y, z)))))
    }

    pub fn through(&self, cell: IVec3) -> &[u32] {
        self.cells.get(&cell).map_or(&[], |v| v.as_slice())
    }

    /// 小网编号（LocalWireNetwork）。
    pub fn component(&mut self, cp: Cp) -> Option<u32> {
        if self.comp_version != self.version {
            self.rebuild_components();
        }
        self.comp.get(&cp).copied()
    }

    fn rebuild_components(&mut self) {
        self.comp.clear();
        self.groups.clear();
        let mut cps: Vec<Cp> = self.at.keys().copied().collect();
        cps.sort_by_key(|c| c.key());
        for start in cps {
            if self.comp.contains_key(&start) {
                continue;
            }
            let next = self.groups.len() as u32;
            let mut group = vec![start];
            let mut stack = vec![start];
            self.comp.insert(start, next);
            while let Some(cp) = stack.pop() {
                for &i in self.at(cp).to_vec().iter() {
                    let Some(c) = self.get(i) else { continue };
                    let o = c.other(cp);
                    if !self.comp.contains_key(&o) {
                        self.comp.insert(o, next);
                        group.push(o);
                        stack.push(o);
                    }
                }
            }
            group.sort_by_key(|c| c.key());
            self.groups.push(group);
        }
        self.comp_version = self.version;
    }

    /// 网里所有连接点，按小网分组。
    pub fn components(&mut self) -> Vec<Vec<Cp>> {
        if self.comp_version != self.version {
            self.rebuild_components();
        }
        self.groups.clone()
    }

    /// 和 cp 同一个小网的所有连接点（没接线的就它自己：原版每个接线器都有自己的小网）。
    pub fn members(&mut self, cp: Cp) -> Vec<Cp> {
        match self.component(cp) {
            Some(n) => self.groups[n as usize].clone(),
            None => vec![cp],
        }
    }

    /// runDijkstraWithSource：从一个电源出发到各处损耗最小的路。`sink(cp)` = 那里是不是用电处（只影响 isPathToSink，不影响路）。
    pub(crate) fn dijkstra(&self, source: Cp) -> HashMap<Cp, (Vec<u32>, f64)> {
        #[derive(PartialEq)]
        struct E(f64, u64, Cp);
        impl Eq for E {}
        impl Ord for E {
            fn cmp(&self, o: &Self) -> std::cmp::Ordering {
                o.0.partial_cmp(&self.0).unwrap_or(std::cmp::Ordering::Equal).then(o.1.cmp(&self.1))
            }
        }
        impl PartialOrd for E {
            fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(o))
            }
        }
        let mut best: HashMap<Cp, (Vec<u32>, f64)> = HashMap::new();
        let mut done: HashMap<Cp, bool> = HashMap::new();
        let mut heap = BinaryHeap::new();
        let mut seq = 0u64;
        best.insert(source, (Vec::new(), 0.0));
        heap.push(E(0.0, seq, source));
        while let Some(E(loss, _, cp)) = heap.pop() {
            if done.contains_key(&cp) || best.get(&cp).is_some_and(|b| b.1 < loss) {
                continue;
            }
            done.insert(cp, true);
            if loss >= 1.0 {
                break;
            }
            let path = best[&cp].0.clone();
            for &i in self.at(cp) {
                let Some(c) = self.get(i) else { continue };
                let o = c.other(cp);
                let nl = loss + (1.0 - loss) * c.basic_loss();
                if best.get(&o).is_none_or(|b| nl < b.1) && !done.contains_key(&o) {
                    let mut p = path.clone();
                    p.push(i);
                    best.insert(o, (p, nl));
                    seq += 1;
                    heap.push(E(nl, seq, o));
                }
            }
        }
        best.retain(|cp, _| done.contains_key(cp));
        best
    }

    pub fn save(&self) -> Vec<SavedConn> {
        self.iter()
            .map(|(_, c)| SavedConn {
                a: c.a.pos.to_array(),
                ai: c.a.idx,
                b: c.b.pos.to_array(),
                bi: c.b.idx,
                wire: c.wire,
                off_a: c.off_a.to_array(),
                off_b: c.off_b.to_array(),
            })
            .collect()
    }

    pub fn load(list: &[SavedConn]) -> Net {
        let mut n = Net::default();
        for s in list {
            n.add(Conn {
                a: Cp::new(IVec3::from(s.a), s.ai),
                b: Cp::new(IVec3::from(s.b), s.bi),
                wire: s.wire,
                off_a: DVec3::from(s.off_a),
                off_b: DVec3::from(s.off_b),
            });
        }
        n
    }

    /// 计划要不要重做（网变了）。
    pub(crate) fn plans_stale(&self) -> bool {
        self.plans_version != self.version
    }

    pub(crate) fn set_plans(&mut self, plans: HashMap<u32, Plan>) {
        self.plans = plans;
        self.plans_version = self.version;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catenary_ends_and_sags() {
        let c = Catenary::new(DVec3::new(0.5, 0.5, 0.5), DVec3::new(10.5, 0.5, 0.5), 1.005);
        assert!((c.point(0.0) - DVec3::new(0.5, 0.5, 0.5)).length() < 1e-6);
        assert!((c.point(1.0) - DVec3::new(10.5, 0.5, 0.5)).length() < 1e-6);
        assert!(c.point(0.5).y < 0.5 - 0.1, "{}", c.point(0.5).y);
        // 中间最低：对称
        assert!((c.point(0.25).y - c.point(0.75).y).abs() < 1e-6);
        assert!(c.segments().iter().any(|s| s.0 == IVec3::new(5, 0, 0)));
    }

    #[test]
    fn losses_and_paths() {
        let mut n = Net::default();
        let p = |x| Cp::new(IVec3::new(x, 0, 0), 0);
        n.add(Conn::new(Wire::Copper, p(0), p(16), DVec3::splat(0.5), DVec3::splat(0.5)));
        n.add(Conn::new(Wire::Copper, p(16), p(32), DVec3::splat(0.5), DVec3::splat(0.5)));
        let d = n.dijkstra(p(0));
        // 16 格铜线损 1.25%，两段 1 - 0.9875²
        assert!((d[&p(32)].1 - (1.0 - 0.9875f64 * 0.9875)).abs() < 1e-9);
        assert_eq!(n.components().len(), 1);
        let id = n.at(p(16))[0];
        n.remove(id);
        // 断开后 0 和 32 不再同网
        assert_ne!(n.component(p(0)), n.component(p(32)));
    }
}
