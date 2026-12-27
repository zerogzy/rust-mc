//! 拿着扳手时看到的：接线点、电线、正在拉的线、发电机管得到的范围；准星下面的小字。

use gfx::EntityVertex;
use glam::{DVec3, IVec3, Vec3};
use sim::furniture::power::{Homes, MAX_LENGTH, RADIUS, max_links, node_half};
use sim::furniture::{Home, SOURCE};
use std::collections::{HashMap, HashSet};

use super::draw::quad;
use crate::blockitem::{Verts, tex_info};
use crate::gui::{Gui, canvas::Canvas};
use crate::interact::Wire;
use crate::replica::block_entity::BlockEntities;

/// 多远的接线点还画。
const FAR: f64 = 48.0;
const PLAIN: u32 = 0xFFFFFF;
const POWERED: u32 = 0xFFDA4C;
const GOOD: u32 = 0xB5FF4C;
const BAD: u32 = 0xC33636;
/// 范围的墙从多远开始看得见。
const NEAR: f64 = 100.0;

fn mid(p: IVec3) -> DVec3 {
    p.as_dvec3() + 0.5
}

fn color(c: u32, a: f32) -> [f32; 4] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, a.clamp(0.0, 1.0)]
}

struct Pen<'a> {
    out: &'a mut Vec<EntityVertex>,
    cam: DVec3,
}

impl Pen<'_> {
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
        let mut face = |p: [Vec3; 4]| quad(self.out, p, [[0.0; 2]; 4], c, [1.0, 1.0], [4, 0, 2, 0]);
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
    fn of(&self, seen: &BlockEntities, p: IVec3) -> HashSet<IVec3> {
        if seen.wired(p).is_some_and(|h| h.node == SOURCE) {
            return HashSet::from([p]);
        }
        self.0.iter().filter(|(_, n)| n.contains(&p)).map(|n| *n.0).collect()
    }

    /// 两头归不同的发电机管，而且有一头出了其中一台的范围。
    fn crossing(&self, seen: &BlockEntities, a: IVec3, b: IVec3) -> bool {
        let (x, y) = (self.of(seen,a), self.of(seen,b));
        x != y && x.symmetric_difference(&y).any(|s| !inside(&zone(*s), mid(a)) || !inside(&zone(*s), mid(b)))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn emit(out: &mut Verts, seen: &BlockEntities, wire: Option<Wire>, linking: Option<IVec3>, cam: DVec3, eye: DVec3, look: DVec3, secs: f64) {
    let near: Vec<(IVec3, &Home)> = seen.iter().filter(|(p, _)| mid(*p).distance_squared(cam) < FAR * FAR).filter_map(|(p, b)|Some((p, b.home.as_deref().filter(|h| h.node > 0)?))).collect();
    let nets = Nets(seen.iter().filter(|(_, b)| b.home.as_ref().is_some_and(|h| h.node == SOURCE)).map(|(p, _)|(p, seen.network(p).into_iter().collect())).collect());
    let target = match wire {
        Some(Wire::Node(p)) => Some(p),
        _ => None,
    };
    let can = |to: IVec3| linking.is_some_and(|from| from != to && seen.can_link(from, to).is_ok());
    let end = linking.map(|_| target.filter(|&t| can(t)).map_or(eye + look * 1.5, mid));
    // 这根线、这个点归哪几台发电机
    let mut sources: Vec<IVec3> = match (linking, wire) {
        (Some(from), _) => {
            let s = nets.of(seen,from);
            if s.is_empty() { target.map(|t| nets.of(seen,t)).unwrap_or_default() } else { s }.into_iter().collect()
        }
        (None, Some(Wire::Link(a, b))) if !nets.crossing(seen,a, b) => nets.of(seen,a).symmetric_difference(&nets.of(seen,b)).copied().take(1).collect(),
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
    let mut pen = Pen { out: &mut out.glass, cam };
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
            let c = if nets.crossing(seen,p, q) {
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
    walls(&mut out.glass, &sources, ok, cam, secs);
}

/// 范围的墙：几台发电机的范围并在一起的外皮，走近了才看得见；线拉出去了就变红、一直看得见。
fn walls(out: &mut Vec<EntityVertex>, sources: &[IVec3], ok: bool, cam: DVec3, secs: f64) {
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
    let name = if ok { "furniture/misc/powerable_area" } else { "furniture/misc/unpowerable_area" };
    let Some(&(layer, _)) = crate::entities::SPRITES.get().and_then(|s| s.get(name)) else { return };
    let layer = tex_info(layer)[1];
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
        quad(out, c.map(p), [[0.0, h + o], [w, h + o], [w, o], [0.0, o]], [1.0, 1.0, 1.0, 0.6 * alpha as f32], [1.0, 1.0], [6, layer, 2, 0]);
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

/// 准星下面的小字：拿着扳手看接线点有几根线、为什么接不上；空手看电器是不是没电。
pub fn hud(gui: &mut Gui, cv: &mut Canvas, seen: &BlockEntities, held: bool, wire: Option<Wire>, linking: Option<IVec3>, aimed: Option<IVec3>) {
    if held {
        let Some(Wire::Node(t)) = wire else { return };
        let Some(h) = seen.wired(t) else { return };
        if let Some(from) = linking.filter(|f| *f != t)
            && let Err(k) = seen.can_link(from, t)
            && k != "furniture.link_already_connected"
        {
            let s = gui.tr(k);
            return label(gui, cv, &s, [40.0, 0.0]);
        }
        let s = format!("{}/{}", h.links.len(), max_links(h.node));
        return label(gui, cv, &s, [0.0, 10.0]);
    }
    if let Some(s) = aimed.and_then(|p| seen.get(p)).filter(|b| b.items.len() == 18).and_then(|b| b.items[0]) {
        // 储物罐：里面是什么、几个
        let n = aimed.and_then(|p| seen.get(p)).map_or(0, |b| b.items.iter().flatten().count());
        let s = format!("{} × {n}", gui.stack_name(&s));
        let w = gui.text_width(&s);
        let (x, y) = (((gui.size.0 - w) / 2.0).floor(), (gui.size.1 / 2.0).floor() + 14.0);
        cv.fill(x - 3.0, y - 3.0, x + w + 3.0, y + 11.0, 0x7700_0000);
        return gui.text(cv, &s, x, y, 0xFFFF_FFFF, true);
    }
    if aimed.and_then(|p| seen.wired(p)).is_some_and(|h| h.node != SOURCE && !h.powered) {
        let s = gui.tr("furniture.no_power");
        label(gui, cv, &s, [20.0, 20.0]);
    }
}

fn label(gui: &mut Gui, cv: &mut Canvas, s: &str, icon: [f32; 2]) {
    let (w, h) = (gui.text_width(s) + 19.0, 15.0);
    let (x, y) = (((gui.size.0 - w) / 2.0).floor(), ((gui.size.1 - h) / 2.0).floor() + 50.0);
    cv.fill(x, y + 1.0, x + 1.0, y + h - 1.0, 0x7700_0000);
    cv.fill(x + 1.0, y, x + w - 1.0, y + h, 0x7700_0000);
    cv.fill(x + w - 1.0, y + 1.0, x + w, y + h - 1.0, 0x7700_0000);
    if let Some(r) = gui.tex("furniture/gui/icons") {
        cv.blit_sub(r, x + 3.0, y + 3.0, 10.0, 10.0, icon[0], icon[1], 10.0, 10.0, 0xFFFF_FFFF);
    }
    gui.text(cv, s, x + 16.0, y + 4.0, 0xFFFF_FFFF, true);
}
