//! 画轻松建造：世界里的预览方块（BlockOperationRenderer）、同色格子的轮廓（BlockClusterOutline）、
//! 点过的格子的外框、图案的辅助线面（MirrorTransformerRenderer / ArrayTransformerRenderer / RadialTransformerRenderer），
//! 和右下角的提示框（TooltipRenderer）。

use super::pattern::{Axis, Transformer};
use super::{Config, Eff, TIP_FADE, Tip};
use crate::blockitem::Verts;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use gfx::EntityVertex;
use glam::{DVec3, IVec3, Mat4, Vec3};
use world::fast::{Map, Set};

/// 图标（data/effortless/mode、option，16×16）。
pub fn png(name: &str) -> Option<assets::Rgba> {
    let b: &[u8] = match name {
        "mode/circle" => include_bytes!("../../data/effortless/mode/circle.png"),
        "mode/cone" => include_bytes!("../../data/effortless/mode/cone.png"),
        "mode/cuboid" => include_bytes!("../../data/effortless/mode/cuboid.png"),
        "mode/cylinder" => include_bytes!("../../data/effortless/mode/cylinder.png"),
        "mode/diagonal_line" => include_bytes!("../../data/effortless/mode/diagonal_line.png"),
        "mode/diagonal_wall" => include_bytes!("../../data/effortless/mode/diagonal_wall.png"),
        "mode/disabled" => include_bytes!("../../data/effortless/mode/disabled.png"),
        "mode/floor" => include_bytes!("../../data/effortless/mode/floor.png"),
        "mode/line" => include_bytes!("../../data/effortless/mode/line.png"),
        "mode/pyramid" => include_bytes!("../../data/effortless/mode/pyramid.png"),
        "mode/single" => include_bytes!("../../data/effortless/mode/single.png"),
        "mode/slope_floor" => include_bytes!("../../data/effortless/mode/slope_floor.png"),
        "mode/sphere" => include_bytes!("../../data/effortless/mode/sphere.png"),
        "mode/wall" => include_bytes!("../../data/effortless/mode/wall.png"),
        "option/circle_start_center" => include_bytes!("../../data/effortless/option/circle_start_center.png"),
        "option/circle_start_corner" => include_bytes!("../../data/effortless/option/circle_start_corner.png"),
        "option/clipboard_disabled" => include_bytes!("../../data/effortless/option/clipboard_disabled.png"),
        "option/clipboard_enabled" => include_bytes!("../../data/effortless/option/clipboard_enabled.png"),
        "option/cube_filled" => include_bytes!("../../data/effortless/option/cube_filled.png"),
        "option/cube_hollow" => include_bytes!("../../data/effortless/option/cube_hollow.png"),
        "option/cube_skeleton" => include_bytes!("../../data/effortless/option/cube_skeleton.png"),
        "option/face_both" => include_bytes!("../../data/effortless/option/face_both.png"),
        "option/face_horizontal" => include_bytes!("../../data/effortless/option/face_horizontal.png"),
        "option/face_vertical" => include_bytes!("../../data/effortless/option/face_vertical.png"),
        "option/go_back" => include_bytes!("../../data/effortless/option/go_back.png"),
        "option/line_direction_all" => include_bytes!("../../data/effortless/option/line_direction_all.png"),
        "option/line_direction_axis_x" => include_bytes!("../../data/effortless/option/line_direction_axis_x.png"),
        "option/line_direction_axis_y" => include_bytes!("../../data/effortless/option/line_direction_axis_y.png"),
        "option/line_direction_axis_z" => include_bytes!("../../data/effortless/option/line_direction_axis_z.png"),
        "option/line_direction_floor" => include_bytes!("../../data/effortless/option/line_direction_floor.png"),
        "option/mode_settings" => include_bytes!("../../data/effortless/option/mode_settings.png"),
        "option/modifier" => include_bytes!("../../data/effortless/option/modifier.png"),
        "option/open_player_settings" => include_bytes!("../../data/effortless/option/open_player_settings.png"),
        "option/passive_mode_disabled" => include_bytes!("../../data/effortless/option/passive_mode_disabled.png"),
        "option/passive_mode_enabled" => include_bytes!("../../data/effortless/option/passive_mode_enabled.png"),
        "option/pattern_disabled" => include_bytes!("../../data/effortless/option/pattern_disabled.png"),
        "option/pattern_enabled" => include_bytes!("../../data/effortless/option/pattern_enabled.png"),
        "option/plane_filled" => include_bytes!("../../data/effortless/option/plane_filled.png"),
        "option/plane_hollow" => include_bytes!("../../data/effortless/option/plane_hollow.png"),
        "option/plane_length_equal" => include_bytes!("../../data/effortless/option/plane_length_equal.png"),
        "option/plane_length_variable" => include_bytes!("../../data/effortless/option/plane_length_variable.png"),
        "option/raise_long_edge" => include_bytes!("../../data/effortless/option/raise_long_edge.png"),
        "option/raise_short_edge" => include_bytes!("../../data/effortless/option/raise_short_edge.png"),
        "option/redo" => include_bytes!("../../data/effortless/option/redo.png"),
        "option/replace" => include_bytes!("../../data/effortless/option/replace.png"),
        "option/replace_blocks_and_air" => include_bytes!("../../data/effortless/option/replace_blocks_and_air.png"),
        "option/replace_blocks_only" => include_bytes!("../../data/effortless/option/replace_blocks_only.png"),
        "option/replace_custom" => include_bytes!("../../data/effortless/option/replace_custom.png"),
        "option/replace_disabled" => include_bytes!("../../data/effortless/option/replace_disabled.png"),
        "option/replace_mode_normal" => include_bytes!("../../data/effortless/option/replace_mode_normal.png"),
        "option/replace_mode_quick" => include_bytes!("../../data/effortless/option/replace_mode_quick.png"),
        "option/replace_offhand_only" => include_bytes!("../../data/effortless/option/replace_offhand_only.png"),
        "option/replace_settings" => include_bytes!("../../data/effortless/option/replace_settings.png"),
        "option/settings" => include_bytes!("../../data/effortless/option/settings.png"),
        "option/speed_fast" => include_bytes!("../../data/effortless/option/speed_fast.png"),
        "option/speed_normal" => include_bytes!("../../data/effortless/option/speed_normal.png"),
        "option/thickness_1" => include_bytes!("../../data/effortless/option/thickness_1.png"),
        "option/thickness_3" => include_bytes!("../../data/effortless/option/thickness_3.png"),
        "option/thickness_5" => include_bytes!("../../data/effortless/option/thickness_5.png"),
        "option/undo" => include_bytes!("../../data/effortless/option/undo.png"),
        _ => return None,
    };
    assets::decode_png(b).ok()
}

