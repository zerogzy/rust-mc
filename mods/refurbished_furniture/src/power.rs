//! 电：发电机、电线、扳手。
//!
//! 连线两头都记着对方。连线、开关、发电机有变化时（[`Grid::dirty`]）整张网重算一遍：从每台开着的发电机往外走，
//! 关着的开关和别的发电机过不去，走不出发电机周围 80 格；一台最多带 64 个，超了就跳闸。
//! 和原模组的做法不一样的地方（结果一样）：不每刻搜；没加载的地方也算在电网里，等走近了再把亮灭补上。

use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{AttachKey, AttachmentType, BlockId, DVec3, IVec3, LevelTick, Registrar, reg, rules};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::sync::OnceLock;

use crate::home::*;

pub const RADIUS: i32 = 80;
pub const MAX_NODES: usize = 64;
pub const MAX_LENGTH: f64 = 512.0;
/// 一刻燃料能发多少刻的电。
const RATIO: u32 = 16;

/// 电网要不要重算。不存档：读档以后算一遍。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub dirty: bool,
    /// 该亮、该灭了，可是没加载的。
    dark: Vec<[i32; 3]>,
}

impl Default for Grid {
    fn default() -> Self {
        Self { dirty: true, dark: Vec::new() }
    }
}

/// 只在内存里用，几份事件总线共用头一次登记的那个。
static GRID: OnceLock<AttachKey<Grid>> = OnceLock::new();

pub fn register(r: &mut Registrar) {
    let key = r.attachment("grid", AttachmentType::builder(Grid::default).build());
    let _ = GRID.set(key);
    r.on_level_tick(|t: &mut LevelTick| update(t.edits));
}

fn grid<'a>(e: &'a mut Edits<'_>) -> Option<&'a mut Grid> {
    GRID.get().map(|k| e.lv.attachments.get_data(*k))
}

/// 电网变了，这一刻末尾重算。
pub fn touch(e: &mut Edits) {
    if let Some(g) = grid(e) {
        g.dirty = true;
    }
}

pub fn max_links(node: u8) -> usize {
    if node == SOURCE { 12 } else { 6 }
}

/// 接线点的大小（半边）。
pub fn node_half(node: u8) -> f64 {
    if node == SOURCE { 0.1875 } else { 0.125 }
}

pub fn in_zone(source: IVec3, p: IVec3) -> bool {
    (p - source).abs().max_element() <= RADIUS
}

/// 样子里带 powered 的；别的只记在数据里（烤面包机的 powered 是“在烤”）。
fn shows(k: K) -> bool {
    !matches!(k, K::Doorbell | K::Toaster | K::Microwave | K::Freezer | K::Recycle)
}

/// 查得到哪一格有什么家具的：服务端的世界，和客户端看到的那份。
pub trait Homes {
    fn at(&self, p: IVec3) -> Option<&Home>;

    /// 接在电路里的东西。
    fn wired(&self, p: IVec3) -> Option<&Home> {
        self.at(p).filter(|h| h.node > 0)
    }

    /// 从一台发电机出发通得到的电器。
    fn network(&self, start: IVec3) -> Vec<IVec3> {
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        let mut out = Vec::new();
        while let Some(p) = queue.pop_front() {
            let Some(h) = self.wired(p) else { continue };
            for &l in &h.links {
                let q = IVec3::from(l);
                if !in_zone(start, q) || !seen.insert(q) {
                    continue;
                }
                let Some(o) = self.wired(q).filter(|o| o.node != SOURCE) else { continue };
                out.push(q);
                if o.node != SWITCH || o.enabled {
                    queue.push_back(q);
                }
            }
        }
        out
    }

    /// 跟电脑接在同一张网里的东西（“智能家居”用）。
    fn devices(&self, computer: IVec3) -> Vec<IVec3> {
        let mut seen = HashSet::from([computer]);
        let mut queue = VecDeque::from([computer]);
        let mut out = Vec::new();
        while let Some(p) = queue.pop_front() {
            let Some(h) = self.wired(p) else { continue };
            for &l in &h.links {
                let q = IVec3::from(l);
                if out.len() < MAX_NODES && in_zone(computer, q) && self.wired(q).is_some() && seen.insert(q) {
                    out.push(q);
                    queue.push_back(q);
                }
            }
        }
        out
    }

