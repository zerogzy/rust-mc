//! 拿着扳手时看到的：接线点、电线、正在拉的线、发电机管得到的范围；准星下面的小字。
//!
//! 选中哪个点、哪根线也在这里算（每帧），右键、左键时告诉服务端（照原模组 `LinkHandler`、`DeferredElectricRenderer`）。

use glam::{DVec3, IVec3, Vec3};
use modapi::Stack;
use modapi::client::baked::{WorldQuad, WorldTexture};
use modapi::client::client_frame::FrameAccess;
use modapi::client::render::WorldGraphics;
use std::collections::{HashMap, HashSet};

use super::ui::{Canvas, Gui};
use crate::home::*;
use crate::power::{Homes, MAX_LENGTH, RADIUS, max_links, node_half, pick_link, pick_node};

/// 多远的接线点还画。
const FAR: f64 = 48.0;
/// 记下多远以内的电器：范围的墙要靠它们算。
const KNOWN: f64 = 192.0;
const PLAIN: u32 = 0xFFFFFF;
const POWERED: u32 = 0xFFDA4C;
const GOOD: u32 = 0xB5FF4C;
const BAD: u32 = 0xC33636;
/// 范围的墙从多远开始看得见。
const NEAR: f64 = 100.0;

/// 范围的墙的两张贴图：管得到、管不到。
pub struct Walls {
    pub inside: WorldTexture,
    pub outside: WorldTexture,
}

/// 扳手指着的。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wire {
    Node(IVec3),
    Link(IVec3, IVec3),
}

/// 这一帧看得到的电器。
#[derive(Default)]
pub struct Seen(HashMap<IVec3, Home>);

impl Homes for Seen {
    fn at(&self, p: IVec3) -> Option<&Home> {
        self.0.get(&p)
    }
}

impl Seen {
    pub fn around(level: &dyn FrameAccess, at: DVec3) -> Self {
        let near = level.block_entities(at, KNOWN, &|id| node(kind(id)) > 0);
        Self(near.into_iter().filter_map(|(p, _)| Some((p, level.block_entity(p)?.extra.get::<Home>()?.clone()))).collect())
    }
}

/// 准星下面的小字。
pub enum Hint {
    Links(usize, usize),
    Refused(&'static str),
    NoPower,
    Jar(Stack, usize),
}

#[derive(Default)]
pub struct View {
    /// 拿着扳手。
    pub held: bool,
    pub seen: Seen,
    pub wire: Option<Wire>,
    /// 从哪个点往外拉。
    pub linking: Option<IVec3>,
    pub hint: Option<Hint>,
}

impl View {
    /// 每帧：指着哪个接线点、哪根线。返回是不是刚指到一根线（响一声）。
    pub fn aim(&mut self, level: &dyn FrameAccess, eye: DVec3, look: DVec3, reach: f64) -> bool {
        self.seen = Seen::around(level, eye);
        let all = || self.seen.0.iter().map(|(p, h)| (*p, h));
        let wire = match pick_node(all(), eye, look, reach) {
            Some((p, _)) => Some(Wire::Node(p)),
            None if self.linking.is_none() => pick_link(all(), eye, look, reach).map(|(a, b, _)| Wire::Link(a, b)),
            None => None,
        };
        let new = wire != self.wire && matches!(wire, Some(Wire::Link(..)));
        self.wire = wire;
        self.linking = self.linking.filter(|&q| self.seen.wired(q).is_some());
        self.hint = self.words();
        new
    }

    fn words(&self) -> Option<Hint> {
        let Some(Wire::Node(t)) = self.wire else { return None };
        let h = self.seen.wired(t)?;
        if let Some(from) = self.linking.filter(|f| *f != t)
            && let Err(k) = self.seen.can_link(from, t)
            && k != "link_already_connected"
        {
            return Some(Hint::Refused(k));
        }
        Some(Hint::Links(h.links.len(), max_links(h.node)))
    }

    /// 没拿扳手：指着的电器没电、储物罐里有什么。
    pub fn plain(&mut self, level: &dyn FrameAccess, aimed: Option<IVec3>) {
        *self = Self::default();
        let Some((p, b)) = aimed.and_then(|p| Some((p, level.block_entity(p)?))) else { return };
        let Some(h) = b.extra.get::<Home>() else { return };
        self.hint = match kind(super::state(level, p)) {
            K::Jar => b.items.first().copied().flatten().map(|s| Hint::Jar(s, b.items.iter().flatten().count())),
            _ if h.node > 0 && h.node != SOURCE && !h.powered => Some(Hint::NoPower),
            _ => None,
        };
    }

