//! 物流管道（LogisticalTransporterBase、TransporterStack、TransporterPathfinder、TransporterManager、TransitRequest）。
//!
//! 每段管子里走着的东西：物品放在方块实体的 items（第 i 件），路线等放在 `Mek::transit[i]`，两边一一对应。
//! 路线 path[0] = 终点，path[1] = 最后一段管子……最后一个 = 起点那段；“下一格” = 自己在 path 里的前一个。
//! 网（哪些管子连在一起、接着哪些箱子）借 net.rs 的 Family::Item（没有缓冲）。
//! 往终点“在路上”的东西（TransporterManager.flowingStacks）放在 Level::mek_flow，预测箱子能不能放下时一起算；不存档。
//! 改写：A* 的开放集用二叉堆（原版每步线性找最小）；路线不缓存（PathfinderCache），每次现算。

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use glam::IVec3;
use serde::{Deserialize, Serialize};

use super::net::{NONE, NORMAL, PULL, PUSH};
use super::{Kind, Tier, kind};
use crate::item::{Slot, Stack};
use crate::place::{DOWN, E, Edits, N, S, UP, W, vec};
use world::blocks::opposite;

/// TransporterTier：(每次拉几个, 速度)。
pub const PULL_AMOUNT: [u8; 4] = [1, 16, 32, 64];
pub const SPEED: [i32; 4] = [5, 10, 20, 50];
/// EnumUtils.DIRECTIONS 的顺序（下、上、北、南、西、东）。
pub const DIRS: [usize; 6] = [DOWN, UP, N, S, W, E];

/// Mek::n 的下标：颜色（0 = 没有，1..=16 = EnumColor 序号 + 1）、拉的间隔、连续拉空次数。
pub const N_COLOR: usize = 7;
pub const N_DELAY: usize = 8;
pub const N_DELAY_COUNT: usize = 9;

/// 路线种类（TransporterStack.Path）。
pub const DEST: u8 = 0;
pub const HOME: u8 = 1;
pub const IDLE: u8 = 2;

/// 管子里走着的一件东西（不含物品本身）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transit {
    #[serde(default)]
    pub progress: i32,
    #[serde(default)]
    pub color: u8,
    #[serde(default)]
    pub ptype: u8,
    #[serde(default)]
    pub path: Vec<[i32; 3]>,
    #[serde(default)]
    pub orig: Option<[i32; 3]>,
    #[serde(default)]
    pub home: Option<[i32; 3]>,
    #[serde(default)]
    pub idle: Option<u8>,
    #[serde(default)]
    pub init: bool,
    #[serde(skip)]
    pub uid: u64,
}

impl Transit {
    pub fn has_path(&self) -> bool {
        self.path.len() >= 2
    }
    pub fn has_target(&self) -> bool {
        self.ptype != IDLE
    }
    fn at(&self, i: usize) -> IVec3 {
        IVec3::from_array(self.path[i])
    }
    fn index(&self, p: IVec3) -> Option<usize> {
        self.path.iter().position(|q| *q == p.to_array())
    }
    /// 下一格（path 里自己前面那个）。
    pub fn next(&self, p: IVec3) -> Option<IVec3> {
        let i = self.index(p)?;
        (i > 0).then(|| self.at(i - 1))
    }
    /// 上一格（path 里自己后面那个，没有就是从哪来的）。
    pub fn prev(&self, p: IVec3) -> Option<IVec3> {
        let i = self.index(p).map_or(0, |i| i + 1);
        if i < self.path.len() { Some(self.at(i)) } else { self.orig.map(IVec3::from_array) }
    }
    /// 这一刻在往哪个方向走（前半段 = 从上一格进来的方向，后半段 = 往下一格的方向）；算不出来当下。
    pub fn side(&self, p: IVec3) -> usize {
        let d = if self.progress < 50 { self.prev(p).map(|q| p - q) } else { self.next(p).map(|q| q - p) };
        d.and_then(dir_of).unwrap_or(DOWN)
    }
    pub fn is_final(&self, p: IVec3) -> bool {
        let i = if self.has_target() { 1 } else { 0 };
        self.path.get(i).is_some_and(|q| *q == p.to_array())
    }
    pub fn dest(&self) -> Option<IVec3> {
        self.path.first().map(|q| IVec3::from_array(*q))
    }
    /// 终点那面（从终点看最后一段管子的方向）。
    pub fn side_of_dest(&self) -> Option<usize> {
        if !self.has_path() {
            return None;
        }
        dir_of(self.at(1) - self.at(0))
    }
}