/// 线宽（stroke 0.03125）。
const STROKE: f32 = 0.03125;

fn rgb(c: u32) -> [f32; 3] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

/// 一个白色的四边形（相对相机）。a < 1 进半透明那一份。
fn quad(out: &mut Verts, q: [Vec3; 4], c: [f32; 4]) {
    let n = (q[1] - q[0]).cross(q[2] - q[0]).normalize_or(Vec3::Y).to_array();
    let list = if c[3] < 1.0 { &mut out.glass } else { &mut out.solid };
    for i in [0, 1, 2, 2, 3, 0] {
        list.push(EntityVertex { pos: q[i].to_array(), uv: [0.0, 0.0], normal: n, color: c, light: [1.0, 1.0], info: [4, 0, 3, 0] });
    }
}

/// renderAACuboidLine：沿线的一根细方柱（四个长面 + 两头）。
fn line(out: &mut Verts, a: Vec3, b: Vec3, width: f32, c: [f32; 4]) {
    let d = b - a;
    let len = d.length();
    if len < 1e-6 {
        return;
    }
    let dir = d / len;
    let (a, b) = (a - dir * width / 2.0, b + dir * width / 2.0);
    let side = if dir.y.abs() < 0.9 { dir.cross(Vec3::Y).normalize() } else { dir.cross(Vec3::X).normalize() };
    let up = dir.cross(side);
    let (s, u) = (side * width / 2.0, up * width / 2.0);
    let corners = [s + u, -s + u, -s - u, s - u];
    for i in 0..4 {
        let (p, q) = (corners[i], corners[(i + 1) % 4]);
        quad(out, [a + p, b + p, b + q, a + q], c);
    }
    quad(out, [a + corners[0], a + corners[1], a + corners[2], a + corners[3]], c);
    quad(out, [b + corners[3], b + corners[2], b + corners[1], b + corners[0]], c);
}