    /// 右键点了一个接线点（照 `LinkManager.onNodeInteract`）：先点的记着，再点的接上。返回要接的两头。
    pub fn click(&mut self, chain: bool) -> Click {
        let Some(Wire::Node(p)) = self.wire else { return Click::Nothing };
        if self.seen.wired(p).is_none_or(|h| h.links.len() >= max_links(h.node)) {
            return Click::Nothing;
        }
        let Some(from) = self.linking else {
            self.linking = Some(p);
            return Click::Picked(p);
        };
        if self.seen.can_link(from, p).is_err() {
            return Click::Nothing;
        }
        self.linking = chain.then_some(p);
        Click::Linked(from, p)
    }
}

pub enum Click {
    Nothing,
    Picked(IVec3),
    Linked(IVec3, IVec3),
}

fn mid(p: IVec3) -> DVec3 {
    p.as_dvec3() + 0.5
}

fn color(c: u32, a: f32) -> [f32; 4] {
    super::draw::rgb(c, a.clamp(0.0, 1.0))
}

struct Beams<'a> {
    g: &'a mut dyn WorldGraphics,
    cam: DVec3,
}

impl Beams<'_> {
    /// 斜着的长方体：中心线 a → b，半边 h。
    fn beam(&mut self, a: DVec3, b: DVec3, h: f32, c: [f32; 4]) {
        let (a, b) = ((a - self.cam).as_vec3(), (b - self.cam).as_vec3());
        let Some(d) = (b - a).try_normalize() else { return };
        let u = d.cross(if d.y.abs() > 0.99 { Vec3::X } else { Vec3::Y }).normalize() * h;
        let v = d.cross(u).normalize() * h;
        self.body([a - u - v, a + u - v, a + u + v, a - u + v], [b - u - v, b + u - v, b + u + v, b - u + v], c);
    }

    fn cube(&mut self, at: DVec3, h: f32, c: [f32; 4]) {
        let p = (at - self.cam).as_vec3();
        let s = |y: f32| [[-h, -h], [h, -h], [h, h], [-h, h]].map(|[x, z]| p + Vec3::new(x, y, z));
        self.body(s(-h), s(h), c);
    }

    fn body(&mut self, a: [Vec3; 4], b: [Vec3; 4], c: [f32; 4]) {
        let mut face = |corners: [Vec3; 4]| self.g.face(&WorldQuad { corners, uv: [[0.0; 2]; 4], texture: None, color: c, light: None, translucent: true });
        face(a);
        face(b);
        for i in 0..4 {
            let j = (i + 1) % 4;
            face([a[i], a[j], b[j], b[i]]);
        }
    }
}

/// 发电机的范围：[小角, 大角]。
fn zone(p: IVec3) -> [DVec3; 2] {
    [(p - RADIUS).as_dvec3(), (p + RADIUS + 1).as_dvec3()]
}

fn inside(z: &[DVec3; 2], p: DVec3) -> bool {
    p.cmpge(z[0]).all() && p.cmplt(z[1]).all()
}

/// 每台发电机通到谁。
struct Nets(HashMap<IVec3, HashSet<IVec3>>);

impl Nets {
    fn of(&self, seen: &Seen, p: IVec3) -> HashSet<IVec3> {
        if seen.wired(p).is_some_and(|h| h.node == SOURCE) {
            return HashSet::from([p]);
        }
        self.0.iter().filter(|(_, n)| n.contains(&p)).map(|n| *n.0).collect()
    }

    /// 两头归不同的发电机管，而且有一头出了其中一台的范围。
    fn crossing(&self, seen: &Seen, a: IVec3, b: IVec3) -> bool {
        let (x, y) = (self.of(seen, a), self.of(seen, b));
        x != y && x.symmetric_difference(&y).any(|s| !inside(&zone(*s), mid(a)) || !inside(&zone(*s), mid(b)))
    }
}