fn dir_of(d: IVec3) -> Option<usize> {
    (0..6).find(|&i| vec(i) == d)
}

fn dist(a: IVec3, b: IVec3) -> f64 {
    (a - b).as_dvec3().length()
}

pub fn is_transporter(k: Kind) -> bool {
    matches!(k, Kind::Transporter(_))
}

fn tier_of(k: Kind) -> usize {
    match k {
        Kind::Transporter(t) => t.i().min(3),
        _ => Tier::Basic.i(),
    }
}

/// 拉出来的一种东西：(样子, 总数, [(哪格, 几个)])。
#[derive(Clone, Debug)]
pub struct ItemData {
    pub stack: Stack,
    pub total: u32,
    pub slots: Vec<(IVec3, usize, u32)>,
}

/// 预测结果：第几种东西、能放几个。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Response {
    pub idx: usize,
    pub count: u32,
}

/// 一格（模拟放东西用）。
struct SimSlot {
    have: Option<Stack>,
    count: u32,
    limit: u32,
    q: IVec3,
    i: usize,
}

/// 一个箱子的样子（模拟用）。
enum View {
    Slots(Vec<SimSlot>),
    /// 不知道里面怎么排的（传送带、溜槽、IE 分拣器、IE 多方块……）：当它都收。
    Open,
}

/// A* 的开放集元素（f 小的先出）。
#[derive(PartialEq)]
struct Open(f64, IVec3);
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Open {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(Ordering::Equal)
    }
}