/// 格子并在一起的外轮廓（BlockClusterOutline）：每条棱只在四周格子是 1 或 3 个、或者斜对着 2 个时画；共线的接起来。
pub fn cluster(cells: &Set<IVec3>) -> Vec<(IVec3, usize, i32)> {
    // (轴, 另两个坐标) → 这根线上哪些单位段
    let mut runs: Map<(usize, i32, i32), Vec<i32>> = Map::default();
    for &c in cells {
        for a in 0..3 {
            let (u, v) = ((a + 1) % 3, (a + 2) % 3);
            for (du, dv) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let mut corner = c;
                corner[u] += du;
                corner[v] += dv;
                let around = [(1, 1), (0, 1), (1, 0), (0, 0)].map(|(su, sv)| {
                    let mut q = corner;
                    q[u] -= su;
                    q[v] -= sv;
                    q
                });
                let has = around.map(|q| cells.contains(&q));
                // 只让第一个有的格子出这条棱
                if around[has.iter().position(|&h| h).unwrap()] != c {
                    continue;
                }
                let on = match has.iter().filter(|h| **h).count() {
                    1 | 3 => true,
                    2 => has[0] == has[3],
                    _ => false,
                };
                if on {
                    runs.entry((a, corner[u], corner[v])).or_default().push(c[a]);
                }
            }
        }
    }
    let mut out = Vec::new();
    for ((a, cu, cv), mut ks) in runs {
        ks.sort_unstable();
        ks.dedup();
        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
        let mut i = 0;
        while i < ks.len() {
            let mut j = i;
            while j + 1 < ks.len() && ks[j + 1] == ks[j] + 1 {
                j += 1;
            }
            let mut start = IVec3::ZERO;
            start[a] = ks[i];
            start[u] = cu;
            start[v] = cv;
            out.push((start, a, ks[j] - ks[i] + 1));
            i = j + 1;
        }
    }
    out
}

fn axis_vec(a: usize) -> Vec3 {
    let mut v = Vec3::ZERO;
    v[a] = 1.0;
    v
}

/// 一个盒子的 12 条棱。
fn box_lines(out: &mut Verts, lo: DVec3, hi: DVec3, cam: DVec3, c: [f32; 4]) {
    let (lo, hi) = ((lo - cam).as_vec3(), (hi - cam).as_vec3());
    let p = |x: bool, y: bool, z: bool| Vec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z });
    for i in 0..4 {
        let (s, t) = (i & 1 != 0, i & 2 != 0);
        line(out, p(false, s, t), p(true, s, t), STROKE, c);
        line(out, p(s, false, t), p(s, true, t), STROKE, c);
        line(out, p(s, t, false), p(s, t, true), STROKE, c);
    }
}

/// 一个盒子的六个面（renderBoundingBox）。
fn box_faces(out: &mut Verts, lo: DVec3, hi: DVec3, cam: DVec3, c: [f32; 4]) {
    let (lo, hi) = ((lo - cam).as_vec3(), (hi - cam).as_vec3());
    let p = |x: bool, y: bool, z: bool| Vec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z });
    let (f, t) = (false, true);
    for q in [
        [p(f, t, f), p(t, t, f), p(t, f, f), p(f, f, f)],
        [p(t, t, t), p(f, t, t), p(f, f, t), p(t, f, t)],
        [p(t, t, f), p(t, t, t), p(t, f, t), p(t, f, f)],
        [p(f, t, t), p(f, t, f), p(f, f, f), p(f, f, t)],
        [p(f, t, t), p(t, t, t), p(t, t, f), p(f, t, f)],
        [p(f, f, f), p(t, f, f), p(t, f, t), p(f, f, t)],
    ] {
        quad(out, q, c);
    }
}

fn argb(c: u32) -> [f32; 4] {
    let [r, g, b] = rgb(c);
    [r, g, b, ((c >> 24) & 255) as f32 / 255.0]
}