/// 画接线点、线、正在拉的线和范围。
pub fn emit(g: &mut dyn WorldGraphics, tex: &Walls, v: &View, cam: DVec3, eye: DVec3, look: DVec3, secs: f64) {
    let (seen,  wire, linking) = (&v.seen, v.wire, v.linking);
    let near: Vec<(IVec3, &Home)> = seen.0.iter().filter(|(p, _)| mid(**p).distance_squared(cam) < FAR * FAR).map(|(p, h)| (*p, h)).collect();
    let nets = Nets(seen.0.iter().filter(|(_, h)| h.node == SOURCE).map(|(p, _)| (*p, seen.network(*p).into_iter().collect())).collect());
    let target = match wire {
        Some(Wire::Node(p)) => Some(p),
        _ => None,
    };
    let can = |to: IVec3| linking.is_some_and(|from| from != to && seen.can_link(from, to).is_ok());
    let end = linking.map(|_| target.filter(|&t| can(t)).map_or(eye + look * 1.5, mid));
    // 这根线、这个点归哪几台发电机
    let mut sources: Vec<IVec3> = match (linking, wire) {
        (Some(from), _) => {
            let s = nets.of(seen, from);
            if s.is_empty() { target.map(|t| nets.of(seen, t)).unwrap_or_default() } else { s }.into_iter().collect()
        }
        (None, Some(Wire::Link(a, b))) if !nets.crossing(seen, a, b) => nets.of(seen, a).symmetric_difference(&nets.of(seen, b)).copied().take(1).collect(),
        _ => Vec::new(),
    };
    sources.sort_by_key(|p| p.to_array());
    let within = |a: DVec3, b: DVec3| sources.iter().any(|s| inside(&zone(*s), a) && inside(&zone(*s), b));
    let ok = sources.is_empty()
        || match (linking, end, wire) {
            (Some(a), Some(b), _) => within(mid(a), b),
            (_, _, Some(Wire::Link(a, b))) => within(mid(a), mid(b)),
            _ => false,
        };
    let tone = match (linking, end) {
        (Some(from), Some(to)) => match target.filter(|t| *t != from) {
            _ if to.distance(mid(from)) > MAX_LENGTH => BAD,
            Some(t) => if can(t) { GOOD } else { BAD },
            None if !ok => BAD,
            None => PLAIN,
        },
        _ => PLAIN,
    };
    let pulse = ((secs * 2.0).sin() as f32 + 1.0) / 2.0 * 0.2;
    let mut pen = Beams { g, cam };
    for &(p, h) in &near {
        let half = node_half(h.node) as f32;
        pen.cube(mid(p), half, color(0xD0D0D0, 0.9));
        let pick = target == Some(p) && linking.is_none() && h.links.len() < max_links(h.node);
        if pick || linking == Some(p) || target == Some(p) && can(p) {
            pen.cube(mid(p), half + 0.03125, color(tone, 0.7));
        }
        for q in h.links.iter().map(|l| IVec3::from(*l)) {
            // 两头都画得到时只画一次
            if p.to_array() > q.to_array() && mid(q).distance_squared(cam) < FAR * FAR {
                continue;
            }
            let c = if nets.crossing(seen, p, q) {
                BAD
            } else if h.powered && seen.wired(q).is_some_and(|o| o.powered) {
                POWERED
            } else {
                PLAIN
            };
            pen.beam(mid(p), mid(q), 0.03125, color(c, 0.7 + pulse));
            pen.beam(mid(p), mid(q), 0.0625, color(c, 0.5 + pulse));
            if linking.is_none() && matches!(wire, Some(Wire::Link(a, b)) if (a, b) == (p, q) || (a, b) == (q, p)) {
                pen.beam(mid(p), mid(q), 0.0625, color(0xFFFFFF, 0.8));
            }
        }
    }
    if let (Some(from), Some(to)) = (linking, end) {
        pen.beam(mid(from), to, 0.03125, color(tone, 0.8));
        pen.beam(mid(from), to, 0.0625, color(tone, 0.6));
    }
    walls(pen.g, tex, &sources, ok, cam, secs);
}

