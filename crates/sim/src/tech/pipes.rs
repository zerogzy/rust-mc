//! 液体管道、泵、阀门、放液器（FluidPipeBlockEntity / FluidPumpBlockEntity / PipeValveBlockEntity / FluidPlacerBlockEntity）。
//!
//! 管道：tech.v0 = 连着的面（按位，咱们的方向编号），v1 = 染色 + 1，v2 = 关掉的面（按位，sideConfig 取反），v3 = 盖着的脚手架（物品编号）。
//! 方块属性存六面的样子（none / plain / flange）和有没有盖：碰撞箱、客户端拼模型都看这个。
//! 管网（getConnectedFluidHandlers）：从一根管子沿着开着的面走遍相连的管子（最多 1024 根），收集碰到的液体接口；存在 lv.pipe_nets，管道一变就清空。
//! 一次能送多少：带压力（泵加压过、或者出口是阀门 / 有电的泵）1000，否则 50。
//!
//! 泵：两格高，下面那格是主方块（4000mB 罐、8000FE），上面那格收电。有红石信号才干活（螺丝刀反过来）。
//! 各面 in / out / none（顶面不能改，潜行锤顶面切换要不要填圆石）；进的面有接口就抽，没有就从世界里抽无限水；
//! 每 40 刻从找好的岩浆源里抽一格（250FE），换成圆石。往出的面灌，灌进管道时花 5FE 加压。
//! 阀门：只有前后两面，从后面灌的转给前面那格；从前面抽的从后面那格抽；有红石信号关上。
//! 放液器：4000mB，进的面（默认顶面）能灌；每 16 刻往旁边最低一层的空位放一格（只有水、岩浆有方块），每 512 刻重新找。

use super::fluid::{Fs, Tank};
use super::{Tk, tk};
use crate::item::Stack;
use crate::place::{Edits, HORIZONTAL, UP, vec, with, withb};
use crate::uses::Hand;
use glam::{DVec3, IVec3};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::Arc;
use world::blocks::{DIR_NAMES, flag, opposite, reg};
use world::{AIR, BlockId};

pub const PUMP_TANK: i32 = 4000;
pub const PUMP_ENERGY: i64 = 8000;
/// pump_consumption：从世界里抽一格。
pub const PUMP_USE: i64 = 250;
/// pump_consumption_accelerate：加压一次。
pub const PUMP_ACCEL: i64 = 5;
pub const PLACER_TANK: i32 = 4000;
pub const STYLES: [&str; 3] = ["none", "plain", "flange"];

/// 管网的一个出口：哪一格、从它的哪一面灌。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Out {
    pub pos: IVec3,
    pub side: usize,
}

/// 泵找岩浆、放液器找空位的进度。
#[derive(Default)]
pub struct Search {
    open: VecDeque<IVec3>,
    closed: Vec<IVec3>,
    checked: HashSet<IVec3>,
    checking: bool,
    lava: Option<bool>,
    layers: BTreeMap<i32, VecDeque<IVec3>>,
    temp: VecDeque<IVec3>,
}

thread_local! {
    /// 阀门正在转手的（SidedFluidHandler.inUse），免得绕圈。
    static VALVE_BUSY: RefCell<HashSet<IVec3>> = RefCell::new(HashSet::new());
}

/// IFluidPipe：管道、泵、阀门、流体分拣器。
pub fn is_fluid_pipe(id: BlockId) -> bool {
    matches!(tk(id), Tk::Pipe | Tk::Pump | Tk::Valve | Tk::FluidSorter)
}

/// HashCommon.mix
fn mix(x: u64) -> u64 {
    let h = x.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let h = h ^ (h >> 32);
    h ^ (h >> 16)
}

/// 这面的设置（0 = 不通，1 = 进，2 = 出）。
fn cfg(id: BlockId, d: usize) -> u8 {
    super::fe::side_config(id, d)
}

