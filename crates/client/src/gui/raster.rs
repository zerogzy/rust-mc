//! 移植 Horizon 833aa39ae crates/horizon-client/src/item_render.rs 的 Glint::uv，
//! 改为在预览图光栅化时从界面缓存取样，时钟和着色器共用。
//! 很小的 CPU 光栅器：把贴了图的三角形画进一张 RGBA8 图（带深度、最近点采样；不透明的 alpha < 0.1 丢掉，半透明的按原版混合）。
//! 界面里的方块图标（原版用 3D 正交投影画）和物品栏里的玩家预览都用它先画成图，再当图集里的一张图贴。
//! 颜色在 sRGB 数值上乘（原版 GUI 也是）。

/// 预览和实体着色器的附魔坐标一致；皮肤大图里的鞘翅用原始的模型坐标。
pub fn foil<'a>(images: &'a [Vec<u8>; 2], tri: &[gfx::EntityVertex]) -> Option<(&'a [u8], [[f32; 2]; 3])> {
    let kind = tri[0].info[2] >> 8 & 3;
    if kind == 0 { return None; }
    let armor = kind == 2;
    let uv = [0, 1, 2].map(|i| {
        let e = &tri[i];
        if kind == 3 {
            [e.info[2] >> 10 & 2047, e.info[2] >> 21].map(|x| (x as f32 - 1024.0) / 4096.0)
        } else if !armor && e.info[0] == 3 {
            [e.info[1] & 65535, e.info[1] >> 16].map(|x| x as f32 / 65535.0 * 0.5)
        } else if armor && e.info[0] == 0 {
            [(e.info[1] & 65535) as f32 / 64.0 * 0.16, (e.info[1] >> 16) as f32 / 32.0 * 0.16]
        } else if armor {
            [e.uv[0] * 0.16, e.uv[1] * 0.32]
        } else {
            // 物品数组一层 16 像素，大图 64 像素；同一把剑在手里和格子里按相同密度采样。
            let scale = if e.info[0] == 1 { 0.125 } else { 0.5 };
            e.uv.map(|x| x * scale)
        }
    });
    Some((&images[armor as usize], uv))
}

pub struct Texture<'a> {
    pub w: u32,
    pub h: u32,
    /// RGBA8，sRGB 数值。
    pub px: &'a [u8],
}

#[derive(Clone, Copy)]
pub struct V {
    /// 屏幕像素坐标（y 向下）和深度（越大越近）。
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// 贴图坐标（0..1）。
    pub u: f32,
    pub v: f32,
    /// 乘到颜色上的系数（明暗 × 染色）。
    pub c: [f32; 3],
}

#[test]
fn glint_item_uv_matches_icon_and_preserves_large_textures() {
    let images = [Vec::new(), Vec::new()];
    let mut v = gfx::EntityVertex::skin([0.0; 3], [1.0, 0.5], [0.0; 3]);
    for (source, width) in [(1, 16.0), (2, 64.0)] {
        v.info = [source, 0, 257, 1];
        let expected = [8.0 * width / 1024.0, 4.0 * width / 1024.0];
        assert_eq!(foil(&images, &[v; 3]).unwrap().1, [expected; 3]);
    }
    v.info = [3, 65535, 257, 0];
    assert_eq!(foil(&images, &[v; 3]).unwrap().1, [[0.5, 0.0]; 3]);
}

#[test]
fn glint_armor_uv_is_independent_of_skin_sheet_and_masked() {
    let images = [vec![0; 128 * 128 * 4], vec![255; 128 * 128 * 4]];
    let mut wing = gfx::EntityVertex::skin([0.0; 3], [0.75, 0.25], [0.0; 3]);
    wing.info = [0, 32 | (16 << 16), 512 | 1, 0];
    let tri = [wing; 3];
    let shine = foil(&images, &tri);
    assert_eq!(shine.unwrap().1, [[0.08, 0.08]; 3]);
    let mut r = Canvas::new(2, 1);
    let t = Texture { w: 2, h: 1, px: &[0, 0, 0, 255, 0, 0, 0, 0] };
    let p = |x, y| V { x, y, z: 1.0, u: x / 2.0, v: 0.0, c: [1.0; 3] };
    r.tri_foil(&t, p(0.0, 0.0), p(4.0, 0.0), p(0.0, 2.0), false, shine);
    assert_eq!(r.px, [143, 143, 143, 255, 0, 0, 0, 0]);
}

pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
    depth: Vec<f32>,
    offset: Option<[f32; 2]>,
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Self {
        Self { w, h, px: vec![0; (w * h * 4) as usize], depth: vec![f32::NEG_INFINITY; (w * h) as usize], offset: None }
    }

    pub fn tri(&mut self, t: &Texture, a: V, b: V, c: V, blend: bool) {
        self.tri_foil(t, a, b, c, blend, None);
    }

    pub fn tri_foil(&mut self, t: &Texture, a: V, b: V, c: V, blend: bool, foil: Option<(&[u8], [[f32; 2]; 3])>) {
        let foil = foil.map(|(tex, uv)| {
            let offset = *self.offset.get_or_insert_with(|| {
                let ticks = gfx::gui::glint_ticks();
                [ticks % 110_000.0 / 110_000.0, ticks % 30_000.0 / 30_000.0]
            });
            (tex, uv, offset)
        });
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area.abs() < 1e-9 {
            return;
        }
        let minx = a.x.min(b.x).min(c.x).floor().max(0.0) as i32;
        let maxx = a.x.max(b.x).max(c.x).ceil().min(self.w as f32) as i32;
        let miny = a.y.min(b.y).min(c.y).floor().max(0.0) as i32;
        let maxy = a.y.max(b.y).max(c.y).ceil().min(self.h as f32) as i32;
        for y in miny..maxy {
            for x in minx..maxx {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((b.x - px) * (c.y - py) - (b.y - py) * (c.x - px)) / area;
                let w1 = ((c.x - px) * (a.y - py) - (c.y - py) * (a.x - px)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = a.z * w0 + b.z * w1 + c.z * w2;
                let di = (y as u32 * self.w + x as u32) as usize;
                if z < self.depth[di] {
                    continue;
                }
                let u = a.u * w0 + b.u * w1 + c.u * w2;
                let v = a.v * w0 + b.v * w1 + c.v * w2;
                let tx = ((u * t.w as f32).floor() as i32).clamp(0, t.w as i32 - 1) as u32;
                let ty = ((v * t.h as f32).floor() as i32).clamp(0, t.h as i32 - 1) as u32;
                let s = ((ty * t.w + tx) * 4) as usize;
                let alpha = t.px[s + 3];
                if alpha < if blend { 1 } else { 26 } {
                    continue;
                }
                self.depth[di] = z;
                let d = di * 4;
                let sa = if blend { alpha as f32 / 255.0 } else { 1.0 };
                let da = self.px[d + 3] as f32 / 255.0 * (1.0 - sa);
                let shine = foil.map_or([0.0; 3], |(tex, uv, offset)| {
                    let (sin, cos) = (std::f32::consts::PI / 18.0).sin_cos();
                    let [u, v] = [0, 1].map(|k| uv[0][k] * w0 + uv[1][k] * w1 + uv[2][k] * w2);
                    let x = (u * cos - v * sin - offset[0]) * 128.0 - 0.5;
                    let y = (u * sin + v * cos + offset[1]) * 128.0 - 0.5;
                    let (i, j) = (x.floor() as i32, y.floor() as i32);
                    let (dx, dy) = (x - x.floor(), y - y.floor());
                    std::array::from_fn(|k| {
                        let at = |x: i32, y: i32| tex[(((y & 127) * 128 + (x & 127)) * 4) as usize + k] as f32;
                        let row = |y| at(i, y) * (1.0 - dx) + at(i + 1, y) * dx;
                        let g = (row(j) * (1.0 - dy) + row(j + 1) * dy) * 0.75;
                        g * g / 255.0
                    })
                });
                for k in 0..3 {
                    let col = a.c[k] * w0 + b.c[k] * w1 + c.c[k] * w2;
                    let v = ((t.px[s + k] as f32 * col + shine[k]) * sa + self.px[d + k] as f32 * da) / (sa + da);
                    self.px[d + k] = v.round().clamp(0.0, 255.0) as u8;
                }
                self.px[d + 3] = ((sa + da) * 255.0).round() as u8;
            }
        }
    }

    pub fn quad(&mut self, t: &Texture, v: [V; 4], blend: bool) {
        self.tri(t, v[0], v[1], v[2], blend);
        self.tri(t, v[2], v[3], v[0], blend);
    }
}