/// 世界里的全部。cam = 相机位置，look = 视线（阵列旁边的字朝着相机），light(格子) = 那格的 (天光, 方块光)。
pub fn world(out: &mut Verts, eff: &Eff, cfg: &Config, cam: DVec3, look: Vec3, light: &dyn Fn(IVec3) -> [f32; 2], mut gui: Option<&mut Gui>) {
    if eff.disabled() || !eff.active(cfg) {
        return;
    }
    let pv = &eff.preview;
    // 预览方块（showBlockPreview、maxRenderVolume、maxRenderDistance）
    if cfg.preview && !pv.skipped {
        const SCALE: f32 = 1.0078125;
        for d in &pv.done {
            let (Some(color), Some(id)) = (d.color(), d.shown()) else { continue };
            if (d.op.pos.as_dvec3() + 0.5).distance(cam) > cfg.max_distance {
                continue;
            }
            let m = Mat4::from_translation((d.op.pos.as_dvec3() - cam).as_vec3() - Vec3::splat((SCALE - 1.0) / 2.0)) * Mat4::from_scale(Vec3::splat(SCALE));
            let (a, b) = (out.solid.len(), out.glass.len());
            crate::live::block(out, id, d.op.pos, m, light(d.op.pos), 0.0);
            let [r, g, bl] = rgb(color);
            for v in out.solid[a..].iter_mut().chain(&mut out.glass[b..]) {
                v.color[0] *= r;
                v.color[1] *= g;
                v.color[2] *= bl;
            }
        }
    }
    // 同色格子的轮廓
    for (color, segs) in &pv.outlines {
        let c = { let [r, g, b] = rgb(*color); [r, g, b, 1.0] };
        for &(start, a, len) in segs {
            let s = (start.as_dvec3() - cam).as_vec3();
            line(out, s, s + axis_vec(a) * len as f32, STROKE, c);
        }
    }
    // 点过的格子的外框（深灰）
    if let Some((lo, hi)) = pv.bounds {
        box_lines(out, lo.as_dvec3(), (hi + 1).as_dvec3(), cam, argb(0xFF40_4040));
    }
    // 图案
    if !eff.pattern.enabled {
        return;
    }
    let white = [1.0, 1.0, 1.0, 1.0];
    let plane = argb(0x4800_0000);
    let side_plane = argb(0x7000_0000);
    for t in &eff.pattern.transformers {
        match t {
            Transformer::Mirror { position, axis, size, .. } => {
                let p = DVec3::from(*position);
                let r = *size as f64;
                let i = axis.i();
                let mut lo = p - r;
                let mut hi = p + r;
                lo[i] = p[i];
                hi[i] = p[i];
                let (l, h) = ((lo - cam).as_vec3(), (hi - cam).as_vec3());
                let q = match axis {
                    Axis::X => [Vec3::new(l.x, l.y, l.z), Vec3::new(l.x, l.y, h.z), Vec3::new(l.x, h.y, h.z), Vec3::new(l.x, h.y, l.z)],
                    Axis::Y => [Vec3::new(h.x, l.y, h.z), Vec3::new(l.x, l.y, h.z), Vec3::new(l.x, l.y, l.z), Vec3::new(h.x, l.y, l.z)],
                    Axis::Z => [Vec3::new(h.x, l.y, l.z), Vec3::new(l.x, l.y, l.z), Vec3::new(l.x, h.y, l.z), Vec3::new(h.x, h.y, l.z)],
                };
                quad(out, q, plane);
                for a in [Axis::X, Axis::Y, Axis::Z].into_iter().filter(|a| a != axis) {
                    let mut s = p;
                    let mut e = p;
                    s[a.i()] -= r;
                    e[a.i()] += r;
                    line(out, (s - cam).as_vec3(), (e - cam).as_vec3(), STROKE, white);
                }
                box_faces(out, p - r, p + r, cam, argb(0x8C00_0000));
            }
            Transformer::Array { offset, count, .. } => {
                let off = IVec3::from(*offset);
                let label = format!("({}, {}, {})", off.x, off.y, off.z);
                for &pos in &pv.hits {
                    let c = pos.as_dvec3() + 0.5;
                    for i in 0..*count {
                        let v1 = c + (off * i).as_dvec3();
                        let v2 = c + (off * (i + 1)).as_dvec3();
                        line(out, (v1 - cam).as_vec3(), (v2 - cam).as_vec3(), STROKE, white);
                        if let Some(g) = gui.as_deref_mut() {
                            label3d(out, g, &label, ((v1 + v2) / 2.0 - cam).as_vec3(), look);
                        }
                    }
                }
            }
            Transformer::Radial { position, axis, slices, radius, length, .. } => {
                let c0 = DVec3::from(*position);
                let i = axis.i();
                let (r, len) = (*radius as f64, *length as f64);
                let along = |v: DVec3, k: f64| {
                    let mut o = v;
                    o[i] += k;
                    o
                };
                let ring = |ang: f64| {
                    let (u, v) = ((i + 1) % 3, (i + 2) % 3);
                    // 原版：X 轴绕 → (y, z)；Y → (x, z)；Z → (x, y)
                    let (a, b) = match axis {
                        Axis::X => (1, 2),
                        Axis::Y => (0, 2),
                        Axis::Z => (0, 1),
                    };
                    let _ = (u, v);
                    let mut p = c0;
                    p[a] += r * ang.cos();
                    p[b] += r * ang.sin();
                    p
                };
                let rel = |v: DVec3| (v - cam).as_vec3();
                // 每一刀一面
                for k in 0..*slices {
                    let p1 = ring(std::f64::consts::TAU / *slices as f64 * k as f64);
                    radial_plane(out, c0, p1, len, i, cam, plane);
                }
                let c1 = along(c0, len);
                let c2 = along(c0, -len);
                let n = 8 * radius.max(&1);
                for k in 0..n {
                    let a1 = std::f64::consts::TAU / n as f64 * k as f64;
                    let a2 = std::f64::consts::TAU / n as f64 * (k + 1) as f64;
                    let (p10, p20) = (ring(a1), ring(a2));
                    radial_plane(out, p10, p20, len, i, cam, plane);
                    let (p1a, p1b, p2a, p2b) = (along(p10, len), along(p10, -len), along(p20, len), along(p20, -len));
                    quad(out, [rel(c1), rel(p1a), rel(p2a), rel(c1)], side_plane);
                    quad(out, [rel(c2), rel(p1b), rel(p2b), rel(c2)], side_plane);
                    line(out, rel(p10), rel(p20), STROKE, white);
                    line(out, rel(p1a), rel(p2a), STROKE, white);
                    line(out, rel(p1b), rel(p2b), STROKE, white);
                }
                line(out, rel(along(c0, -len)), rel(along(c0, len)), STROKE, white);
                for a in (0..3).filter(|&a| a != i) {
                    for c in [c0, c1, c2] {
                        let mut s = c;
                        let mut e = c;
                        s[a] -= r;
                        e[a] += r;
                        line(out, rel(s), rel(e), STROKE, white);
                    }
                }
            }
            Transformer::Randomizer { .. } => {}
        }
    }
}

