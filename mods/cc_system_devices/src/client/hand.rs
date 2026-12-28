//! 拿在手上的 CC 口袋电脑（PocketItemRenderer + ItemMapLikeRenderer，加 cc_sable_control 的 PocketItemRendererMixin 中文叠加）。
//! 原版每帧用四边形画边框、底边、灯、终端；这里在 CPU 上拼成一张图放进界面图集（终端变了才重拼），手上画一块。

use std::collections::HashMap;
use std::sync::Mutex;

use glam::{Mat4, Vec3};

use crate::gui::Gui;
use crate::gui::atlas::Rect;
use computer::term::{Term, colour_of, decode_pair};

const BORDER: i32 = 12;
const MARGIN: i32 = 2;
const LIGHT_HEIGHT: i32 = 8;
/// 拼图放大几倍（汉字清楚些）。
const K: i32 = 2;

struct Img {
    w: i32,
    h: i32,
    px: Vec<u8>,
}

impl Img {
    fn new(w: i32, h: i32) -> Self {
        Self { w, h, px: vec![0; (w * h * 4) as usize] }
    }

    /// 混一个像素（src 是 RGBA，非预乘）。
    fn put(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || c[3] == 0 {
            return;
        }
        let i = ((y * self.w + x) * 4) as usize;
        let a = c[3] as u32;
        for k in 0..3 {
            self.px[i + k] = ((c[k] as u32 * a + self.px[i + k] as u32 * (255 - a)) / 255) as u8;
        }
        self.px[i + 3] = (a + self.px[i + 3] as u32 * (255 - a) / 255) as u8;
    }

    /// 实心块（逻辑坐标，已按 K 放大）。
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: u32) {
        let c = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255];
        for yy in y * K..(y + h) * K {
            for xx in x * K..(x + w) * K {
                self.put(xx, yy, c);
            }
        }
    }

    /// 贴图的一块（u, v, uw, vh 纹素）画到 (x, y)，乘上颜色。
    #[allow(clippy::too_many_arguments)]
    fn blit(&mut self, t: &assets::Rgba, x: i32, y: i32, u: i32, v: i32, uw: i32, vh: i32, tint: u32) {
        let m = [(tint >> 16) & 255, (tint >> 8) & 255, tint & 255];
        for j in 0..vh {
            for i in 0..uw {
                let (su, sv) = (u + i, v + j);
                if su < 0 || sv < 0 || su >= t.width as i32 || sv >= t.height as i32 {
                    continue;
                }
                let s = ((sv * t.width as i32 + su) * 4) as usize;
                let c = [(t.pixels[s] as u32 * m[0] / 255) as u8, (t.pixels[s + 1] as u32 * m[1] / 255) as u8, (t.pixels[s + 2] as u32 * m[2] / 255) as u8, t.pixels[s + 3]];
                for dy in 0..K {
                    for dx in 0..K {
                        self.put((x + i) * K + dx, (y + j) * K + dy, c);
                    }
                }
            }
        }
    }

    /// 平铺（SpriteRenderer.blitTiled）：把 (u, v, uw, vh) 铺满 (x, y, w, h)。
    #[allow(clippy::too_many_arguments)]
    fn tiled(&mut self, t: &assets::Rgba, x: i32, y: i32, w: i32, h: i32, u: i32, v: i32, uw: i32, vh: i32) {
        let mut yy = 0;
        while yy < h {
            let hh = vh.min(h - yy);
            let mut xx = 0;
            while xx < w {
                let ww = uw.min(w - xx);
                self.blit(t, x + xx, y + yy, u, v, ww, hh, 0xFFFFFF);
                xx += ww;
            }
            yy += hh;
        }
    }
}

struct Tex {
    font: assets::Rgba,
    border: assets::Rgba,
    bottom: assets::Rgba,
}

struct Slot {
    rect: Rect,
    key: (u32, u64, bool),
}

static STATE: Mutex<(Option<Tex>, Option<Slot>)> = Mutex::new((None, None));

fn rgb(term: &Term, i: u8) -> u32 {
    term.render_colour(i)
}

