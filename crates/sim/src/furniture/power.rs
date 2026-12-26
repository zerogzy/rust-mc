//! 电：发电机、电线、扳手。
//!
//! 连线两头都记着对方。连线、开关、发电机有变化时（Level::power）整张网重算一遍：从每台开着的发电机往外走，
//! 关着的开关和别的发电机过不去，走不出发电机周围 80 格；一台最多带 64 个，超了就跳闸。

use super::{CENTER, Home, SOURCE, SWITCH, node};
use crate::level::{Kind, Level, kind};
use crate::place::*;
use crate::rules::rules;
use glam::{DVec3, IVec3};
use std::collections::VecDeque;
use world::BlockId;
use world::fast::Set;

pub const RADIUS: i32 = 80;
pub const MAX_NODES: usize = 64;
pub const MAX_LENGTH: f64 = 512.0;
/// 一刻燃料能发多少刻的电。
const RATIO: u32 = 16;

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

/// 样子里带 powered 的；别的只记在 Home 里（烤面包机的 powered 是“在烤”）。
fn shows(k: Kind) -> bool {
    !matches!(k, Kind::Doorbell | Kind::Toaster | Kind::Microwave | Kind::Freezer | Kind::Recycle)
}

/// 扳手点在接线点上的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wired {
    Nothing,
    Picked,
    Linked,
}

/// 查得到哪一格有什么家具的：世界，和客户端的副本（openspec 变更 block-entity-sync）。
pub trait Homes {
    fn home(&self, p: IVec3) -> Option<&Home>;

    /// 没有的话是空的。
    fn home_at(&self, p: IVec3) -> &Home {
        static NONE: std::sync::LazyLock<Home> = std::sync::LazyLock::new(Home::default);
        self.home(p).unwrap_or(&NONE)
    }

    /// 接在电路里的东西。
    fn wired(&self, p: IVec3) -> Option<&Home> {
        self.home(p).filter(|h| h.node > 0)
    }

    /// 从一台发电机出发通得到的电器。
    fn network(&self, start: IVec3) -> Vec<IVec3> {
        let mut seen: Set<IVec3> = Default::default();
        let mut queue = VecDeque::from([start]);
        let mut out = Vec::new();
        seen.insert(start);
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

    /// 跟电脑接在同一张网里的东西。
    fn devices(&self, computer: IVec3) -> Vec<IVec3> {
        let mut seen: Set<IVec3> = Default::default();
        let mut queue = VecDeque::from([computer]);
        let mut out = Vec::new();
        seen.insert(computer);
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

    /// 这根线能不能接上；不能的话返回为什么（语言文件里的键）。
    fn can_link(&self, a: IVec3, b: IVec3) -> Result<(), &'static str> {
        let (Some(x), Some(y)) = (self.wired(a), self.wired(b)) else { return Err("furniture.link_invalid_node") };
        if y.links.len() >= max_links(y.node) {
            return Err("furniture.link_too_many");
        }
        if x.links.contains(&b.to_array()) {
            return Err("furniture.link_already_connected");
        }
        if a == b || x.node == SOURCE && y.node == SOURCE {
            return Err("furniture.link_invalid_node");
        }
        if (a - b).as_dvec3().length() > MAX_LENGTH {
            return Err("furniture.link_too_long");
        }
        Ok(())
    }
}

impl Homes for Level {
    fn home(&self, p: IVec3) -> Option<&Home> {
        self.entities.get(&p)?.home.as_deref()
    }
}

/// 同名的转发：调用方不用都引入 [`Homes`]。
impl Level {
    pub fn wired(&self, p: IVec3) -> Option<&Home> {
        Homes::wired(self, p)
    }

    pub fn network(&self, start: IVec3) -> Vec<IVec3> {
        Homes::network(self, start)
    }

    pub fn can_link(&self, a: IVec3, b: IVec3) -> Result<(), &'static str> {
        Homes::can_link(self, a, b)
    }

    /// 跟电脑接在同一张网里的东西（“智能家居”用）。
    pub fn devices(&self, computer: IVec3) -> Vec<IVec3> {
        Homes::devices(self, computer)
    }

    pub fn unlink(&mut self, a: IVec3, b: IVec3) {
        for (p, q) in [(a, b), (b, a)] {
            if let Some(h) = self.entities.get_mut(&p).and_then(|e| e.home.as_mut()) {
                h.links.retain(|l| *l != q.to_array());
            }
        }
        self.power = true;
    }
}