/// 范围的墙：几台发电机的范围并在一起的外皮，走近了才看得见；线拉出去了就变红、一直看得见。
fn walls(g: &mut dyn WorldGraphics, tex: &Walls, sources: &[IVec3], ok: bool, cam: DVec3, secs: f64) {
    let boxes: Vec<[f64; 6]> = sources.iter().map(|s| zone(*s)).map(|[a, b]| [a.x, a.y, a.z, b.x, b.y, b.z]).collect();
    let mut pieces: Vec<(usize, [f64; 6])> = Vec::new();
    for (i, b) in boxes.iter().enumerate() {
        for axis in 0..3 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            for far in [false, true] {
                let plane = b[axis + if far { 3 } else { 0 }];
                let mut rects = vec![[b[u], b[v], b[u + 3], b[v + 3]]];
                for (j, o) in boxes.iter().enumerate().filter(|o| o.0 != i) {
                    let spans = if far { o[axis] <= plane && plane < o[axis + 3] } else { o[axis] < plane && plane <= o[axis + 3] };
                    let same = j < i && o[axis + if far { 3 } else { 0 }] == plane;
                    if spans || same {
                        rects = rects.into_iter().flat_map(|r| cut(r, [o[u], o[v], o[u + 3], o[v + 3]])).collect();
                    }
                }
                for r in rects {
                    let mut p = [0.0; 6];
                    (p[axis], p[axis + 3]) = (plane, plane);
                    (p[u], p[v], p[u + 3], p[v + 3]) = (r[0], r[1], r[2], r[3]);
                    pieces.push((axis, p));
                }
            }
        }
    }
    let mut alpha = 1.0;
    if ok {
        let near = pieces.iter().map(|(_, b)| (0..3).map(|i| (cam[i].clamp(b[i], b[i + 3]) - cam[i]).powi(2)).sum::<f64>()).fold(f64::INFINITY, f64::min);
        alpha = 1.0 - (near / (NEAR * NEAR)).clamp(0.0, 1.0);
        alpha = 1.0 - (1.0 - alpha).powi(5);
    }
    if alpha <= 0.0 {
        return;
    }
    let texture = Some(if ok { tex.inside } else { tex.outside });
    let o = (secs % 1.0) as f32;
    for (axis, b) in pieces {
        let p = |q: [f64; 3]| (DVec3::from(q) - cam).as_vec3();
        let [x0, y0, z0, x1, y1, z1] = b;
        let (c, w, h) = match axis {
            2 => ([[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]], x1 - x0, y1 - y0),
            0 => ([[x0, y0, z1], [x0, y0, z0], [x0, y1, z0], [x0, y1, z1]], z1 - z0, y1 - y0),
            _ => ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], x1 - x0, z1 - z0),
        };
        let (w, h) = (w as f32, h as f32);
        g.face(&WorldQuad { corners: c.map(p), uv: [[0.0, h + o], [w, h + o], [w, o], [0.0, o]], texture, color: [1.0, 1.0, 1.0, 0.6 * alpha as f32], light: None, translucent: true });
    }
}

/// 从 r 里挖掉 c，剩下最多四块（[小 u, 小 v, 大 u, 大 v]）。
fn cut(r: [f64; 4], c: [f64; 4]) -> Vec<[f64; 4]> {
    let [x0, y0, x1, y1] = r;
    let (a0, b0, a1, b1) = (c[0].max(x0), c[1].max(y0), c[2].min(x1), c[3].min(y1));
    if a0 >= a1 || b0 >= b1 {
        return vec![r];
    }
    [[x0, y0, x1, b0], [x0, b1, x1, y1], [x0, b0, a0, b1], [a1, b0, x1, b1]].into_iter().filter(|r| r[0] < r[2] && r[1] < r[3]).collect()
}

/// 准星下面的小字：拿着扳手看接线点有几根线、为什么接不上；空手看电器是不是没电、罐子里是什么。
pub fn hud(g: &Gui, cv: &mut Canvas, hint: &Hint) {
    match hint {
        Hint::Refused(k) => label(g, cv, &g.tr(&format!("gui.refurbished_furniture.{k}")), [40.0, 0.0]),
        Hint::Links(n, max) => label(g, cv, &format!("{n}/{max}"), [0.0, 10.0]),
        Hint::NoPower => label(g, cv, &g.tr("gui.refurbished_furniture.no_power"), [20.0, 20.0]),
        Hint::Jar(s, n) => {
            let s = format!("{} × {n}", g.stack_name(s));
            let w = g.text_width(&s);
            let (x, y) = (((g.size.0 - w) / 2.0).floor(), (g.size.1 / 2.0).floor() + 14.0);
            cv.fill(x - 3.0, y - 3.0, x + w + 3.0, y + 11.0, 0x7700_0000);
            g.text(cv, &s, x, y, 0xFFFF_FFFF, true);
        }
    }
}

fn label(g: &Gui, cv: &mut Canvas, s: &str, icon: [f32; 2]) {
    let (w, h) = (g.text_width(s) + 19.0, 15.0);
    let (x, y) = (((g.size.0 - w) / 2.0).floor(), ((g.size.1 - h) / 2.0).floor() + 50.0);
    cv.fill(x, y + 1.0, x + 1.0, y + h - 1.0, 0x7700_0000);
    cv.fill(x + 1.0, y, x + w - 1.0, y + h, 0x7700_0000);
    cv.fill(x + w - 1.0, y + 1.0, x + w, y + h - 1.0, 0x7700_0000);
    super::icon(cv, x + 3.0, y + 3.0, icon);
    g.text(cv, s, x + 16.0, y + 4.0, 0xFFFF_FFFF, true);
}