/// 拼一张口袋电脑的图（原点在 (-BORDER, -BORDER)）。
fn paint(t: &Tex, out: Option<&computer::Out>, blink: bool) -> Img {
    let (tw, th) = out.map_or(computer::Kind::Pocket.size(), |o| (o.term.w, o.term.h));
    let (w, h) = (tw as i32 * 6 + MARGIN * 2, th as i32 * 9 + MARGIN * 2);
    let mut img = Img::new((w + BORDER * 2) * K, (h + BORDER + 20) * K);
    let (ox, oy) = (BORDER, BORDER);
    // renderBorder：上、左、右用边框（九宫格 12），底下换成 pocket_bottom（左右 12）
    let b = &t.border;
    img.blit(b, 0, 0, 0, 0, 12, 12, 0xFFFFFF);
    img.tiled(b, ox, 0, w, 12, 12, 0, 12, 12);
    img.blit(b, ox + w, 0, 24, 0, 12, 12, 0xFFFFFF);
    img.tiled(b, 0, oy, 12, h, 0, 12, 12, 12);
    img.tiled(b, ox + w, oy, 12, h, 24, 12, 12, 12);
    let bt = &t.bottom;
    img.blit(bt, 0, oy + h, 0, 0, 12, 20, 0xFFFFFF);
    img.tiled(bt, ox, oy + h, w, 20, 12, 0, 12, 20);
    img.blit(bt, ox + w, oy + h, 24, 0, 12, 20, 0xFFFFFF);
    // renderLight：没装升级 = Colour.BLACK
    img.fill(ox + w - LIGHT_HEIGHT * 2, oy + h + BORDER / 2, LIGHT_HEIGHT * 2, LIGHT_HEIGHT, 0x111111);
    let Some(o) = out else {
        img.fill(ox, oy, w, h, 0x111111);
        return img;
    };
    let term = &o.term;
    let (x0, y0) = (ox + MARGIN, oy + MARGIN);
    // drawTerminal：底色（含四边边距）、字、光标
    for r in 0..th {
        let ys = if r == 0 { y0 - MARGIN } else { y0 + r as i32 * 9 };
        let ye = if r == th - 1 { y0 + th as i32 * 9 + MARGIN } else { y0 + (r as i32 + 1) * 9 };
        for c in 0..tw {
            let i = r * tw + c;
            let xs = if c == 0 { x0 - MARGIN } else { x0 + c as i32 * 6 };
            let xe = if c == tw - 1 { x0 + tw as i32 * 6 + MARGIN } else { x0 + (c as i32 + 1) * 6 };
            img.fill(xs, ys, xe - xs, ye - ys, rgb(term, 15 - colour_of(term.bgs[i], 0)));
        }
    }
    let ch = |img: &mut Img, x: i32, y: i32, c: u8, col: u32| {
        if c != 0 && c != b' ' {
            img.blit(&t.font, x, y, 1 + (c % 16) as i32 * 8, 1 + (c / 16) as i32 * 11, 6, 9, col);
        }
    };
    for r in 0..th {
        for c in 0..tw {
            let i = r * tw + c;
            ch(&mut img, x0 + c as i32 * 6, y0 + r as i32 * 9, term.text[i], rgb(term, 15 - colour_of(term.fgs[i], 0)));
        }
    }
    if term.cursor_visible() && blink {
        ch(&mut img, x0 + term.cx * 6, y0 + term.cy * 9, b'_', rgb(term, 15 - term.fg));
    }
    // UnicodeTerminalOverlayRenderer.draw：12×9 的底，字太宽就缩小，居中
    let glyphs: HashMap<u8, &String> = o.glyphs.iter().map(|(k, v)| (*k, v)).collect();
    for r in 0..th {
        let mut c = 0;
        while c < tw {
            let i = r * tw + c;
            let (text, two) = match (c + 1 < tw).then(|| decode_pair(term.text[i], term.text[i + 1])).flatten() {
                Some(ch) => (Some(ch.to_string()), true),
                None => match glyphs.get(&term.text[i]) {
                    Some(t) => (Some((*t).clone()), c + 1 < tw && term.text[i + 1] == b' '),
                    None => (None, false),
                },
            };
            if let Some(s) = text.filter(|s| !s.is_empty()) {
                let (cx, cy) = (x0 + c as i32 * 6, y0 + r as i32 * 9);
                img.fill(cx, cy, 12, 9, rgb(term, 15 - colour_of(term.bgs[i], 0)));
                glyph_text(&mut img, &s, cx, cy, rgb(term, 15 - colour_of(term.fgs[i], 15)));
                if two {
                    c += 1;
                }
            }
            c += 1;
        }
    }
    img
}

/// 用平滑字体把一串字画进 12×9 的格子（drawSmoothGlyph）。
fn glyph_text(img: &mut Img, s: &str, cx: i32, cy: i32, col: u32) {
    use ab_glyph::{Font, ScaleFont};
    let f = crate::home::cc::font();
    let px = ab_glyph::PxScale::from(9.0 * K as f32);
    let sf = f.as_scaled(px);
    let ids: Vec<_> = s.chars().map(|c| f.glyph_id(c)).collect();
    let width = (ids.iter().map(|&g| sf.h_advance(g)).sum::<f32>() / K as f32).ceil().max(1.0);
    let scale = (12.0 / width).min(1.0);
    let (offx, offy) = ((12.0 - width * scale) * 0.5, (9.0 - 9.0 * scale) * 0.5);
    let mut pen = 0.0;
    let c = [(col >> 16) as u8, (col >> 8) as u8, col as u8];
    for g in ids {
        let adv = sf.h_advance(g);
        let pos = ab_glyph::point(pen, 7.0 * K as f32);
        if let Some(o) = f.outline_glyph(g.with_scale_and_position(ab_glyph::PxScale::from(9.0 * K as f32 * scale), ab_glyph::point(pos.x * scale, pos.y * scale))) {
            let bb = o.px_bounds();
            let (bx, by) = ((cx as f32 + offx) * K as f32 + bb.min.x, (cy as f32 + offy) * K as f32 + bb.min.y);
            o.draw(|x, y, a| img.put(bx as i32 + x as i32, by as i32 + y as i32, [c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8]));
        }
        pen += adv;
    }
}

