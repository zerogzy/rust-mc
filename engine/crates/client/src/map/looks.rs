//! 地图上每种方块的样子：顶面、南面的平均颜色，形状，发不发光。进世界后第一次要画地图时算一次。

use std::sync::Arc;
use world::blocks::{Box6, flag};
use world::visual::{BIG, Look, Quad, mflag, qflag, visuals};
use world::{AIR, BlockId, branch, reg};

pub const EMPTY: u8 = 0;
pub const SOLID: u8 = 1;
pub const WATER: u8 = 2;
/// 花草：盖住下面 40%。
pub const PLANT: u8 = 3;
/// 玻璃：盖住下面 25%。
pub const GLASS: u8 = 4;

/// 一个面的颜色（线性）= plain + tinted × 当地气候颜色。
#[derive(Clone, Copy, Default)]
pub struct Face {
    pub plain: [f32; 3],
    pub tinted: [f32; 3],
}

#[derive(Clone, Copy, Default)]
pub struct Of {
    pub kind: u8,
    /// 跟着哪种气候颜色变：0 不变 1 草 2 树叶 3 水。
    pub climate: u8,
    pub wet: bool,
    /// shapes 的下标，0 = 整格。
    pub shape: u16,
    pub emission: f32,
    pub top: Face,
    pub side: Face,
}

pub struct Looks {
    pub of: Vec<Of>,
    pub shapes: Vec<&'static [Box6]>,
}

pub fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn rgb(c: u32) -> [f32; 3] {
    [c & 255, c >> 8 & 255, c >> 16 & 255].map(|v| linear(v as f32 / 255.0))
}

type Layers = Arc<Vec<Vec<u8>>>;

struct Textures {
    small: Layers,
    big: Layers,
    lut: [f32; 256],
}

impl Textures {
    /// 贴图上一块的平均颜色（按不透明度加权）和平均不透明度。
    fn average(&self, layer: u32, uv: [f32; 4]) -> ([f32; 3], f32) {
        let (list, n) = if layer & BIG != 0 { (&self.big, 64usize) } else { (&self.small, 16) };
        let Some(px) = list.get((layer & !BIG) as usize) else { return ([0.5; 3], 1.0) };
        let lo = |v: f32| ((v * n as f32 + 0.01).floor().max(0.0) as usize).min(n - 1);
        let hi = |v: f32, l: usize| ((v * n as f32 - 0.01).ceil().max(0.0) as usize).clamp(l + 1, n);
        let (x0, y0) = (lo(uv[0].min(uv[2])), lo(uv[1].min(uv[3])));
        let (x1, y1) = (hi(uv[0].max(uv[2]), x0), hi(uv[1].max(uv[3]), y0));
        let (mut c, mut a) = ([0.0; 3], 0.0);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = &px[(y * n + x) * 4..][..4];
                let w = p[3] as f32 / 255.0;
                (0..3).for_each(|i| c[i] += self.lut[p[i] as usize] * w);
                a += w;
            }
        }
        (if a > 0.0 { c.map(|v| v / a) } else { [0.0; 3] }, a / ((x1 - x0) * (y1 - y0)) as f32)
    }
}

const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

fn material(t: &Textures, id: u16) -> (Face, u8) {
    let m = &visuals().materials[id as usize];
    let climate = (m.flags >> mflag::CLIMATE & 3) as u8;
    if m.base == u32::MAX {
        return (Face { plain: m.tint, ..Default::default() }, climate);
    }
    let mut f = Face::default();
    let mut add = |c: [f32; 3], w: f32, tinted: bool| {
        for i in 0..3 {
            f.plain[i] *= 1.0 - w;
            f.tinted[i] *= 1.0 - w;
            match (tinted, climate) {
                (true, 1..) => f.tinted[i] += c[i] * w,
                (true, 0) => f.plain[i] += c[i] * m.tint[i] * w,
                _ => f.plain[i] += c[i] * w,
            }
        }
    };
    add(t.average(m.base, WHOLE).0, 1.0, m.flags & mflag::TINT_BASE != 0);
    if m.overlay != u32::MAX {
        let (c, a) = t.average(m.overlay, WHOLE);
        add(c, a, m.flags & mflag::TINT_OVER != 0);
    }
    (f, climate)
}

