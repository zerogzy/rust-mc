//! 工程师蓝图上的配方线稿（BlueprintRenderer.BlueprintLines.draw）。
//!
//! 线条和阴影区由导出脚本照 getBlueprintDrawable 按物品贴图像素离线算好（data/ie_blueprint.bin），
//! 这里展开成一段段线（makeQuadLinePainter：宽 width 的白色四边形，POSITION_COLOR_LIGHTMAP）。

use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::sync::LazyLock;

pub struct Lines {
    /// BlueprintLines.textureScale（最大的贴图宽）。
    pub scale: f32,
    /// (x0, y0, x1, y1, 宽)。
    segs: Vec<[f32; 5]>,
}

static ALL: LazyLock<HashMap<String, Lines>> = LazyLock::new(|| {
    let d: &[u8] = include_bytes!("../data/ie_blueprint.bin");
    let mut i = 0;
    let mut u8_ = || {
        i += 1;
        d[i - 1]
    };
    let n = u8_() as usize | (u8_() as usize) << 8;
    let mut out = HashMap::new();
    for _ in 0..n {
        let len = u8_() as usize;
        let name = String::from_utf8((0..len).map(|_| u8_()).collect()).unwrap();
        let scale = (u8_() as u32 | (u8_() as u32) << 8) as f32;
        let nl = (0..4).fold(0usize, |a, k| a | (u8_() as usize) << (8 * k));
        let mut segs = Vec::new();
        for _ in 0..nl {
            let [a, b, c, e] = [u8_(), u8_(), u8_(), u8_()].map(|v| v as f32);
            segs.push([a, b, c, e, 0.2]);
        }
        let ns = u8_() as usize | (u8_() as usize) << 8;
        for _ in 0..ns {
            let (amount, dir) = (u8_() as i32, u8_());
            let np = (0..4).fold(0usize, |a, k| a | (u8_() as usize) << (8 * k));
            for _ in 0..np {
                let (x, y) = (u8_() as f32, u8_() as f32);
                shading(&mut segs, amount, dir, x, y);
            }
        }
        out.insert(name, Lines { scale, segs });
    }
    out
});

/// ShadeStyle.drawShading（dir：0 竖 1 横 2 斜）。
fn shading(segs: &mut Vec<[f32; 5]>, amount: i32, dir: u8, x: f32, y: f32) {
    let mut step = 1.0 / amount as f32;
    let mut offset = step / 2.0;
    if dir == 2 {
        let per_side = amount / 2 + amount % 2;
        step = 1.0 / per_side as f32;
        offset = if amount % 2 == 0 { step / 2.0 } else { step };
    }
    let w = 0.1;
    for i in 0..amount {
        let fi = i as f32;
        match dir {
            0 => segs.push([x + offset + step * fi, y, x + offset + step * fi, y + 1.0, w]),
            1 => segs.push([x, y + offset + step * fi, x + 1.0, y + offset + step * fi, w]),
            _ => {
                let h = (i / 2) as f32;
                if i == amount - 1 && amount % 2 == 1 {
                    segs.push([x, y + 1.0, x + 1.0, y, w]);
                } else if i % 2 == 0 {
                    segs.push([x, y + offset + step * h, x + offset + step * h, y, w]);
                } else {
                    segs.push([x + 1.0 - offset - step * h, y + 1.0, x + 1.0, y + 1.0 - offset - step * h, w]);
                }
            }
        }
    }
}

/// 这个产物的线稿。
pub fn get(item: &str) -> Option<&'static Lines> {
    ALL.get(item)
}

impl Lines {
    /// draw：m = 线稿平面（x 右、y 下，单位是贴图像素）→ 相对相机。
    pub fn draw(&self, out: &mut Vec<gfx::EntityVertex>, m: &Mat4, light: [f32; 2]) {
        for &[x0, y0, x1, y1, w] in &self.segs {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let len = (dx * dx + dy * dy).sqrt();
            if len == 0.0 {
                continue;
            }
            let (ox, oy) = (-dy / len * w, dx / len * w);
            let p = [(x0 + ox, y0 + oy), (x1 + ox, y1 + oy), (x1 - ox, y1 - oy), (x0 - ox, y0 - oy)].map(|(a, b)| m.transform_point3(Vec3::new(a, b, 0.0)));
            crate::home::draw::quad(out, p, [[0.0; 2]; 4], [1.0; 4], light, [4, 0, 1, 0]);
        }
    }
}
