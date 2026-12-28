//! 平滑字体（cc_sable_control 的 `cc_system_devices:smooth_zh`，ttf 9 号）。一个字一张图，第一次用到才画
//! （[`modapi::client::texture`]），名字是 `<缩放的位>/<码点>`。

use ab_glyph::{Font, FontRef, Glyph, PxScale, ScaleFont};
use modapi::client::texture::NativeImage;
use std::sync::OnceLock;

pub fn font() -> &'static FontRef<'static> {
    static F: OnceLock<FontRef<'static>> = OnceLock::new();
    F.get_or_init(|| FontRef::try_from_slice(include_bytes!("../../assets/cc_system_devices/font/cc_system_smooth_cjk.ttf")).expect("平滑字体坏了"))
}

fn sized(c: char, scale: f32) -> Glyph {
    font().glyph_id(c).with_scale(PxScale::from(9.0 * scale))
}

/// 一个字：贴图的名字；左边距、基线上方多高、宽、高（屏幕像素），空白的字宽是 0；往前走多少（界面像素）。
pub struct Char {
    pub texture: String,
    pub left: f32,
    pub top: f32,
    pub w: i32,
    pub h: i32,
    pub advance: f32,
}

/// `scale` 是界面缩放：照屏幕像素画，字才清楚。
pub fn char(c: char, scale: f32) -> Char {
    let g = sized(c, scale);
    let advance = font().as_scaled(g.scale).h_advance(g.id) / scale;
    let (mut left, mut top, mut w, mut h) = (0.0, 0.0, 0, 0);
    if let Some(o) = font().outline_glyph(g) {
        let b = o.px_bounds();
        (left, top, w, h) = (b.min.x, b.min.y, b.width().ceil() as i32, b.height().ceil() as i32);
    }
    Char { texture: format!("{}:{}/{}", crate::MOD.id, scale.to_bits(), c as u32), left, top, w, h, advance }
}

/// 按名字画一个字，白的，覆盖率写在透明度里。
pub fn texture(name: &str, _: &dyn Fn(&str) -> Option<NativeImage>) -> Option<NativeImage> {
    let (scale, c) = name.split_once('/')?;
    let (scale, c) = (f32::from_bits(scale.parse().ok()?), char::from_u32(c.parse().ok()?)?);
    let o = font().outline_glyph(sized(c, scale))?;
    let b = o.px_bounds();
    let (width, height) = (b.width().ceil() as u32, b.height().ceil() as u32);
    let mut pixels = [255, 255, 255, 0].repeat((width * height) as usize);
    o.draw(|x, y, a| {
        if x < width && y < height {
            pixels[((y * width + x) * 4 + 3) as usize] = (a.clamp(0.0, 1.0) * 255.0) as u8;
        }
    });
    Some(NativeImage { width, height, pixels })
}