/// 朝某个方向的那些四边形，按面积平均。dir = None 时全部算上。
fn quads(t: &Textures, list: &[&Quad], dir: Option<usize>) -> Option<(Face, u8)> {
    let (mut f, mut sum, mut climate) = (Face::default(), 0.0, 0);
    for q in list {
        let s = |a: usize, b: usize| glam::Vec3::from(q.pos[a]) - glam::Vec3::from(q.pos[b]);
        let n = s(1, 0).cross(s(2, 0));
        let facing = match dir {
            Some(d) => n.dot(glam::Vec3::from(world::blocks::DIR_VEC[d].map(|v| v as f32))),
            None => n.length(),
        };
        if facing <= 1e-5 {
            continue;
        }
        let (lo, hi) = q.uv.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(a, b), u| ([a[0].min(u[0]), a[1].min(u[1])], [b[0].max(u[0]), b[1].max(u[1])]));
        let (c, a) = t.average(q.layer, [lo[0], lo[1], hi[0], hi[1]]);
        let w = facing * a;
        let k = (q.flags >> qflag::CLIMATE & 3) as u8;
        let tint = rgb(q.tint);
        for i in 0..3 {
            if k != 0 { f.tinted[i] += c[i] * w } else { f.plain[i] += c[i] * tint[i] * w }
        }
        climate = climate.max(k);
        sum += w;
    }
    (sum > 0.0).then(|| (Face { plain: f.plain.map(|v| v / sum), tinted: f.tinted.map(|v| v / sum) }, climate))
}

impl Looks {
    pub fn new(small: Layers, big: Layers) -> Self {
        let t = Textures { small, big, lut: std::array::from_fn(|i| linear(i as f32 / 255.0)) };
        let (r, vis) = (reg(), visuals());
        let mut shapes: Vec<&'static [Box6]> = vec![&[]];
        let mut index = std::collections::HashMap::new();
        let mut of = Vec::with_capacity(r.states.len());
        for id in 0..r.states.len() as BlockId {
            let (st, b) = (r.state(id), r.block(id));
            let mut o = Of { emission: st.light as f32 / 15.0, wet: st.water(), ..Default::default() };
            let look = vis.look(id);
            // 圆枝干借原木的颜色
            let seen = branch::of(id).and_then(|b| r.default_of(&format!("{}_log", branch::WOODS[b.wood as usize].0))).map_or(look, |log| vis.look(log));
            let faces = match seen {
                Look::Cube(c) => Some([material(&t, c.list[0].1[2]), material(&t, c.list[0].1[4])]),
                Look::Parts { parts, .. } => {
                    let list: Vec<&Quad> = parts.iter().flat_map(|p| &vis.models[p.list[0].1 as usize]).map(|e| &vis.quads[e.quad as usize]).collect();
                    quads(&t, &list, None).map(|all| [2, 4].map(|d| quads(&t, &list, Some(d)).unwrap_or(all)))
                }
                _ => None,
            };
            let faces = faces.unwrap_or_else(|| {
                let (layer, tint) = vis.particle[id as usize];
                let (c, tint) = (t.average(layer, WHOLE).0, rgb(tint));
                [(Face { plain: std::array::from_fn(|i| c[i] * tint[i]), ..Default::default() }, 0); 2]
            });
            o.top = faces[0].0;
            o.side = faces[1].0;
            o.climate = faces[0].1.max(faces[1].1);
            let is = |list: &[&str]| list.iter().any(|c| b.is(c));
            let boxes: &'static [Box6] = r.outline(id);
            o.kind = if st.water() && is(&["LiquidBlock", "BubbleColumnBlock", "KelpBlock", "KelpPlantBlock", "SeagrassBlock", "TallSeagrassBlock"]) {
                WATER
            } else if st.lava() {
                SOLID
            } else if id == AIR || st.flag(flag::INVISIBLE) || b.name == "tripwire" {
                EMPTY
            } else if r.collision(id).is_empty() && is(&["VegetationBlock", "BushBlock", "VineBlock", "GrowingPlantBlock", "WebBlock", "BaseFireBlock", "MultifaceBlock", "HangingRootsBlock", "SporeBlossomBlock", "BaseCoralPlantTypeBlock"]) {
                PLANT
            } else if b.name.contains("glass") {
                GLASS
            } else if boxes.is_empty() && matches!(look, Look::None) {
                EMPTY
            } else {
                SOLID
            };
            if o.kind == WATER {
                // 水的颜色直接是气候里的水色
                (o.top, o.climate) = (Face { plain: [0.0; 3], tinted: [1.0; 3] }, 3);
            }
            if o.kind == SOLID && !boxes.is_empty() && boxes != [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] && !st.flag(flag::SOLID_RENDER) {
                o.shape = *index.entry(st.outline).or_insert_with(|| {
                    shapes.push(boxes);
                    shapes.len() as u16 - 1
                });
            }
            of.push(o);
        }
        Self { of, shapes }
    }
}