    /// 这根线能不能接上；不能的话返回为什么（语言文件里的键，前面加 `gui.refurbished_furniture.`）。
    fn can_link(&self, a: IVec3, b: IVec3) -> Result<(), &'static str> {
        let (Some(x), Some(y)) = (self.wired(a), self.wired(b)) else { return Err("link_invalid_node") };
        if y.links.len() >= max_links(y.node) {
            return Err("link_too_many");
        }
        if x.links.contains(&b.to_array()) {
            return Err("link_already_connected");
        }
        if a == b || x.node == SOURCE && y.node == SOURCE {
            return Err("link_invalid_node");
        }
        if (a - b).as_dvec3().length() > MAX_LENGTH {
            return Err("link_too_long");
        }
        Ok(())
    }
}

impl Homes for Edits<'_> {
    fn at(&self, p: IVec3) -> Option<&Home> {
        self.peek(p)
    }
}

pub fn unlink(e: &mut Edits, a: IVec3, b: IVec3) {
    for (p, q) in [(a, b), (b, a)] {
        if let Some(h) = e.lv.entities.get_mut(&p).and_then(|b| b.extra.get_mut::<Home>()) {
            h.links.retain(|l| *l != q.to_array());
        }
    }
    touch(e);
}

/// 从 `a` 到 `b` 接一根线，接上了返回真；`chain` = 接着还要从 `b` 往下接。
pub fn wire_up(e: &mut Edits, a: IVec3, b: IVec3, chain: bool) -> bool {
    // 起点接满了的客户端已经不让选，这里再查一遍
    if e.wired(a).is_none_or(|h| h.links.len() >= max_links(h.node)) || e.can_link(a, b).is_err() {
        return false;
    }
    e.home(a).links.push(b.to_array());
    e.home(b).links.push(a.to_array());
    touch(e);
    e.play(b.as_dvec3() + CENTER, if chain { "item.wrench.selected_node" } else { "item.wrench.connected_link" }, 1.0, 1.0);
    true
}

/// 灯的开关，或者电器的总开关。
pub fn flip(e: &mut Edits, p: IVec3, to: bool) {
    let id = e.get(p);
    e.home(p).enabled = to;
    touch(e);
    if kind(id) != K::Switch {
        return;
    }
    e.set(p, withb(id, "enabled", to));
    let back = vec(crate::shape::behind(id));
    e.play(p.as_dvec3() + CENTER + back.as_dvec3() * 0.5, "block.lightswitch.flick", 0.7, if to { 1.0 } else { 0.8 });
}

/// 界面、电脑上拨电器的总开关。
pub fn toggle(e: &mut Edits, p: IVec3) {
    if e.wired(p).is_none() {
        return;
    }
    let h = e.home(p);
    let to = !h.enabled;
    if h.node == SOURCE && to {
        if h.nodes as usize > MAX_NODES {
            return;
        }
        h.overloaded = false;
    }
    flip(e, p, to);
    e.flush();
}

pub fn tick_generator(e: &mut Edits, p: IVec3, id: BlockId) {
    let fuel = e.entity(p).items[0].clone();
    let h = e.home(p);
    let ready = h.enabled && !h.overloaded;
    if ready
        && h.energy == 0
        && let Some(n) = fuel.map(|s| rules().fuel(s.id) as u32 * RATIO).filter(|&n| n > 0)
    {
        (h.energy, h.total) = (n, n);
        crate::kitchen::use_one(e, p, 0);
    }
    let h = e.home(p);
    let run = ready && h.energy > 0;
    h.energy -= run as u32;
    if h.powered != run {
        h.powered = run;
        touch(e);
        e.set(p, withb(id, "powered", run));
    }
}