fn quad(out: &mut Vec<gfx::EntityVertex>, p: [Vec3; 4], uv: [[f32; 2]; 4], n: Vec3, light: [f32; 2]) {
    for i in [0, 1, 2, 2, 3, 0] {
        out.push(gfx::EntityVertex { pos: p[i].to_array(), uv: uv[i], normal: n.to_array(), color: [1.0; 4], light, info: [3, 0, 2, 1] });
    }
}

/// renderItem：m = ItemMapLikeRenderer 摆好的手上位置。
pub fn in_hand(out: &mut Vec<gfx::EntityVertex>, gui: &mut Gui, lv: &sim::level::Level, tag: u32, m: Mat4, to_world: &Mat4) {
    let id = match sim::tech::item_data(tag) {
        Some(sim::tech::ItemData::Computer { id, .. }) => Some(*id),
        _ => None,
    };
    let o = id.and_then(|i| lv.cc_out(i));
    let blink = (lv.time / 8) % 2 == 0;
    let mut st = STATE.lock().unwrap();
    if st.0.is_none() {
        let (Some(font), Some(border), Some(bottom)) = (gui.texture_pixels("cc/gui/term_font"), gui.texture_pixels("cc/gui/border_advanced"), gui.texture_pixels("cc/gui/pocket_bottom_advanced")) else { return };
        st.0 = Some(Tex { font, border, bottom });
    }
    let key = (id.unwrap_or(u32::MAX), o.as_ref().map_or(0, |o| o.version), blink && o.as_ref().is_some_and(|o| o.term.cursor_visible()));
    let (tw, th) = o.as_ref().map_or(computer::Kind::Pocket.size(), |o| (o.term.w, o.term.h));
    let (w, h) = ((tw * 6) as f32 + 4.0, (th * 9) as f32 + 4.0);
    let (iw, ih) = ((w as i32 + BORDER * 2) * K, (h as i32 + BORDER + 20) * K);
    let need = st.1.as_ref().is_none_or(|s| s.key != key || s.rect.w as i32 != iw || s.rect.h as i32 != ih);
    if need {
        let img = paint(st.0.as_ref().unwrap(), o.as_ref(), key.2);
        let rect = match st.1.as_ref() {
            Some(s) if s.rect.w as i32 == iw && s.rect.h as i32 == ih => {
                gui.atlas.update(s.rect, img.px);
                s.rect
            }
            _ => gui.atlas.add_raw(iw as u32, ih as u32, img.px),
        };
        if rect.w == 0 {
            return;
        }
        st.1 = Some(Slot { rect, key });
    }
    let r = st.1.as_ref().unwrap().rect;
    let n = to_world.transform_vector3(m.transform_vector3(Vec3::NEG_Z)).normalize_or_zero();
    let s = 0.75 / (w + BORDER as f32 * 2.0).max(h + BORDER as f32 * 2.0 + LIGHT_HEIGHT as f32);
    let m = m * Mat4::from_rotation_y(std::f32::consts::PI) * Mat4::from_rotation_z(std::f32::consts::PI) * Mat4::from_scale(Vec3::splat(0.5)) * Mat4::from_scale(Vec3::new(s, s, -1.0)) * Mat4::from_translation(Vec3::new(-0.5 * w, -0.5 * h, 0.0));
    let at = |x: f32, y: f32| m.transform_point3(Vec3::new(x, y, 0.0));
    let (x0, y0, x1, y1) = (-(BORDER as f32), -(BORDER as f32), w + BORDER as f32, h + 20.0);
    let [k, kv] = gfx::ATLAS.map(|n| 1.0 / n as f32);
    let (u0, v0, u1, v1) = (r.x as f32 * k, r.y as f32 * kv, (r.x + r.w) as f32 * k, (r.y + r.h) as f32 * kv);
    // 终端是满亮度画的（FULL_BRIGHT_LIGHTMAP）
    quad(out, [at(x0, y1), at(x1, y1), at(x1, y0), at(x0, y0)], [[u0, v1], [u1, v1], [u1, v0], [u0, v0]], n, [1.0, 1.0]);
}
