//! 一帧的界面绘制列表：坐标用原版的 GUI 坐标（屏幕像素 / GUI 缩放），颜色是 ARGB（sRGB 数值，和原版一样）。

use super::atlas::Rect;
use gfx::GuiVertex;

pub struct Canvas {
    pub verts: Vec<GuiVertex>,
    /// GUI 缩放（原版 Window.calculateScale）。
    pub scale: f32,
    pub white: Rect,
    /// 裁剪框（屏幕像素 x0 y0 x1 y1）；列表和滚动文字用。
    clip: Option<[f32; 4]>,
    /// 旋转 / 缩放（屏幕像素）；标题画面的大字和标语、模组的画图变换用。转过的不受裁剪框管。
    pub xf: Option<glam::Affine2>,
    /// 整体透明度（标题画面淡入）。
    pub alpha: f32,
    /// 斜体字：上边、下边各往右挪多少（屏幕像素）。
    pub slant: [f32; 2],
    /// 画地图图块时是层号 + 1，平时 0（图集），−1 是图集、只加亮。
    pub layer: f32,
}

pub fn argb(c: u32) -> [f32; 4] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, ((c >> 24) & 255) as f32 / 255.0]
}

/// 原版 Window.calculateScale(max, false)：在宽 ≥ 320、高 ≥ 240 的前提下取最大整数倍，不超过 max（0 = 不限）。
pub fn gui_scale(max: u32, w: u32, h: u32) -> u32 {
    let mut i = 1;
    while i != max && i < w && i < h && w / (i + 1) >= 320 && h / (i + 1) >= 240 {
        i += 1;
    }
    i
}

impl Canvas {
    pub fn new(scale: f32, white: Rect) -> Self {
        Self { verts: Vec::new(), scale, white, clip: None, xf: None, alpha: 1.0, slant: [0.0; 2], layer: 0.0 }
    }

    /// 缩小裁剪框（GUI 坐标），返回原来的，用完交给 unclip。
    pub fn clip(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) -> Option<[f32; 4]> {
        let s = self.scale;
        let old = self.clip;
        let o = old.unwrap_or([f32::MIN, f32::MIN, f32::MAX, f32::MAX]);
        self.clip = Some([o[0].max(x0 * s), o[1].max(y0 * s), o[2].min(x1 * s), o[3].min(y1 * s)]);
        old
    }

    pub fn unclip(&mut self, old: Option<[f32; 4]>) {
        self.clip = old;
    }

    /// 屏幕像素坐标的四边形（uv 是图集纹素坐标）。
    #[allow(clippy::too_many_arguments)]
    pub fn quad_px(&mut self, mut x0: f32, mut y0: f32, mut x1: f32, mut y1: f32, mut u0: f32, mut v0: f32, mut u1: f32, mut v1: f32, mut c: [f32; 4]) {
        c[3] *= self.alpha;
        let mut xf = self.xf;
        if let Some(k) = self.clip {
            // 没转过的先变换再裁；转过的不裁
            match xf.filter(|m| m.matrix2.x_axis.y == 0.0 && m.matrix2.y_axis.x == 0.0) {
                Some(m) => {
                    let (a, b) = (m.transform_point2(glam::Vec2::new(x0, y0)), m.transform_point2(glam::Vec2::new(x1, y1)));
                    (x0, y0, x1, y1) = (a.x, a.y, b.x, b.y);
                    xf = None;
                }
                None if xf.is_some() => return self.quad_free([x0, y0, x1, y1], [u0, v0, u1, v1], c),
                None => {}
            }
            let (w, h) = (x1 - x0, y1 - y0);
            let (nx0, ny0, nx1, ny1) = (x0.max(k[0]), y0.max(k[1]), x1.min(k[2]), y1.min(k[3]));
            if nx1 <= nx0 || ny1 <= ny0 {
                return;
            }
            let (du, dv) = ((u1 - u0) / w, (v1 - v0) / h);
            (u1, v1) = (u0 + (nx1 - x0) * du, v0 + (ny1 - y0) * dv);
            (u0, v0) = (u0 + (nx0 - x0) * du, v0 + (ny0 - y0) * dv);
            (x0, y0, x1, y1) = (nx0, ny0, nx1, ny1);
        }
        let old = std::mem::replace(&mut self.xf, xf);
        self.quad_free([x0, y0, x1, y1], [u0, v0, u1, v1], c);
        self.xf = old;
    }

    /// 不管裁剪框，带着变换画。
    fn quad_free(&mut self, [x0, y0, x1, y1]: [f32; 4], [u0, v0, u1, v1]: [f32; 4], c: [f32; 4]) {
        let (xf, layer) = (self.xf, self.layer);
        let v = |x: f32, y: f32, u: f32, w: f32| GuiVertex { pos: xf.map_or([x, y], |m| m.transform_point2(glam::Vec2::new(x, y)).to_array()), uv: [u, w], color: c, layer };
        let [s, t] = self.slant;
        let (a, b, cc, d) = (v(x0 + s, y0, u0, v0), v(x1 + s, y0, u1, v0), v(x1 + t, y1, u1, v1), v(x0 + t, y1, u0, v1));
        self.verts.extend_from_slice(&[a, b, cc, cc, d, a]);
    }