/// 每刻末尾：电网变了就重算谁有电。
fn update(e: &mut Edits) {
    let again = e.lv.time % 20 == 0;
    let Some(g) = grid(e) else { return };
    let late = if again { std::mem::take(&mut g.dark) } else { Vec::new() };
    let dirty = std::mem::take(&mut g.dirty);
    for p in late {
        show(e, p.into());
    }
    if !dirty {
        return;
    }
    let nodes: Vec<(IVec3, bool)> = e.lv.entities.iter().filter_map(|(p, b)| Some((*p, b.extra.get::<Home>().filter(|h| h.node > 0)?.node == SOURCE))).collect();
    let mut live = HashSet::new();
    for &(p, _) in nodes.iter().filter(|n| n.1) {
        let net = e.network(p);
        let h = e.home(p);
        h.nodes = net.len() as u16;
        if h.powered && net.len() > MAX_NODES {
            (h.overloaded, h.enabled) = (true, false);
        } else if h.powered {
            live.extend(net);
        }
    }
    for &(p, _) in nodes.iter().filter(|n| !n.1) {
        let Some(h) = e.lv.entities.get_mut(&p).and_then(|b| b.extra.get_mut::<Home>()) else { continue };
        if h.powered != live.contains(&p) {
            h.powered = !h.powered;
            show(e, p);
        }
    }
    e.flush();
}

/// 让方块的样子跟上有没有电；没加载的先记着。
fn show(e: &mut Edits, p: IVec3) {
    if !e.loaded_at(p) {
        if let Some(g) = grid(e) {
            g.dark.push(p.to_array());
        }
        return;
    }
    let id = e.get(p);
    let want = e.wired(p).is_some_and(|h| h.powered);
    let k = kind(id);
    if !matches!(node(k), 0 | SOURCE) && shows(k) && reg().get(id, "powered").is_some() && on(id, "powered") != want {
        e.set(p, withb(id, "powered", want));
    }
}

/// 视线上第一个接线点：(哪格, 多远)。`all` = 附近的家具。
pub fn pick_node<'a>(all: impl Iterator<Item = (IVec3, &'a Home)>, eye: DVec3, look: DVec3, range: f64) -> Option<(IVec3, f64)> {
    all.filter(|(p, h)| h.node > 0 && (p.as_dvec3() + 0.5 - eye).length_squared() < (range + 1.0).powi(2))
        .filter_map(|(p, h)| {
            let half = node_half(h.node) + 0.0625;
            let t = ray_box(eye, look, p.as_dvec3() + 0.5 - half, p.as_dvec3() + 0.5 + half)?;
            (t <= range).then_some((p, t))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// 视线上的电线（离线不到 0.1 格）：(两头, 多远)。
pub fn pick_link<'a>(all: impl Iterator<Item = (IVec3, &'a Home)>, eye: DVec3, look: DVec3, range: f64) -> Option<(IVec3, IVec3, f64)> {
    let mut best: Option<(IVec3, IVec3, f64)> = None;
    for (p, h) in all {
        // 一根线两头都记着：另一头也看得到时只算一次，多算也只是一样的结果
        for q in h.links.iter().map(|l| IVec3::from(*l)) {
            // 两条直线最近的地方
            let (a, d) = (p.as_dvec3() + 0.5, (q - p).as_dvec3());
            let w = eye - a;
            let (b, dd, wl, wd) = (look.dot(d), d.length_squared(), look.dot(w), d.dot(w));
            let den = dd - b * b;
            if den < 1e-9 {
                continue;
            }
            let t = ((b * wd - dd * wl) / den).clamp(0.0, range);
            let s = ((t * b + wd) / dd).clamp(0.0, 1.0);
            let near = (eye + look * t).distance(a + d * s);
            if near < 0.1 && best.is_none_or(|x| t < x.2) {
                best = Some(if p.to_array() < q.to_array() { (p, q, t) } else { (q, p, t) });
            }
        }
    }
    best
}

fn ray_box(o: DVec3, d: DVec3, lo: DVec3, hi: DVec3) -> Option<f64> {
    let (a, b) = ((lo - o) / d, (hi - o) / d);
    let (near, far) = (a.min(b).max_element().max(0.0), a.max(b).min_element());
    (near <= far).then_some(near)
}