/// renderRadialPlane：从 pos1 到 pos2 的那块面，沿轴两头各伸 length。
fn radial_plane(out: &mut Verts, p1: DVec3, p2: DVec3, len: f64, i: usize, cam: DVec3, c: [f32; 4]) {
    let mut a = p1;
    let mut b = p2;
    a[i] -= len;
    b[i] -= len;
    let mut a2 = p1;
    let mut b2 = p2;
    a2[i] += len;
    b2[i] += len;
    let r = |v: DVec3| (v - cam).as_vec3();
    quad(out, [r(a), r(b), r(b2), r(a2)], c);
}

/// 朝着相机的一行字（0.025 缩放，全亮）。
fn label3d(out: &mut Verts, gui: &mut Gui, s: &str, at: Vec3, look: Vec3) {
    let fwd = look.normalize_or(Vec3::Z);
    let right = fwd.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(fwd);
    let k = 0.025;
    let m = Mat4::from_cols((right * k).extend(0.0), (-up * k).extend(0.0), (-fwd).extend(0.0), at.extend(1.0));
    let w = gui.text_width(s);
    let mut cv = Canvas::new(1.0, gui.atlas.white);
    gui.text(&mut cv, s, -(w / 2.0).floor(), 0.0, 0xFFFF_FFFF, false);
    let normal = (-fwd).to_array();
    for v in cv.verts {
        out.solid.push(EntityVertex {
            pos: m.transform_point3(Vec3::new(v.pos[0], v.pos[1], 0.0)).to_array(),
            uv: [v.uv[0] / gfx::ATLAS[0] as f32, v.uv[1] / gfx::ATLAS[1] as f32],
            normal,
            color: v.color,
            light: [1.0, 1.0],
            info: [3, 0, 2, 0],
        });
    }
}

// ---------------- 右下角提示框 ----------------

/// 提示框里的一块（GroupEntry 的子项，从下往上摞）。
enum Part {
    Items(u32, Vec<(world::BlockId, u32)>),
    Text(String, u32),
    Pairs(Vec<(String, String)>),
    Icon(String),
}