    /// GUI 坐标的四边形，贴图取 r 里 (u, v) 起 (uw, vh) 大小的一块（纹素）。
    #[allow(clippy::too_many_arguments)]
    pub fn blit_sub(&mut self, r: Rect, x: f32, y: f32, w: f32, h: f32, u: f32, v: f32, uw: f32, vh: f32, c: u32) {
        if r.w == 0 {
            return; // 图标这一帧还没画好（Icons 有每帧的限量）
        }
        let s = self.scale;
        let (u0, v0) = (r.x as f32 + u, r.y as f32 + v);
        self.quad_px(x * s, y * s, (x + w) * s, (y + h) * s, u0, v0, u0 + uw, v0 + vh, argb(c));
    }

    /// 整张图画到 (x, y, w, h)。
    pub fn blit(&mut self, r: Rect, x: f32, y: f32, w: f32, h: f32) {
        self.blit_sub(r, x, y, w, h, 0.0, 0.0, r.w as f32, r.h as f32, 0xFFFF_FFFF);
    }

    pub fn blit_c(&mut self, r: Rect, x: f32, y: f32, w: f32, h: f32, c: u32) {
        self.blit_sub(r, x, y, w, h, 0.0, 0.0, r.w as f32, r.h as f32, c);
    }

    /// 原版 GuiGraphics.fill（ARGB）。
    pub fn fill(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: u32) {
        let w = self.white;
        let s = self.scale;
        self.quad_px(x0 * s, y0 * s, x1 * s, y1 * s, w.x as f32 + 0.5, w.y as f32 + 0.5, w.x as f32 + 0.5, w.y as f32 + 0.5, argb(c));
    }

    /// 平铺：每块画成 tw × th（GUI 像素）；oy = 图案往上滚了多少。
    #[allow(clippy::too_many_arguments)]
    pub fn tile(&mut self, r: Rect, x: f32, y: f32, w: f32, h: f32, tw: f32, th: f32, oy: f32) {
        let old = self.clip(x, y, x + w, y + h);
        let mut yy = y - oy.rem_euclid(th);
        while yy < y + h {
            let mut xx = x;
            while xx < x + w {
                self.blit(r, xx, yy, tw, th);
                xx += tw;
            }
            yy += th;
        }
        self.unclip(old);
    }

    /// 任意四边形的纯色块（GUI 坐标，顺序围一圈）；轮盘的扇形用。不管裁剪框。
    pub fn poly(&mut self, p: [(f32, f32); 4], c: u32) {
        let w = self.white;
        let s = self.scale;
        let (u, v) = (w.x as f32 + 0.5, w.y as f32 + 0.5);
        let mut col = argb(c);
        col[3] *= self.alpha;
        let (xf, layer) = (self.xf, self.layer);
        let at = |(x, y): (f32, f32)| GuiVertex { pos: xf.map_or([x * s, y * s], |m| m.transform_point2(glam::Vec2::new(x * s, y * s)).to_array()), uv: [u, v], color: col, layer };
        let q = p.map(at);
        self.verts.extend_from_slice(&[q[0], q[1], q[2], q[2], q[3], q[0]]);
    }

    /// 原版 fillGradient：上下两种颜色（竖直渐变）。
    pub fn gradient(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, top: u32, bottom: u32) {
        let w = self.white;
        let s = self.scale;
        let (u, v) = (w.x as f32 + 0.5, w.y as f32 + 0.5);
        let (t, b) = (argb(top), argb(bottom));
        let p = |x: f32, y: f32, c: [f32; 4]| GuiVertex { pos: [x * s, y * s], uv: [u, v], color: c, layer: 0.0 };
        let (a, bb, c, d) = (p(x0, y0, t), p(x1, y0, t), p(x1, y1, b), p(x0, y1, b));
        self.verts.extend_from_slice(&[a, bb, c, c, d, a]);
    }

    /// 九宫格（原版 gui.mcmeta 的 nine_slice）：边框 border 个纹素不拉伸，中间平铺（这里拉伸；原版 stretch_inner=false 时是平铺）。
    #[allow(clippy::too_many_arguments)]
    pub fn nine_slice(&mut self, r: Rect, x: f32, y: f32, w: f32, h: f32, border: [f32; 4], c: u32, stretch: bool) {
        let [l, t, rr, b] = border;
        let (tw, th) = (r.w as f32, r.h as f32);
        let xs = [x, x + l, x + w - rr, x + w];
        let ys = [y, y + t, y + h - b, y + h];
        let us = [0.0, l, tw - rr, tw];
        let vs = [0.0, t, th - b, th];
        for j in 0..3 {
            for i in 0..3 {
                let (dw, dh) = (xs[i + 1] - xs[i], ys[j + 1] - ys[j]);
                let (sw, sh) = (us[i + 1] - us[i], vs[j + 1] - vs[j]);
                if dw <= 0.0 || dh <= 0.0 || sw <= 0.0 || sh <= 0.0 {
                    continue;
                }
                if stretch {
                    self.blit_sub(r, xs[i], ys[j], dw, dh, us[i], vs[j], sw, sh, c);
                    continue;
                }
                // 中间部分平铺。
                let mut yy = ys[j];
                while yy < ys[j + 1] - 1e-3 {
                    let hh = (ys[j + 1] - yy).min(if j == 1 { sh } else { dh });
                    let mut xx = xs[i];
                    while xx < xs[i + 1] - 1e-3 {
                        let ww = (xs[i + 1] - xx).min(if i == 1 { sw } else { dw });
                        let (fw, fh) = (if i == 1 { ww } else { sw }, if j == 1 { hh } else { sh });
                        self.blit_sub(r, xx, yy, ww, hh, us[i], vs[j], fw, fh, c);
                        xx += ww;
                    }
                    yy += hh;
                }
            }
        }
    }
}
