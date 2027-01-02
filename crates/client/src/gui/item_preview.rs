//! 界面里转着看的物品（精妙背包的物品展示页，照它的 `RotatablePreviewWidget`、`ItemDisplayPreview`）：用 CPU 光栅器画成图再贴上。

use super::Gui;
use super::atlas::Rect;
use super::raster::{Canvas, Texture, V};
use crate::blockitem;
use glam::{Mat4, Vec3};
use modapi::Stack;

/// 边长 `side`、物品大小 `size` 都是屏幕像素；`rot` 是 [绕 x, 绕 y]，度。同一个 `id` 边长不变时用同一格。
pub fn image(g: &mut Gui, id: &str, s: &Stack, side: f32, size: f32, rot: [f32; 2]) -> Option<Rect> {
    let paint = blockitem::paint_stack(s, false, blockitem::At::Gui)?;
    let px = side as u32;
    if px == 0 {
        return None;
    }
    let m = Mat4::from_translation(Vec3::new(px as f32 / 2.0, px as f32 / 2.0, 0.0))
        * Mat4::from_rotation_x(-rot[0].to_radians())
        * Mat4::from_rotation_y(rot[1].to_radians())
        * Mat4::from_scale(Vec3::new(size, -size, size))
        * Mat4::from_translation(Vec3::splat(-0.5));
    let mut verts = blockitem::Verts::default();
    blockitem::emit_paint(&mut verts, &paint, &m, &Mat4::IDENTITY, [1.0, 1.0], false);
    // ITEM_DISPLAY_PREVIEW 的两盏灯
    let l0 = Vec3::new(-0.65, 0.25, 0.8).normalize();
    let l1 = Vec3::new(-0.15, 0.05, 1.0).normalize();
    let mut r = Canvas::new(px, px);
    let solid = verts.solid.len();
    verts.solid.append(&mut verts.glass);
    for (k, tri) in verts.solid.chunks_exact(3).enumerate() {
        let n = Vec3::from(tri[0].normal).normalize_or_zero();
        let bri = ((l0.dot(n).max(0.0) + l1.dot(n).max(0.0)) * 0.6 + 0.4).min(1.0);
        let vs: Vec<V> = tri.iter().map(|e| V { x: e.pos[0], y: e.pos[1], z: e.pos[2], u: e.uv[0], v: e.uv[1], c: [bri * e.color[0], bri * e.color[1], bri * e.color[2]] }).collect();
        if tri[0].info[0] == 3 {
            let Some((px, uv)) = crate::cloth::locate([0, 1, 2].map(|i| tri[i].uv)) else { continue };
            let v = |i: usize| V { u: uv[i][0], v: uv[i][1], ..vs[i] };
            r.tri_foil(&Texture { w: 64, h: 64, px: &px }, v(0), v(1), v(2), false, super::raster::foil(&g.glint, tri));
            continue;
        }
        let layer = tri[0].info[1] | if tri[0].info[0] == 2 { world::visual::BIG } else { 0 };
        if let Some(tex) = g.icons.texture(layer) {
            let foil = super::raster::foil(&g.glint, tri);
            r.tri_foil(&tex, vs[0], vs[1], vs[2], k * 3 >= solid, foil);
        }
    }
    if let Some(&(w, rect)) = g.previews.get(id)
        && w == px
    {
        g.atlas.update(rect, r.px);
        return Some(rect);
    }
    let rect = g.atlas.add_raw(px, px, r.px);
    g.previews.insert(id.to_owned(), (px, rect));
    Some(rect)
}