impl Part {
    fn size(&self, gui: &mut Gui) -> (f32, f32) {
        match self {
            Part::Items(_, it) => ((it.len().min(9) * 18) as f32 - 4.0 + 20.0, (it.len().div_ceil(9) * 18) as f32),
            Part::Text(s, _) => (gui.text_width(s) + 20.0, 10.0),
            Part::Pairs(rows) => {
                let sp = gui.text_width(" ");
                let w = rows.iter().map(|(a, b)| gui.text_width(a) + gui.text_width(b)).fold(0.0, f32::max) + sp;
                (w + 20.0, rows.len() as f32 * 10.0)
            }
            Part::Icon(_) => (38.0, 18.0),
        }
    }
}

fn parts(gui: &mut Gui, t: &Tip) -> Vec<Part> {
    let mut v = Vec::new();
    for (key, color, items) in &t.body.items {
        v.push(Part::Items(*color, items.clone()));
        v.push(Part::Text(gui.tr(&format!("effortless.build.summary.{key}")), *color));
    }
    if let Some(n) = t.body.note {
        v.push(Part::Text(gui.tr(n), 0xAAAAAA));
    }
    v.push(Part::Pairs(t.body.rows.iter().map(|(a, b)| (gui.tr(a), gui.tr(b))).collect()));
    v.push(Part::Icon(format!("effortless/mode/{}", t.body.icon.name())));
    v
}

/// renderGuiOverlay：右下角从下往上；优先级小的在下面，同优先级后来的在下面。
pub fn hud(gui: &mut Gui, cv: &mut Canvas, eff: &Eff, pt: f32) {
    let (sw, sh) = gui.size;
    let mut y = sh - 8.0;
    let mut order: Vec<&Tip> = eff.tips.iter().collect();
    order.sort_by_key(|t| t.priority);
    for t in order {
        let ps = parts(gui, t);
        let sizes: Vec<(f32, f32)> = ps.iter().map(|p| p.size(gui)).collect();
        let w = sizes.iter().map(|s| s.0).fold(0.0, f32::max);
        let h: f32 = sizes.iter().map(|s| s.1).sum();
        let removal = t.left as f32 - pt;
        let appear = t.alive as f32 + pt;
        let fading = t.left < TIP_FADE || t.alive < TIP_FADE;
        let alpha = if fading { (t.left as f32 / 10.0).min(t.alive as f32 / 10.0).clamp(0.0, 1.0) } else { 1.0 };
        let mut dx = 0.0;
        if removal < 10.0 {
            let k = 1.0 - (removal / 10.0).clamp(0.0, 1.0);
            dx += w * k * k;
        }
        if appear < 10.0 {
            let k = 1.0 - (appear / 10.0).clamp(0.0, 1.0);
            dx += w * k * k;
        }
        let x = (sw - w + dx - 1.0).floor();
        let a = ((0.95 * 0.8 * alpha) * 255.0) as u32;
        cv.fill(x, y - h - 8.0, x + w, y, a << 24);
        let old = cv.alpha;
        cv.alpha = alpha.max(0.02);
        let mut base = y - 4.0;
        for (p, (_, ph)) in ps.iter().zip(&sizes) {
            let px = x + 10.0;
            match p {
                Part::Items(color, items) => {
                    let rows = items.len().div_ceil(9) as f32;
                    for (k, &(id, n)) in items.iter().enumerate() {
                        let (i, j) = ((k % 9) as f32, (k / 9) as f32);
                        let (ix, iy) = (px + i * 18.0, base + j * 18.0 - 18.0 * rows);
                        gui.item(cv, sim::item::Stack::new(id, 1), ix, iy, 0.0);
                        let s = n.to_string();
                        let tw = gui.text_width(&s);
                        gui.text(cv, &s, ix + 19.0 - 2.0 - tw, iy + 9.0, 0xFF00_0000 | color, true);
                    }
                }
                Part::Text(s, color) => {
                    gui.text(cv, s, px, base - 9.0, 0xFF00_0000 | color, true);
                }
                Part::Pairs(rows) => {
                    let cw = w - 20.0;
                    let mut top = base + 1.0;
                    for (l, r) in rows.iter().rev() {
                        top -= 10.0;
                        gui.text(cv, l, px, top, 0xFFFF_FFFF, true);
                        let rw = gui.text_width(r);
                        gui.text(cv, r, px + cw - rw, top, 0xFFFF_AA00, true);
                    }
                }
                Part::Icon(name) => {
                    if let Some(r) = gui.tex(name) {
                        cv.blit(r, px, base - 18.0, 16.0, 16.0);
                    }
                }
            }
            base -= ph;
        }
        cv.alpha = old;
        y -= h + 8.0 + 10.0;
    }
}