impl Edits<'_> {
    // ---------------- 连接 ----------------

    pub fn tp_color(&self, p: IVec3) -> u8 {
        self.mek_ref(p).map_or(0, |m| m.n(N_COLOR) as u8)
    }

    /// Transmitter.canConnect：这一面不是“不连”。
    pub fn tp_can_connect(&self, p: IVec3, d: usize) -> bool {
        self.conn_type(p, d) != NONE
    }

    fn tp_can_emit(&self, p: IVec3, d: usize) -> bool {
        self.tp_can_connect(p, d) && matches!(self.conn_type(p, d), NORMAL | PUSH)
    }

    fn tp_can_receive(&self, p: IVec3, d: usize) -> bool {
        self.tp_can_connect(p, d) && matches!(self.conn_type(p, d), NORMAL | PULL)
    }

    /// 两段物流管道连得上：颜色对得上（有一边没颜色或同色）、两边都连。
    pub fn tp_link(&self, p: IVec3, d: usize) -> bool {
        let q = p + vec(d);
        let (Some(a), Some(b)) = (kind(self.get(p)), kind(self.get(q))) else { return false };
        if !is_transporter(a) || !is_transporter(b) {
            return false;
        }
        let (ca, cb) = (self.tp_color(p), self.tp_color(q));
        (ca == 0 || cb == 0 || ca == cb) && self.tp_can_connect(p, d) && self.tp_can_connect(q, opposite(d))
    }

    /// TransporterStack.canInsertToTransporter：这件东西能从 from 往 d 方向进 q 那段（q 没颜色或同色、两边都连）。
    fn tp_can_enter(&self, color: u8, q: IVec3, d: usize, from: Option<IVec3>, net: Option<u32>) -> bool {
        if !kind(self.get(q)).is_some_and(is_transporter) {
            return false;
        }
        if net.is_some() && self.lv.mek_nets.at.get(&q).copied() != net {
            return false;
        }
        let c = self.tp_color(q);
        (c == 0 || c == color) && self.tp_can_connect(q, opposite(d)) && from.is_none_or(|f| self.tp_can_connect(f, d))
    }

    fn tp_cost(&self, q: IVec3) -> f64 {
        match kind(self.get(q)) {
            Some(k) => SPEED[3] as f64 / SPEED[tier_of(k)] as f64,
            None => 1.0,
        }
    }

    // ---------------- 箱子（IItemHandler） ----------------

    /// 往 q 的 side 面放东西时看到的格子。
    fn inv_view(&self, q: IVec3, side: usize) -> View {
        let id = self.get(q);
        if let Some(k) = kind(id) {
            if is_transporter(k) {
                return View::Slots(Vec::new());
            }
            let slots = self.mek_item_slots(q, side, true);
            let be = self.lv.entities.get(&q);
            return View::Slots(
                slots
                    .into_iter()
                    .map(|i| {
                        let s = be.and_then(|b| b.items.get(i).copied().flatten());
                        SimSlot { have: s, count: s.map_or(0, |s| s.count as u32), limit: 64, q, i }
                    })
                    .collect(),
            );
        }
        if crate::tech::conveyor::conv(id).is_some() || matches!(crate::tech::tk(id), crate::tech::Tk::Chute | crate::tech::Tk::Sorter | crate::tech::Tk::Batcher) || crate::level::kind(id) == crate::level::Kind::IeMultiblock {
            return View::Open;
        }
        View::Slots(
            self.ports(q, side)
                .into_iter()
                .map(|(c, i)| {
                    let s = self.lv.entities.get(&c).and_then(|b| b.items.get(i).copied().flatten());
                    SimSlot { have: s, count: s.map_or(0, |s| s.count as u32), limit: 64, q: c, i }
                })
                .collect(),
        )
    }

    fn slot_valid(&self, s: &SimSlot, item: &Stack) -> bool {
        match kind(self.get(s.q)) {
            Some(k) => self.mek_slot_accepts(k, s.i, item),
            None => self.may_put(s.q, s.i, item),
        }
    }

    /// TransporterManager.simulateInsert：往模拟的格子里放 count 个，返回放不下的。
    fn sim_insert(&self, v: &mut View, item: &Stack, mut count: u32) -> u32 {
        match v {
            View::Open => 0,
            View::Slots(slots) => {
                let max_stack = item.max() as u32;
                for i in 0..slots.len() {
                    if count == 0 {
                        break;
                    }
                    let max = slots[i].limit.min(max_stack);
                    if max == 0 || !self.slot_valid(&slots[i], item) {
                        continue;
                    }
                    let s = &mut slots[i];
                    if s.count > 0 && (s.count >= max || !s.have.is_some_and(|h| h.same(item))) {
                        continue;
                    }
                    if s.count == 0 {
                        s.have = Some(*item);
                    }
                    let merged = count + s.count;
                    if merged > max {
                        s.count = max;
                        count = merged - max;
                    } else {
                        s.count = merged;
                        return 0;
                    }
                }
                count
            }
        }
    }

    /// TransporterManager.getPredictedInsert：先把在路上往这里来的放进去，再看要送的哪一种能放下几个。
    pub(crate) fn predict(&self, q: IVec3, side: usize, req: &[ItemData], flowing: bool) -> Option<Response> {
        let mut v = self.inv_view(q, side);
        if flowing && let Some(list) = self.lv.mek_flow.get(&q) {
            for (_, s, fs) in list {
                let left = self.sim_insert(&mut v, s, s.count as u32);
                if left > 0 {
                    if left == s.count as u32 && side != *fs {
                        continue;
                    }
                    return None;
                }
            }
        }
        for (idx, d) in req.iter().enumerate() {
            let left = self.sim_insert(&mut v, &d.stack, d.total);
            if left == d.total {
                continue;
            }
            return Some(Response { idx, count: d.total - left });
        }
        None
    }

    /// TransporterUtils.canInsert：从 d 方向往 q 送这件东西，至少放得下一个。force = 回家（原版只对物流分类机有区别，这里没有分类机）。
    pub(crate) fn tp_can_insert(&self, q: IVec3, color: u8, s: &Stack, d: usize, force: bool) -> bool {
        let _ = (color, force);
        let req = [ItemData { stack: *s, total: s.count as u32, slots: Vec::new() }];
        self.predict(q, opposite(d), &req, false).is_some()
    }

    /// TransitRequest.anyItem：q 的 side 面能拿出来的，每种最多 amount 个（从最后一格往前找）。
    pub(crate) fn tp_request(&mut self, q: IVec3, side: usize, amount: u32) -> Vec<ItemData> {
        let mut out: Vec<ItemData> = Vec::new();
        let id = self.get(q);
        let add = |s: Stack, c: IVec3, i: usize, n: u32, out: &mut Vec<ItemData>| {
            let have: u32 = out.iter().filter(|d| d.stack.same(&s)).map(|d| d.total).sum();
            let take = n.min(amount - have.min(amount));
            if take == 0 {
                return;
            }
            match out.iter_mut().find(|d| d.stack.same(&s)) {
                Some(d) => {
                    d.total += take;
                    d.slots.push((c, i, take));
                }
                None => out.push(ItemData { stack: s, total: take, slots: vec![(c, i, take)] }),
            }
        };
        if let Some(k) = kind(id) {
            if is_transporter(k) {
                return out;
            }
            let slots = self.mek_item_slots(q, side, false);
            for &i in slots.iter().rev() {
                if let Some(s) = self.lv.entities.get(&q).and_then(|b| b.items.get(i).copied().flatten())
                    && self.mek_slot_releases(k, i, &s)
                {
                    add(s, q, i, s.count as u32, &mut out);
                }
            }
            return out;
        }
        if crate::tech::conveyor::conv(id).is_some() || matches!(crate::tech::tk(id), crate::tech::Tk::Chute | crate::tech::Tk::Sorter | crate::tech::Tk::Batcher) || crate::level::kind(id) == crate::level::Kind::IeMultiblock {
            return out;
        }
        let ports = self.ports(q, side);
        for &(c, i) in ports.iter().rev() {
            let Some(s) = self.lv.entities.get(&c).and_then(|b| b.items.get(i).copied().flatten()) else { continue };
            // 熔炉的燃料格只能拿走桶；玻璃罩的肥料格只进不出
            if crate::level::kind(self.get(c)) == crate::level::Kind::Furnace && i == 1 && !matches!(s.name(), "bucket" | "water_bucket") {
                continue;
            }
            if crate::tech::tk(self.get(c)) == crate::tech::Tk::Cloche && i < 3 {
                continue;
            }
            add(s, c, i, s.count as u32, &mut out);
        }
        out
    }

    /// TransitResponse.use：从拉的那些格子里真拿走 n 个。
    pub(crate) fn tp_use(&mut self, q: IVec3, d: &ItemData, mut n: u32) {
        for &(c, i, k) in &d.slots {
            if n == 0 {
                break;
            }
            let t = k.min(n);
            n -= t;
            let cur = self.entity(c).items[i];
            self.entity(c).items[i] = cur.and_then(|s| s.with(s.count.saturating_sub(t as u8)));
            self.inventory_changed(c);
        }
        let _ = q;
    }

    // ---------------- 在路上的（TransporterManager） ----------------

    fn flow_add(&mut self, t: &Transit, s: Stack) {
        if !(t.has_path() && t.has_target()) {
            return;
        }
        let (Some(dest), Some(side)) = (t.dest(), t.side_of_dest()) else { return };
        self.lv.mek_flow.entry(dest).or_default().push((t.uid, s, side));
    }

    fn flow_remove(&mut self, t: &Transit) {
        if !(t.has_path() && t.has_target()) {
            return;
        }
        let Some(dest) = t.dest() else { return };
        if let Some(v) = self.lv.mek_flow.get_mut(&dest) {
            v.retain(|e| e.0 != t.uid);
            if v.is_empty() {
                self.lv.mek_flow.remove(&dest);
            }
        }
    }

    fn flow_update(&mut self, t: &Transit, s: Stack) {
        let Some(dest) = t.dest() else { return };
        if let Some(v) = self.lv.mek_flow.get_mut(&dest) {
            for e in v.iter_mut().filter(|e| e.0 == t.uid) {
                e.1 = s;
            }
        }
    }

    /// TransporterStack.setPath。
    fn tp_set_path(&mut self, t: &mut Transit, s: Stack, path: Vec<IVec3>, ptype: u8, flowing: bool) {
        if flowing && (t.path.is_empty() || t.has_target()) {
            self.flow_remove(t);
        }
        t.path = path.iter().map(|q| q.to_array()).collect();
        t.ptype = ptype;
        if flowing && t.has_target() {
            self.flow_add(t, s);
        }
    }

    fn new_uid(&mut self) -> u64 {
        self.lv.mek_flow_uid += 1;
        self.lv.mek_flow_uid
    }

    // ---------------- 找路（TransporterPathfinder） ----------------

    /// Pathfinder.find：从 start 那段管子走到 dest 旁边（能放进去），返回 (路线：dest、…、start, 分数)。
    #[allow(clippy::too_many_arguments)]
    fn tp_astar(&self, start: IVec3, dest: IVec3, color: u8, s: &Stack, home: Option<IVec3>, force: bool) -> Option<(Vec<IVec3>, f64)> {
        let net = self.lv.mek_nets.at.get(&start).copied();
        let valid_dest = |cur: IVec3, d: usize, nb: IVec3| -> bool {
            nb == dest && self.tp_can_insert(dest, color, s, d, force) && (self.tp_can_emit(cur, d) || (Some(dest) == home && self.tp_can_connect(cur, d)))
        };
        let total = dist(start, dest);
        let mut any = false;
        for d in DIRS {
            let nb = start + vec(d);
            if self.tp_can_enter(color, nb, d, Some(start), net) {
                any = true;
                break;
            } else if valid_dest(start, d, nb) {
                return Some((vec![dest, start], total));
            }
        }
        if !any {
            return None;
        }
        let max_search = (2.0 * total).max(4.0);
        let mut open = BinaryHeap::new();
        let mut in_open: HashSet<IVec3> = HashSet::new();
        let mut closed: HashSet<IVec3> = HashSet::new();
        let mut nav: HashMap<IVec3, IVec3> = HashMap::new();
        let mut g: HashMap<IVec3, f64> = HashMap::new();
        g.insert(start, 0.0);
        open.push(Open(total, start));
        in_open.insert(start);
        while let Some(Open(_, cur)) = open.pop() {
            if !in_open.remove(&cur) {
                continue;
            }
            closed.insert(cur);
            if dist(start, cur) > max_search {
                continue;
            }
            let cg = g[&cur];
            for d in DIRS {
                let nb = cur + vec(d);
                if self.tp_can_enter(color, nb, d, Some(cur), net) {
                    let tg = cg + self.tp_cost(nb);
                    if closed.contains(&nb) && tg >= g.get(&nb).copied().unwrap_or(f64::MAX) {
                        continue;
                    }
                    if !in_open.contains(&nb) || tg < g.get(&nb).copied().unwrap_or(f64::MAX) {
                        nav.insert(nb, cur);
                        g.insert(nb, tg);
                        open.push(Open(tg + dist(nb, dest), nb));
                        in_open.insert(nb);
                    }
                } else if valid_dest(cur, d, nb) {
                    let mut path = vec![dest];
                    let mut n = Some(cur);
                    while let Some(c) = n {
                        path.push(c);
                        n = nav.get(&c).copied();
                    }
                    return Some((path, cg + dist(cur, dest)));
                }
            }
        }
        None
    }

    /// TransporterPathfinder.getPaths：网上每个箱子能不能放、放几个，再各找一条路，按分数（再按长短）排。
    fn tp_paths(&self, start: IVec3, t: &Transit, req: &[ItemData], min: u32) -> Vec<(Vec<IVec3>, f64, Response)> {
        let Some(net) = self.lv.mek_nets.of(start) else { return Vec::new() };
        // 接着的箱子：位置 → 各面（箱子朝管子的那面）
        let mut acc: Vec<(IVec3, Vec<usize>)> = Vec::new();
        for &(c, d) in &net.acc {
            let q = c + vec(d);
            let side = opposite(d);
            match acc.iter_mut().find(|a| a.0 == q) {
                Some(a) => {
                    if !a.1.contains(&side) {
                        a.1.push(side);
                    }
                }
                None => acc.push((q, vec![side])),
            }
        }
        let home = t.home.map(IVec3::from_array);
        let mut out = Vec::new();
        for (q, sides) in acc {
            if Some(q) == home {
                continue;
            }
            let mut seen: Vec<Response> = Vec::new();
            for side in sides {
                let Some(r) = self.predict(q, side, req, true) else { continue };
                if seen.contains(&r) {
                    continue;
                }
                seen.push(r);
                if r.count < min {
                    continue;
                }
                let s = Stack { count: r.count.min(255) as u8, ..req[r.idx].stack };
                if let Some((path, score)) = self.tp_astar(start, q, t.color, &s, home, false) {
                    out.push((path, score, r));
                }
            }
        }
        out.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal).then(a.0.len().cmp(&b.0.len())));
        out
    }

    /// recalculatePath：找到就换上新路线（DEST），返回送出去的那份。
    fn tp_recalc(&mut self, start: IVec3, t: &mut Transit, s: Stack, req: &[ItemData], min: u32, flowing: bool) -> Option<Response> {
        let paths = self.tp_paths(start, t, req, min);
        let (path, _, r) = paths.into_iter().next()?;
        t.idle = None;
        let sent = Stack { count: r.count.min(255) as u8, ..req[r.idx].stack };
        let _ = s;
        self.tp_set_path(t, sent, path, DEST, flowing);
        t.init = true;
        Some(r)
    }

    /// calculateIdle：回家（有家的话），不然在管子里来回逛。
    fn tp_calc_idle(&mut self, start: IVec3, t: &mut Transit, s: Stack) -> bool {
        let net = self.lv.mek_nets.at.get(&start).copied();
        if net.is_none() {
            return false;
        }
        if let Some(h) = t.home.map(IVec3::from_array) {
            if let Some((path, _)) = self.tp_astar(start, h, t.color, &s, Some(h), true) {
                t.idle = None;
                self.tp_set_path(t, s, path, HOME, true);
                t.orig = Some(start.to_array());
                t.init = true;
                return true;
            }
            t.home = None;
        }
        let Some((path, ptype)) = self.tp_idle_path(start, t, s, net) else { return false };
        if ptype == HOME {
            t.idle = None;
        }
        self.tp_set_path(t, s, path, ptype, true);
        t.orig = Some(start.to_array());
        t.init = true;
        true
    }

    /// IdlePath.find。
    fn tp_idle_path(&mut self, start: IVec3, t: &mut Transit, s: Stack, net: Option<u32>) -> Option<(Vec<IVec3>, u8)> {
        let mut ret = vec![start];
        let rev = |mut v: Vec<IVec3>| {
            v.reverse();
            v
        };
        let color = t.color;
        if let Some(dir) = t.idle.map(|d| d as usize) {
            if self.tp_can_enter(color, start + vec(dir), dir, Some(start), net) {
                self.tp_loop_side(&mut ret, start, dir, color, net);
                return Some((rev(ret), IDLE));
            }
            let req = [ItemData { stack: s, total: s.count as u32, slots: Vec::new() }];
            let paths = self.tp_paths(start, t, &req, 0);
            if let Some((path, _, _)) = paths.into_iter().next() {
                t.idle = None;
                return Some((path, DEST));
            }
        }
        // getDestination
        let new_side = if let Some(idle) = t.idle.map(|d| d as usize) {
            let back = opposite(idle);
            DIRS.into_iter().filter(|&d| d != back).find(|&d| self.tp_can_enter(color, start + vec(d), d, Some(start), net)).or_else(|| self.tp_can_enter(color, start + vec(back), back, Some(start), net).then_some(back))
        } else {
            DIRS.into_iter().find(|&d| self.tp_can_enter(color, start + vec(d), d, Some(start), net))
        };
        match new_side {
            None => {
                let closest = t.idle.map(|d| d as usize).unwrap_or_else(|| t.side(start));
                for d in DIRS {
                    if d != closest && self.conn_type(start, d) != NONE {
                        t.idle = Some(d as u8);
                        ret.push(start + vec(d));
                        return Some((rev(ret), IDLE));
                    }
                }
                None
            }
            Some(d) => {
                t.idle = Some(d as u8);
                self.tp_loop_side(&mut ret, start, d, color, net);
                Some((rev(ret), IDLE))
            }
        }
    }

    fn tp_loop_side(&self, list: &mut Vec<IVec3>, start: IVec3, d: usize, color: u8, net: Option<u32>) {
        let mut last = start;
        let mut p = start + vec(d);
        while self.tp_can_enter(color, p, d, Some(last), net) {
            last = p;
            list.push(p);
            p += vec(d);
        }
    }

    // ---------------- 一段管子 ----------------

    fn tp_items(&mut self, p: IVec3) -> (Vec<Transit>, Vec<Slot>) {
        let t = std::mem::take(&mut self.mek(p).transit);
        let mut items = std::mem::take(&mut self.entity(p).items);
        items.resize(t.len(), None);
        (t, items)
    }

    fn tp_store(&mut self, p: IVec3, t: Vec<Transit>, items: Vec<Slot>) {
        self.mek(p).transit = t;
        self.entity(p).items = items;
    }

    /// entityEntering / updateTransit：放进这一段。
    fn tp_add(&mut self, p: IVec3, mut t: Transit, s: Stack) {
        if t.uid == 0 {
            t.uid = self.new_uid();
        }
        self.mek(p).transit.push(t);
        let n = self.mek(p).transit.len();
        let items = &mut self.entity(p).items;
        items.resize(n - 1, None);
        items.push(Some(s));
        self.lv.tickers.insert(p);
    }

    /// LogisticalTransporterBase.insert：从 from 那格（机器 / 箱子）送进这段。返回送进去的那份（没送就 None）。
    pub(crate) fn tp_insert(&mut self, p: IVec3, from: IVec3, req: &[ItemData], color: u8, min: u32, exec: bool) -> Option<(usize, u32)> {
        let k = kind(self.get(p))?;
        if !is_transporter(k) {
            return None;
        }
        let d = dir_of(p - from)?;
        if !self.tp_can_receive(p, opposite(d)) {
            return None;
        }
        let c = self.tp_color(p);
        if !(c == 0 || c == color) || !self.tp_can_connect(p, opposite(d)) {
            return None;
        }
        if !self.lv.mek_nets.at.contains_key(&p) {
            self.lv.mek_nets.dirty.insert(p);
            self.mek_nets_rebuild();
        }
        let mut t = Transit { color, orig: Some(from.to_array()), home: Some(from.to_array()), ptype: IDLE, ..Default::default() };
        if exec {
            t.uid = self.new_uid();
        }
        let r = self.tp_recalc(p, &mut t, req[0].stack, req, min, exec)?;
        if exec {
            let s = Stack { count: r.count.min(255) as u8, ..req[r.idx].stack };
            self.tp_add(p, t, s);
        }
        Some((r.idx, r.count))
    }

    /// 机器 / 漏斗往物流管道里放东西（CursedTransporterItemHandler）：返回没送进去的。
    pub(crate) fn tp_put(&mut self, p: IVec3, side: usize, s: Stack) -> Slot {
        let from = p + vec(side);
        let req = [ItemData { stack: s, total: s.count as u32, slots: Vec::new() }];
        let color = self.tp_color(p);
        match self.tp_insert(p, from, &req, color, 0, true) {
            Some((_, n)) => s.with(s.count - n.min(s.count as u32) as u8),
            None => Some(s),
        }
    }

    /// 一段物流管道走一刻（onUpdateServer）。返回 false = 不用再走。
    pub(crate) fn tp_tick(&mut self, p: IVec3, k: Kind) -> bool {
        if !self.lv.mek_nets.at.contains_key(&p) {
            self.lv.mek_nets.dirty.insert(p);
            self.mek_nets_rebuild();
        }
        let tier = tier_of(k);
        let pulls: Vec<usize> = DIRS.into_iter().filter(|&d| self.conn_type(p, d) == PULL).collect();
        if !pulls.is_empty() {
            let delay = self.mek_ref(p).map_or(0, |m| m.n(N_DELAY));
            if delay > 0 {
                self.mek(p).set_n(N_DELAY, delay - 1);
            } else {
                self.mek(p).set_n(N_DELAY, 3);
                for &d in &pulls {
                    let q = p + vec(d);
                    if !self.is_container(q) || kind(self.get(q)).is_some_and(is_transporter) {
                        continue;
                    }
                    let req = self.tp_request(q, opposite(d), PULL_AMOUNT[tier] as u32);
                    if req.is_empty() {
                        continue;
                    }
                    let color = self.tp_color(p);
                    match self.tp_insert(p, q, &req, color, 0, true) {
                        None => {
                            let n = self.mek_ref(p).map_or(0, |m| m.n(N_DELAY_COUNT)) + 1;
                            self.mek(p).set_n(N_DELAY_COUNT, n);
                            self.mek(p).set_n(N_DELAY, ((n as f64).exp() as i64).min(40));
                        }
                        Some((idx, n)) => {
                            let data = req[idx].clone();
                            self.tp_use(q, &data, n);
                            self.mek(p).set_n(N_DELAY, 10);
                        }
                    }
                }
            }
        }
        let has = self.mek_ref(p).is_some_and(|m| !m.transit.is_empty());
        if has {
            self.tp_move(p, SPEED[tier]);
        }
        !pulls.is_empty() || self.mek_ref(p).is_some_and(|m| !m.transit.is_empty())
    }

    /// 管子里的东西往前走。
    fn tp_move(&mut self, p: IVec3, speed: i32) {
        let net = self.lv.mek_nets.at.get(&p).copied();
        let (mut list, items) = self.tp_items(p);
        let mut keep_t = Vec::new();
        let mut keep_i = Vec::new();
        let mut leaving: Vec<(IVec3, Transit, Stack)> = Vec::new();
        let n = list.len();
        for idx in 0..n {
            let mut t = std::mem::take(&mut list[idx]);
            let Some(mut s) = items[idx] else {
                self.flow_remove(&t);
                continue;
            };
            if !t.init && !self.tp_recalc_or_idle(p, &mut t, s, None) {
                continue;
            }
            let prev_progress = t.progress;
            t.progress += speed;
            let mut alive = true;
            if t.progress >= 100 {
                let mut prev_set: Option<IVec3> = None;
                let mut done = false;
                if t.has_path() {
                    if t.path[0] == p.to_array() {
                        // 原版：过渡时偶尔出现，直接删
                        self.flow_remove(&t);
                        continue;
                    }
                    if let Some(next) = t.next(p) {
                        if !t.is_final(p) {
                            let d = t.side(p);
                            if self.tp_can_enter(t.color, next, d, Some(p), net) {
                                t.progress %= 100;
                                leaving.push((next, t, s));
                                continue;
                            }
                            prev_set = Some(next);
                        } else if t.has_target() {
                            let d = t.side(p);
                            let left = self.put_into(next, opposite(d), s);
                            match left {
                                None => {
                                    self.flow_remove(&t);
                                    done = true;
                                }
                                Some(r) => {
                                    if r.count != s.count {
                                        s = r;
                                        self.flow_update(&t, s);
                                    }
                                }
                            }
                            prev_set = Some(next);
                        }
                    }
                }
                if done {
                    continue;
                }
                if !self.tp_recalc_or_idle(p, &mut t, s, prev_set) {
                    alive = false;
                } else if prev_set.is_none() {
                    t.progress = 50;
                } else {
                    t.progress = 0;
                }
            } else if prev_progress < 50 && t.progress >= 50 {
                let retry = if t.is_final(p) {
                    if t.has_target() {
                        let d = t.side(p);
                        let dest = t.dest().unwrap_or(p);
                        !matches!(self.conn_type(p, d), NORMAL | PUSH) || !self.tp_can_connect(p, d) || !self.tp_can_insert(dest, t.color, &s, d, t.ptype == HOME)
                    } else {
                        true
                    }
                } else {
                    match t.next(p) {
                        None => true,
                        Some(np) => {
                            let d = dir_of(np - p).unwrap_or(DOWN);
                            let is_tp = kind(self.get(np)).is_some_and(is_transporter) && self.lv.mek_nets.at.get(&np).copied() == net;
                            if !is_tp && !t.has_target() && t.path.len() == 2 { !self.tp_can_emit(p, d) } else { !self.tp_can_enter(t.color, np, d, Some(p), net) }
                        }
                    }
                };
                if retry && !self.tp_recalc_or_idle(p, &mut t, s, None) {
                    alive = false;
                }
            }
            if alive {
                keep_t.push(t);
                keep_i.push(Some(s));
            }
        }
        self.tp_store(p, keep_t, keep_i);
        for (q, t, s) in leaving {
            self.tp_add(q, t, s);
        }
    }

    /// recalculate：找新路线，找不到就逛 / 回家，都不行就掉出来（返回 false）。from = 刚从哪格回来。
    fn tp_recalc_or_idle(&mut self, p: IVec3, t: &mut Transit, s: Stack, from: Option<IVec3>) -> bool {
        let no_path = !t.has_target() || {
            let req = [ItemData { stack: s, total: s.count as u32, slots: Vec::new() }];
            self.tp_recalc(p, t, s, &req, 0, true).is_none()
        };
        if no_path && !self.tp_calc_idle(p, t, s) {
            self.tp_drop(p, t, s);
            return false;
        }
        if let Some(f) = from {
            t.orig = Some(f.to_array());
        }
        true
    }

    /// TransporterUtils.drop：在它现在的位置掉出来。
    fn tp_drop(&mut self, p: IVec3, t: &Transit, s: Stack) {
        let at = if t.has_path() {
            let d = vec(t.side(p)).as_vec3();
            let k = t.progress as f32 / 100.0 - 0.5;
            let v = glam::Vec3::new(0.5, 0.25, 0.5) + d * k;
            p + v.floor().as_ivec3()
        } else {
            p
        };
        self.flow_remove(t);
        self.pop(at, s);
    }

    /// 管子拆了：在路上的从网的预测里拿掉（东西随方块实体一起掉）。
    pub(crate) fn tp_removed(&mut self, list: &[Transit]) {
        for t in list {
            self.flow_remove(t);
        }
    }
}
