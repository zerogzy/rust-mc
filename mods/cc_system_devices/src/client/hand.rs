//! 拿在手上的口袋电脑（`PocketItemRenderer`，加 cc_sable_control 的 `PocketItemRendererMixin` 中文叠加）。
//! 原版每帧用四边形画边框、底边、灯、终端；这里在 CPU 上拼成一张图，终端变了才重拼，引擎照地图的拿法画出来
//! （[`MapLikeItem`]）。

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::OnceLock;

use computer::term::{Term, colour_of, decode_pair};
use modapi::client::map_like::{MapLikeItem, MapPicture};
use modapi::client::texture::NativeImage;
use modapi::{Mat4, Stack, Vec3};

use super::App;
use crate::host::item_state;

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
    fn blit(&mut self, t: &NativeImage, x: i32, y: i32, u: i32, v: i32, uw: i32, vh: i32, tint: u32) {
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
    fn tiled(&mut self, t: &NativeImage, x: i32, y: i32, w: i32, h: i32, u: i32, v: i32, uw: i32, vh: i32) {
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

pub struct Tex {
    font: NativeImage,
    border: NativeImage,
    bottom: NativeImage,
}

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
    let f = super::font::font();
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

/// 手上那台。
pub struct PocketPicture {
    pub app: App,
    pub tex: OnceLock<Tex>,
}

impl PocketPicture {
    /// 屏幕，光标这时画不画。
    fn now(&self, s: &Stack, time: u64) -> (Option<std::sync::Arc<computer::Out>>, bool) {
        let o = item_state(s).0.and_then(|id| self.app.screen(id));
        let cursor = (time / 8) % 2 == 0 && o.as_ref().is_some_and(|o| o.term.cursor_visible());
        (o, cursor)
    }
}

impl MapLikeItem for PocketPicture {
    fn picture(&self, s: &Stack, time: u64) -> Option<MapPicture> {
        let (o, cursor) = self.now(s, time);
        let mut h = DefaultHasher::new();
        (item_state(s).0, o.as_ref().map(|o| (o.version, o.on)), cursor).hash(&mut h);
        let (tw, th) = o.as_ref().map_or(computer::Kind::Pocket.size(), |o| (o.term.w, o.term.h));
        let (w, h2) = ((tw * 6) as f32 + 4.0, (th * 9) as f32 + 4.0);
        let b = BORDER as f32;
        let k = 0.75 / (w + b * 2.0).max(h2 + b * 2.0 + LIGHT_HEIGHT as f32);
        let pose = Mat4::from_rotation_y(std::f32::consts::PI)
            * Mat4::from_rotation_z(std::f32::consts::PI)
            * Mat4::from_scale(Vec3::splat(0.5))
            * Mat4::from_scale(Vec3::new(k, k, -1.0))
            * Mat4::from_translation(Vec3::new(-0.5 * w, -0.5 * h2, 0.0));
        Some(MapPicture { version: h.finish(), pose, rect: [-b, -b, w + b, h2 + 20.0] })
    }

    fn paint(&self, s: &Stack, time: u64, read: &dyn Fn(&str) -> Option<NativeImage>) -> Option<NativeImage> {
        if self.tex.get().is_none() {
            let one = |n: &str| read(&format!("computercraft:textures/gui/{n}.png"));
            let _ = self.tex.set(Tex { font: one("term_font")?, border: one("border_advanced")?, bottom: one("pocket_bottom_advanced")? });
        }
        let (o, cursor) = self.now(s, time);
        let img = paint(self.tex.get()?, o.as_deref(), cursor);
        Some(NativeImage { width: img.w as u32, height: img.h as u32, pixels: img.px })
    }
}