impl Edits<'_> {
    fn pv(&self, p: IVec3) -> [i32; 8] {
        self.tech_ref(p).map_or([0; 8], |t| t.v)
    }

    /// sideConfig.getBoolean：这面开着。
    pub(crate) fn pipe_open(&self, p: IVec3, d: usize) -> bool {
        self.pv(p)[2] >> d & 1 == 0
    }

    pub fn pipe_conns(&self, p: IVec3) -> u8 {
        (self.pv(p)[0] & 63) as u8
    }

    fn pipe_dye(&self, p: IVec3) -> i32 {
        self.pv(p)[1]
    }

    fn tank0(&mut self, p: IVec3) -> &mut Tank {
        let t = self.tech(p);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
        &mut t.tanks[0]
    }

    // ---------------- 管网 ----------------

    /// getConnectedFluidHandlers
    fn pipe_outputs(&mut self, node: IVec3) -> Arc<Vec<Out>> {
        if let Some(v) = self.lv.pipe_nets.get(&node) {
            return v.clone();
        }
        let mut open = VecDeque::from([node]);
        let mut closed = HashSet::new();
        let mut outs = Vec::new();
        while closed.len() < 1024 {
            let Some(next) = open.pop_front() else { break };
            if closed.contains(&next) || tk(self.get(next)) != Tk::Pipe {
                continue;
            }
            closed.insert(next);
            for fd in 0..6 {
                if !self.pipe_open(next, fd) {
                    continue;
                }
                let q = next + vec(fd);
                if tk(self.get(q)) == Tk::Pipe {
                    open.push_back(q);
                } else if self.fluid_cap(q, opposite(fd)) {
                    let o = Out { pos: q, side: opposite(fd) };
                    if !outs.contains(&o) {
                        outs.push(o);
                    }
                }
            }
        }
        let v = Arc::new(outs);
        self.lv.pipe_nets.insert(node, v.clone());
        v
    }

    /// IFluidPipe.canOutputPressurized（那一格的方块实体）。
    pub(crate) fn can_output_pressurized(&mut self, q: IVec3, consume: bool) -> bool {
        match tk(self.get(q)) {
            Tk::Valve => true,
            Tk::Pump => {
                let Some(m) = self.pump_master(q) else { return false };
                let t = self.tech(m);
                if t.energy >= PUMP_ACCEL {
                    if consume {
                        t.energy -= PUMP_ACCEL;
                    }
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// PipeFluidHandler.getTransferableAmount
    fn transferable(&mut self, f: &Fs, target: IVec3) -> i32 {
        if f.press || self.can_output_pressurized(target, false) { 1000 } else { 50 }
    }

    /// DirectionalFluidOutput.stripPressure：不是管道类的就把压力去掉。
    fn keep_press(&self, f: Fs, target: IVec3) -> Fs {
        Fs { press: f.press && is_fluid_pipe(self.get(target)), ..f }
    }

    /// PipeFluidHandler.fill
    pub(crate) fn pipe_fill(&mut self, p: IVec3, facing: usize, f: Fs, exec: bool) -> i32 {
        let mut can = f.amount;
        if can <= 0 || !self.pipe_open(p, facing) {
            return 0;
        }
        let outs = self.pipe_outputs(p);
        if outs.is_empty() {
            return 0;
        }
        let from = p + vec(facing);
        let mut sum = 0;
        let mut sorting = Vec::new();
        for o in outs.iter() {
            if o.pos == from || o.pos == p {
                continue;
            }
            let ts = self.transferable(&f, o.pos).min(can);
            let temp = self.fluid_fill(o.pos, o.side, self.keep_press(f.with(ts), o.pos), false);
            if temp > 0 {
                sorting.push((*o, temp));
                sum += temp;
            }
        }
        if sum <= 0 {
            return 0;
        }
        let mut got = 0;
        for (o, mut amount) in sorting {
            if sum > f.amount {
                let ts = self.transferable(&f, o.pos).min(can);
                let prio = amount as f32 / sum as f32;
                let hi = (f.amount as f32 * prio).min(ts as f32);
                // Mth.clamp(value, 1, hi)
                let a = amount as f32;
                amount = (if a < 1.0 { 1.0 } else { a.min(hi) }).ceil() as i32;
                amount = amount.min(can);
            }
            let r = self.fluid_fill(o.pos, o.side, self.keep_press(f.with(amount), o.pos), exec);
            if r > 50 {
                self.can_output_pressurized(o.pos, true);
            }
            got += r;
            can -= r;
            if can <= 0 {
                break;
            }
        }
        got
    }

    /// PipeFluidHandler.drain：从网里随便一个出口抽（按游戏刻挑）。
    pub(crate) fn pipe_drain(&mut self, p: IVec3, facing: usize, max: i32, exec: bool) -> Fs {
        if max <= 0 || !self.pipe_open(p, facing) {
            return Fs::default();
        }
        let from = p + vec(facing);
        let outs: Vec<Out> = self.pipe_outputs(p).iter().copied().filter(|o| o.pos != from).collect();
        if outs.is_empty() {
            return Fs::default();
        }
        let chosen = if outs.len() == 1 { 0 } else { (mix(self.lv.time) % outs.len() as u64) as usize };
        let o = outs[chosen];
        let avail = self.fluid_drain(o.pos, o.side, max, false);
        let take = self.transferable(&avail, from).min(max);
        self.fluid_drain(o.pos, o.side, take, exec)
    }

    // ---------------- 管道的连接 ----------------

    /// updateConnectionByte
    fn pipe_update_conn(&mut self, p: IVec3, d: usize) -> bool {
        let old = self.pipe_conns(p);
        let mut c = old & !(1 << d);
        if self.pipe_open(p, d) && self.fluid_cap(p + vec(d), opposite(d)) {
            c |= 1 << d;
        }
        self.tech(p).v[0] = c as i32;
        old != c
    }

    /// getConnectionStyle：0 没连、1 直通、2 法兰。
    pub fn pipe_style(&self, p: IVec3, d: usize) -> usize {
        let c = self.pipe_conns(p);
        if c & 1 << d == 0 {
            return 0;
        }
        if c != 3 && c != 12 && c != 48 {
            return 2;
        }
        let q = p + vec(d);
        if tk(self.get(q)) == Tk::Pipe && c == self.pipe_conns(q) | 1 << opposite(d) {
            return 1;
        }
        2
    }

    /// 六面的样子 + 盖板写进方块属性。
    fn pipe_restyle(&mut self, p: IVec3) {
        let id = self.get(p);
        if tk(id) != Tk::Pipe {
            return;
        }
        let mut s = withb(id, "cover", self.pv(p)[3] != 0);
        for d in 0..6 {
            s = with(s, DIR_NAMES[d], STYLES[self.pipe_style(p, d)]);
        }
        if s != id {
            self.set(p, s);
            // 只在样子变了时再看一遍：无条件叫自己会停不下来
            self.lv.mark(p);
        }
    }

    /// onNeighborBlockChange（不知道是哪面变了：六面都看）。
    pub fn pipe_refresh(&mut self, p: IVec3) {
        let mut changed = false;
        for d in 0..6 {
            changed |= self.pipe_update_conn(p, d);
        }
        if changed {
            self.lv.pipe_nets.clear();
            for d in 0..6 {
                let q = p + vec(d);
                if tk(self.get(q)) == Tk::Pipe {
                    self.pipe_restyle(q);
                }
            }
        }
        self.pipe_restyle(p);
    }

    /// setSide：贴着的那根管子跟着改。
    fn pipe_set_side(&mut self, p: IVec3, d: usize, on: bool, first: bool) {
        let t = self.tech(p);
        if on {
            t.v[2] &= !(1 << d);
        } else {
            t.v[2] |= 1 << d;
        }
        if first {
            let q = p + vec(d);
            if tk(self.get(q)) == Tk::Pipe {
                self.pipe_set_side(q, opposite(d), on, false);
                self.pipe_refresh(q);
            }
            self.pipe_refresh(p);
        }
        self.lv.pipe_nets.clear();
    }

    /// onBEPlaced：贴着的管子颜色不一样、或者那面关着，就不连。
    pub(crate) fn pipe_placed(&mut self, p: IVec3) {
        self.tech(p);
        let dye = self.pipe_dye(p);
        for d in 0..6 {
            let q = p + vec(d);
            if tk(self.get(q)) == Tk::Pipe && (self.pipe_dye(q) != dye || !self.pipe_open(q, opposite(d))) {
                self.pipe_set_side(p, d, false, true);
            }
        }
        self.lv.pipe_nets.clear();
        self.pipe_refresh(p);
    }

    /// getAvailableConnectionByte：能连的面（锤子看的）。
    fn pipe_available(&self, p: IVec3) -> u8 {
        let mut c = self.pipe_conns(p);
        for d in 0..6 {
            if c & 1 << d == 0 {
                let q = p + vec(d);
                if tk(self.get(q)) == Tk::Pipe || self.fluid_cap(q, opposite(d)) {
                    c |= 1 << d;
                }
            }
        }
        c
    }

    /// hammerUseSide：点中哪根接头就开关哪面；点中间就是点的那面。
    pub(crate) fn pipe_hammer(&mut self, p: IVec3, face: usize, point: DVec3) -> bool {
        let hit = point - p.as_dvec3();
        let avail = self.pipe_available(p);
        // getBoxes(showToolView = true)
        let mut boxes: Vec<([f64; 3], [f64; 3])> = Vec::new();
        for d in 0..6 {
            if avail & 1 << d == 0 {
                continue;
            }
            let v = vec(d).as_dvec3();
            let arm = |inner: f64, outer: f64| -> ([f64; 3], [f64; 3]) {
                let lo = [0, 1, 2].map(|a| if v[a] < 0.0 { 0.0 } else if v[a] > 0.0 { outer } else { inner });
                let hi = [0, 1, 2].map(|a| if v[a] < 0.0 { 1.0 - outer } else if v[a] > 0.0 { 1.0 } else { 1.0 - inner });
                (lo, hi)
            };
            boxes.push(arm(0.25, 0.75));
            if self.pipe_style(p, d) == 2 {
                boxes.push(arm(0.125, 0.875));
            }
        }
        let c = if self.pv(p)[3] != 0 { 0.002 } else { 0.25 };
        boxes.push(([c; 3], [1.0 - c; 3]));
        let inside = |b: &([f64; 3], [f64; 3]), x: DVec3| (0..3).all(|a| x[a] >= b.0[a] - 0.002 && x[a] <= b.1[a] + 0.002);
        let mut fd = face;
        if let Some(b) = boxes.iter().find(|b| inside(b, hit))
            && let Some(d) = (0..6).find(|&d| inside(b, DVec3::splat(0.5) + vec(d).as_dvec3() * 0.5))
        {
            fd = d;
        }
        let on = !self.pipe_open(p, fd);
        self.pipe_set_side(p, fd, on, true);
        true
    }

    /// interact：空手潜行拿下盖板；拿着染料染色（不消耗）；拿着脚手架盖上。
    pub(crate) fn pipe_use(&mut self, p: IVec3, h: &mut Hand) -> bool {
        let cover = self.pv(p)[3];
        match h.held.clone() {
            None if h.shift && cover != 0 => {
                if let Some(s) = Some(Stack::new(cover as BlockId, 1)) {
                    h.give.push(s);
                }
                self.tech(p).v[3] = 0;
                self.pipe_restyle(p);
                true
            }
            Some(s) if !h.shift => {
                let name = crate::item::name(s.id);
                if let Some(c) = name.strip_suffix("_dye").and_then(|c| crate::uses::DYES.iter().position(|d| *d == c)) {
                    self.tech(p).v[1] = c as i32 + 1;
                    self.lv.mark(p);
                    return true;
                }
                let valid = name == "treated_scaffold" || (name.ends_with("_scaffolding_standard") || name.ends_with("_scaffolding_grate_top") || name.ends_with("_scaffolding_wooden_top")) && !name.starts_with("slab_") && !name.starts_with("stairs_");
                if !valid || cover == s.id as i32 {
                    return false;
                }
                if cover != 0
                    && let Some(old) = Some(Stack::new(cover as BlockId, 1))
                {
                    h.give.push(old);
                }
                self.tech(p).v[3] = s.id as i32;
                if !h.creative {
                    *h.held = s.with(s.count - 1);
                }
                self.pipe_restyle(p);
                true
            }
            _ => false,
        }
    }

    /// getExtraDrops：盖板。
    pub(crate) fn pipe_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        let cover = self.pv(p)[3];
        let mut out = vec![Stack::named(reg().block(id).name, 1)?];
        if cover != 0
            && let Some(s) = Some(Stack::new(cover as BlockId, 1))
        {
            out.push(s);
        }
        Some(out)
    }

    // ---------------- 泵 ----------------

    /// 泵的主方块（下面那格）。
    pub(crate) fn pump_master(&self, p: IVec3) -> Option<IVec3> {
        let id = self.get(p);
        if tk(id) != Tk::Pump {
            return None;
        }
        if !crate::place::on(id, "multiblockslave") {
            return Some(p);
        }
        let m = p - IVec3::Y;
        (tk(self.get(m)) == Tk::Pump && !crate::place::on(self.get(m), "multiblockslave")).then_some(m)
    }

    /// SidedFluidHandler.fill：进的面收。
    pub(crate) fn pump_fill(&mut self, p: IVec3, side: usize, f: Fs, exec: bool) -> i32 {
        let id = self.get(p);
        if crate::place::on(id, "multiblockslave") || cfg(id, side) != 1 {
            return 0;
        }
        let n = self.tank0(p).fill(f, PUMP_TANK, exec);
        if exec && n > 0 {
            self.lv.mark(p);
        }
        n
    }

    pub(crate) fn pump_drain(&mut self, p: IVec3, side: usize, max: i32, exec: bool) -> Fs {
        let id = self.get(p);
        if crate::place::on(id, "multiblockslave") || cfg(id, side) != 2 {
            return Fs::default();
        }
        let f = self.tank0(p).drain(max, exec);
        if exec && !f.is_empty() {
            self.lv.mark(p);
        }
        f
    }

    /// canRun：自己或者上面那格有红石信号（螺丝刀反过来）。
    fn pump_runs(&self, p: IVec3) -> bool {
        let powered = self.powered(p) || (tk(self.get(p + IVec3::Y)) == Tk::Pump && self.powered(p + IVec3::Y));
        powered ^ (self.pv(p)[1] != 0)
    }

    /// outputFluid：按各出口能收多少的比例分；灌进管道时加压（5FE）。
    fn pump_output(&mut self, p: IVec3, f: Fs, exec: bool) -> i32 {
        if f.is_empty() {
            return 0;
        }
        let id = self.get(p);
        let mut can = f.amount;
        let total = can;
        let mut sum = 0;
        let mut sorting = Vec::new();
        for d in 0..6 {
            if cfg(id, d) != 2 {
                continue;
            }
            let q = p + vec(d);
            if !self.fluid_cap(q, opposite(d)) {
                continue;
            }
            let to_pipe = tk(self.get(q)) == Tk::Pipe;
            let press = to_pipe && self.tech_ref(p).is_some_and(|t| t.energy >= PUMP_ACCEL);
            let temp = self.fluid_fill(q, opposite(d), Fs { press, ..Fs::new(f.fluid, f.amount) }, false);
            if temp > 0 {
                sorting.push((q, d, temp, to_pipe));
                sum += temp;
            }
        }
        if sum <= 0 {
            return 0;
        }
        let mut got = 0;
        let n = sorting.len();
        for (i, (q, d, temp, to_pipe)) in sorting.into_iter().enumerate() {
            let prio = temp as f32 / sum as f32;
            let amount = if i == n - 1 { can } else { (total as f32 * prio) as i32 };
            let mut press = false;
            if to_pipe && self.tech_ref(p).is_some_and(|t| t.energy >= PUMP_ACCEL) {
                self.tech(p).energy -= PUMP_ACCEL;
                press = true;
            }
            let r = self.fluid_fill(q, opposite(d), Fs { press, ..Fs::new(f.fluid, amount) }, exec);
            got += r;
            can -= r;
            if can <= 0 {
                break;
            }
        }
        got
    }

    pub(crate) fn pump_tick(&mut self, p: IVec3, id: BlockId) -> bool {
        if crate::place::on(id, "multiblockslave") {
            return false;
        }
        let have = self.tank0(p).stack();
        if have.amount > 0 {
            let n = self.pump_output(p, have, true);
            if n > 0 {
                self.tank0(p).drain(n, true);
                self.lv.mark(p);
            }
        }
        if self.pump_runs(p) {
            for f in 0..6 {
                if cfg(id, f) != 1 {
                    continue;
                }
                let q = p + vec(f);
                if self.fluid_cap(q, opposite(f)) {
                    let press = self.tech_ref(p).is_some_and(|t| t.energy >= PUMP_ACCEL);
                    let drain = self.fluid_drain(q, opposite(f), if press { 1000 } else { 50 }, false);
                    if !drain.is_empty() {
                        let out = self.pump_output(p, drain, true);
                        self.fluid_drain(q, opposite(f), out, true);
                    }
                } else {
                    self.pump_gather(p, f);
                }
            }
            let phase = (p.x ^ p.z).rem_euclid(40) as u64;
            if self.lv.time % 40 == phase {
                self.pump_world(p);
            }
        }
        let s = self.lv.fluid_search.get(&p).is_some_and(|s| s.checking);
        if s {
            self.pump_check_area(p);
        }
        true
    }

    /// gatherInfiniteFluidFromWorld：旁边是水源、水源周围还有两个以上水源，就白拿 1000（250FE）。
    fn pump_gather(&mut self, p: IVec3, f: usize) {
        if self.lv.time % 20 != (p.x ^ p.z).rem_euclid(20) as u64 || self.tech_ref(p).is_none_or(|t| t.energy < PUMP_USE) {
            return;
        }
        let q = p + vec(f);
        let is_source = |e: &Self, q: IVec3| crate::fluid::fluid_of(e.get(q)).is_some_and(|x| x.source && x.water()) || e.water_source_logged(q);
        if !is_source(self, q) {
            return;
        }
        let water = super::fluid::water();
        if self.tank0(p).clone().fill(Fs::new(water, 1000), PUMP_TANK, false) != 1000 {
            return;
        }
        let n = HORIZONTAL.iter().filter(|&&d| is_source(self, q + vec(d))).count();
        if n > 1 {
            self.tech(p).energy -= PUMP_USE;
            self.tank0(p).fill(Fs::new(water, 1000), PUMP_TANK, true);
        }
    }

    fn water_source_logged(&self, q: IVec3) -> bool {
        crate::place::on(self.get(q), "waterlogged")
    }

    /// prepareAreaCheck / 每 40 刻抽一格。
    fn pump_world(&mut self, p: IVec3) {
        let id = self.get(p);
        let empty = self.lv.fluid_search.get(&p).is_none_or(|s| s.closed.is_empty());
        if empty {
            let s = self.lv.fluid_search.entry(p).or_default();
            s.open.clear();
            s.closed.clear();
            s.checked.clear();
            s.lava = None;
            for f in 0..6 {
                if cfg(id, f) == 1 {
                    s.open.push_back(p + vec(f));
                    s.checking = true;
                }
            }
            return;
        }
        let Some(&target) = self.lv.fluid_search.get(&p).and_then(|s| s.closed.last()) else { return };
        let Some(fl) = crate::fluid::fluid_of(self.get(target)).filter(|f| f.source && (f.water() || f.lava())) else {
            self.lv.fluid_search.get_mut(&p).map(|s| s.closed.pop());
            return;
        };
        let fs = Fs::new(super::fluid::fluid(if fl.lava() { "minecraft:lava" } else { "minecraft:water" }), 1000);
        if self.tank0(p).clone().fill(fs, PUMP_TANK, false) == 1000 && self.tech_ref(p).is_some_and(|t| t.energy >= PUMP_USE) {
            self.tech(p).energy -= PUMP_USE;
            let place_cobble = self.pv(p)[2] == 0;
            self.set(target, if place_cobble { crate::place::base("cobblestone") } else { AIR });
            self.tank0(p).fill(fs, PUMP_TANK, true);
            self.lv.fluid_search.get_mut(&p).map(|s| s.closed.pop());
            self.lv.mark(p);
        }
    }

    /// checkAreaTick：每刻最多看 64 格，找连着的岩浆源（水会自己变源头，不找）。
    fn pump_check_area(&mut self, p: IVec3) {
        let Some(mut s) = self.lv.fluid_search.remove(&p) else { return };
        let mut timeout = 0;
        while timeout < 64 && s.closed.len() < 2048 {
            let Some(next) = s.open.pop_front() else { break };
            timeout += 1;
            if !s.checked.insert(next) {
                continue;
            }
            let Some(f) = crate::fluid::fluid_of(self.get(next)) else { continue };
            // canConvertToSource：水是，岩浆不是
            if !f.lava() {
                continue;
            }
            if s.lava.is_some_and(|l| l != f.lava()) {
                continue;
            }
            s.lava = Some(f.lava());
            if f.source {
                s.closed.push(next);
            }
            for d in 0..6 {
                let q = next + vec(d);
                if !s.checked.contains(&q) && crate::fluid::fluid_of(self.get(q)).is_some_and(|g| g.lava()) {
                    s.open.push_back(q);
                }
            }
        }
        if s.closed.len() >= 2048 || s.open.is_empty() {
            s.checking = false;
        }
        self.lv.fluid_search.insert(p, s);
    }

    /// toggleSide：顶面不能改；潜行点顶面切换填不填圆石。
    pub(crate) fn pump_hammer(&mut self, p: IVec3, d: usize, shift: bool, h_say: &mut Option<(&'static str, Vec<crate::uses::Arg>)>) -> bool {
        let id = self.get(p);
        let dummy = crate::place::on(id, "multiblockslave");
        if d != UP && !dummy {
            let v = reg().get(id, DIR_NAMES[d]).unwrap_or("none");
            self.set(p, with(id, DIR_NAMES[d], super::ie::next_side(v)));
            return true;
        }
        if shift {
            let Some(m) = self.pump_master(p) else { return false };
            let t = self.tech(m);
            t.v[2] ^= 1;
            let cobble = t.v[2] == 0;
            *h_say = Some((if cobble { "chat.immersiveengineering.info.pump.placeCobble.true" } else { "chat.immersiveengineering.info.pump.placeCobble.false" }, Vec::new()));
            return true;
        }
        false
    }

    /// 螺丝刀：红石反过来（泵、放液器）。
    pub(crate) fn rs_invert(&mut self, p: IVec3, h: &mut Hand) -> bool {
        let m = if tk(self.get(p)) == Tk::Pump { self.pump_master(p).unwrap_or(p) } else { p };
        let t = self.tech(m);
        t.v[1] ^= 1;
        let inv = t.v[1] != 0;
        h.say = Some((if inv { "chat.immersiveengineering.info.rsControl.invertedOn" } else { "chat.immersiveengineering.info.rsControl.invertedOff" }, Vec::new()));
        true
    }

    // ---------------- 阀门 ----------------

    /// SidedFluidHandler.fill：从后面灌进来，转给前面那格。
    pub(crate) fn valve_fill(&mut self, p: IVec3, side: usize, f: Fs, exec: bool) -> i32 {
        let id = self.get(p);
        let facing = crate::place::facing_of(id);
        if f.is_empty() || side != opposite(facing) || self.powered(p) || VALVE_BUSY.with(|b| b.borrow().contains(&p)) {
            return 0;
        }
        VALVE_BUSY.with(|b| b.borrow_mut().insert(p));
        let q = p + vec(facing);
        let n = if self.fluid_cap(q, opposite(facing)) { self.fluid_fill(q, opposite(facing), f, exec) } else { 0 };
        VALVE_BUSY.with(|b| b.borrow_mut().remove(&p));
        n
    }

    /// drain：从前面抽，从后面那格抽出来。
    pub(crate) fn valve_drain(&mut self, p: IVec3, side: usize, max: i32, exec: bool) -> Fs {
        let id = self.get(p);
        let facing = crate::place::facing_of(id);
        if side != facing || self.powered(p) || VALVE_BUSY.with(|b| b.borrow().contains(&p)) {
            return Fs::default();
        }
        VALVE_BUSY.with(|b| b.borrow_mut().insert(p));
        let q = p - vec(facing);
        let f = if self.fluid_cap(q, facing) { self.fluid_drain(q, facing, max, exec) } else { Fs::default() };
        VALVE_BUSY.with(|b| b.borrow_mut().remove(&p));
        f
    }

    // ---------------- 放液器 ----------------

    /// makeFluidInput：进的面能灌。
    pub(crate) fn placer_fill(&mut self, p: IVec3, side: usize, f: Fs, exec: bool) -> i32 {
        if cfg(self.get(p), side) != 1 {
            return 0;
        }
        let n = self.tank0(p).fill(f, PLACER_TANK, exec);
        if exec && n > 0 {
            self.lv.mark(p);
        }
        n
    }

    pub(crate) fn placer_tick(&mut self, p: IVec3) {
        if self.powered(p) ^ (self.pv(p)[1] != 0) {
            return;
        }
        let tick = self.pv(p)[0];
        if tick % 16 == 0 {
            if tick % 512 == 0 {
                self.placer_prepare(p);
            }
            if self.tank0(p).amount >= 1000 {
                let mut s = self.lv.fluid_search.remove(&p).unwrap_or_default();
                if let Some(mut e) = s.layers.first_entry() {
                    if let Some(target) = e.get_mut().pop_front() {
                        let fl = self.tank0(p).fluid;
                        let bucket = match super::fluid::fluid_name(fl) {
                            "minecraft:water" => Some("water_bucket"),
                            "minecraft:lava" => Some("lava_bucket"),
                            _ => None,
                        };
                        if self.placer_can_fill(target, fl)
                            && let Some(b) = bucket
                            && self.pour(target, b)
                        {
                            self.tank0(p).drain(1000, true);
                            self.lv.mark(p);
                            self.placer_add_around(p, &mut s, target);
                            self.placer_temp(p, &mut s);
                        }
                    } else {
                        e.remove();
                    }
                }
                self.lv.fluid_search.insert(p, s);
            }
        }
        self.tech(p).v[0] = tick.wrapping_add(1);
    }

    fn placer_prepare(&mut self, p: IVec3) {
        let mut s = Search::default();
        self.placer_add_around(p, &mut s, p);
        self.placer_temp(p, &mut s);
        self.lv.fluid_search.insert(p, s);
    }

    fn placer_temp(&mut self, p: IVec3, s: &mut Search) {
        while let Some(q) = s.temp.pop_front() {
            self.placer_add_around(p, s, q);
        }
    }

    /// addConnectedSpaces：往下和四周（放液器自己那格只看“出”的面）。
    fn placer_add_around(&mut self, p: IVec3, s: &mut Search, at: IVec3) {
        let id = self.get(p);
        for d in 0..6 {
            if d == UP || (at == p && cfg(id, d) != 2) {
                continue;
            }
            let q = at + vec(d);
            if !self.height.contains(q.y) || !s.checked.insert(q) || (q - p).length_squared() >= 4096 {
                continue;
            }
            let fl = self.tank0(p).fluid;
            // fluidMatches：同种流体的源头，从它接着往外找
            let name = super::fluid::fluid_name(fl);
            if crate::fluid::fluid_of(self.get(q)).is_some_and(|f| f.source && name == reg().fluid_def(f.kind).source.as_str()) {
                s.temp.push_back(q);
            }
            if self.placer_can_fill(q, fl) {
                s.layers.entry(q.y).or_default().push_back(q);
            }
        }
    }

    /// canFill：不是源头，而且不实心（或者能含水）。
    fn placer_can_fill(&self, q: IVec3, fl: u16) -> bool {
        let id = self.get(q);
        if crate::fluid::fluid_of(id).is_some_and(|f| f.source) || (crate::place::on(id, "waterlogged")) {
            return false;
        }
        let solid = id != AIR && reg().state(id).flag(flag::BLOCKS_MOTION);
        !solid || (reg().block(id).has("waterlogged") && super::fluid::fluid_name(fl) == "minecraft:water")
    }

    /// toggleSide 以后重新找。
    pub(crate) fn placer_hammer(&mut self, p: IVec3, d: usize) -> bool {
        let id = self.get(p);
        let v = reg().get(id, DIR_NAMES[d]).unwrap_or("none");
        self.set(p, with(id, DIR_NAMES[d], super::ie::next_side(v)));
        self.placer_prepare(p);
        true
    }
}