impl Edits<'_> {
    /// 拿扳手点了一个接线点；`last` = 之前点的那个。
    pub fn wire_up(&mut self, last: Option<IVec3>, p: IVec3, chain: bool) -> Wired {
        let Some((n, links)) = self.lv.wired(p).map(|h| (h.node, h.links.len())) else { return Wired::Nothing };
        if links >= max_links(n) {
            return Wired::Nothing;
        }
        let at = p.as_dvec3() + CENTER;
        let Some(last) = last else {
            self.play(at, "item.wrench.selected_node", 1.0, 1.0);
            return Wired::Picked;
        };
        if self.lv.can_link(last, p).is_err() {
            return Wired::Nothing;
        }
        self.home(last).links.push(p.to_array());
        self.home(p).links.push(last.to_array());
        self.lv.power = true;
        self.play(at, if chain { "item.wrench.selected_node" } else { "item.wrench.connected_link" }, 1.0, 1.0);
        Wired::Linked
    }

    /// 界面、电脑上拨电器的总开关。
    pub fn toggle_power(&mut self, p: IVec3) {
        let h = self.home(p);
        let to = !h.enabled;
        if h.node == SOURCE && to {
            if h.nodes as usize > MAX_NODES {
                return;
            }
            h.overloaded = false;
        }
        self.flip(p, to);
        self.flush();
    }

    pub(crate) fn tick_generator(&mut self, p: IVec3, id: BlockId) {
        let be = self.entity(p);
        let fuel = be.items[0];
        let h = be.home();
        let ready = h.enabled && !h.overloaded;
        if ready
            && h.energy == 0
            && let Some(e) = fuel.map(|s| rules().fuel(s.id) as u32 * RATIO).filter(|&e| e > 0)
        {
            (h.energy, h.total) = (e, e);
            self.use_one(p, 0);
        }
        let h = self.home(p);
        let run = ready && h.energy > 0;
        h.energy -= run as u32;
        if h.powered != run {
            h.powered = run;
            self.lv.power = true;
            self.set(p, withb(id, "powered", run));
        }
    }

    /// 电网变了：重算谁有电。
    pub(crate) fn update_power(&mut self) {
        if self.lv.time % 20 == 0 && !self.lv.unlit.is_empty() {
            for p in std::mem::take(&mut self.lv.unlit) {
                self.show_power(p);
            }
        }
        if !std::mem::take(&mut self.lv.power) {
            return;
        }
        let mut live: Set<IVec3> = Default::default();
        let nodes: Vec<(IVec3, bool)> = self.lv.entities.iter().filter_map(|(p, b)| Some((*p, b.home.as_ref().filter(|h| h.node > 0)?.node == SOURCE))).collect();
        for &(p, _) in nodes.iter().filter(|n| n.1) {
            let net = self.lv.network(p);
            let h = self.home(p);
            h.nodes = net.len() as u16;
            if h.powered && net.len() > MAX_NODES {
                (h.overloaded, h.enabled) = (true, false);
            } else if h.powered {
                live.extend(net);
            }
        }
        for &(p, _) in nodes.iter().filter(|n| !n.1) {
            let Some(h) = self.lv.entities.get_mut(&p).and_then(|b| b.home.as_mut()) else { continue };
            if h.powered != live.contains(&p) {
                h.powered = !h.powered;
                self.show_power(p);
            }
        }
        self.flush();
    }

    /// 让方块的样子跟上有没有电；没加载的先记着。
    fn show_power(&mut self, p: IVec3) {
        if !self.loaded_at(p) {
            self.lv.unlit.push(p);
            return;
        }
        let id = self.get(p);
        let want = self.lv.wired(p).is_some_and(|h| h.powered);
        if !matches!(node(kind(id)), 0 | SOURCE) && shows(kind(id)) && on(id, "powered") != want {
            self.set(p, withb(id, "powered", want));
        }
    }
}

/// 视线上第一个接线点：(哪格, 多远)。
pub fn pick_node(lv: &Level, eye: DVec3, look: DVec3, range: f64) -> Option<(IVec3, f64)> {
    let near = lv.entities.iter().filter(|(p, b)| b.home.as_ref().is_some_and(|h| h.node > 0) && (p.as_dvec3() + 0.5 - eye).length_squared() < (range + 1.0).powi(2));
    near.filter_map(|(p, b)| {
        let half = node_half(b.home.as_ref()?.node) + 0.0625;
        let t = ray_box(eye, look, p.as_dvec3() + 0.5 - half, p.as_dvec3() + 0.5 + half)?;
        (t <= range).then_some((*p, t))
    })
    .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// 视线上的电线（离线不到 0.1 格）：(两头, 多远)。
pub fn pick_link(lv: &Level, eye: DVec3, look: DVec3, range: f64) -> Option<(IVec3, IVec3, f64)> {
    let mut best: Option<(IVec3, IVec3, f64)> = None;
    for (p, h) in lv.entities.iter().filter_map(|(p, b)| Some((*p, b.home.as_ref()?))) {
        for q in h.links.iter().map(|l| IVec3::from(*l)).filter(|q| p.to_array() < q.to_array()) {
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
                best = Some((p, q, t));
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
