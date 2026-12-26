//! 界面里的物品图标（原版交互参考 7.3、7.5、7.6）：原版先把物品用正交投影画进“物品图集”（每格 16 × GUI 缩放 像素），再 1:1 贴到屏幕上。
//! 这里用 CPU 光栅器画同样的东西：按 display.gui 摆，格子空间 diag(S, −S, S)，
//! ITEMS_3D 两盏灯（已换算到格子空间）：亮度 = min(1, (max(0,L0·N) + max(0,L1·N)) × 0.6 + 0.4)；平面物品直接贴图。
//!
//! 图标有近千个，图集里只留固定数量的格子，不够时换掉最久没用的。

use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::sync::Arc;
use world::BlockId;
use world::visual::{BIG, qflag, visuals};

use super::atlas::{Atlas, Rect};
use super::raster::{Canvas, Texture, V};
use crate::blockitem;

const L0: Vec3 = Vec3::new(-0.933_439, -0.262_695, -0.244_300);
const L1: Vec3 = Vec3::new(-0.103_571, -0.976_607, 0.188_446);
/// 图标最多占图集这么多行像素（JEI 的列表、书签加上物品栏，一屏最多三四百个）。
const ROWS: u32 = 1200;
/// 一帧里新画图标最多花这么久、这么多字节（上传缓冲只有 8 MB），剩下的下一帧接着画。
const BUDGET: std::time::Duration = std::time::Duration::from_millis(3);
const BYTES: u32 = 4 << 20;
/// 空着的格子的 key（真的 key 不会全是 1）。
const FREE: u64 = u64::MAX;

struct Slot {
    /// 物品编号 | 样子 << 16（Visuals::frame）；背包再带上 tag（颜色、储罐） << 32。
    key: u64,
    rect: Rect,
    used: u64,
}

#[derive(Default)]
pub struct Icons {
    /// 方块贴图数组的 CPU 副本（每层开头是 16×16 RGBA8）和 64×64 的大图。
    layers: Arc<Vec<Vec<u8>>>,
    big: Arc<Vec<Vec<u8>>>,
    /// 图标边长（像素）→ 格子。
    slots: HashMap<u32, Vec<Slot>>,
    clock: u64,
    /// 这一帧已经新画了多久、多少字节。
    spent: std::time::Duration,
    bytes: u32,
}

impl Icons {
    /// 贴图换了：画过的图标都要重画，格子留着用（图集只进不出）。
    pub fn set_textures(&mut self, layers: Vec<Vec<u8>>, big: Vec<Vec<u8>>) {
        (self.layers, self.big) = (layers.into(), big.into());
        for x in self.slots.values_mut().flatten() {
            (x.key, x.used) = (FREE, 0);
        }
    }

    /// 地图也要用的那份贴图。
    pub fn textures(&self) -> [Arc<Vec<Vec<u8>>>; 2] {
        [self.layers.clone(), self.big.clone()]
    }

    /// 新的一帧。
    pub fn frame(&mut self) {
        (self.spent, self.bytes) = Default::default();
    }

    pub fn texture(&self, layer: u32) -> Option<Texture<'_>> {
        let (list, n) = if layer & BIG != 0 { (&self.big, 64) } else { (&self.layers, 16) };
        list.get((layer & !BIG) as usize).map(|px| Texture { w: n, h: n, px })
    }

    /// 某个物品在 GUI 缩放 scale 下的图标（大小 16·scale 的方图）。
    pub fn item(&mut self, id: BlockId, scale: u32, atlas: &mut Atlas) -> Rect {
        self.item_as(id, visuals().frame(id), scale, atlas)
    }

    /// alt = visuals().alts 的下标 + 1，0 = 平常的样子。
    pub fn item_as(&mut self, id: BlockId, alt: u32, scale: u32, atlas: &mut Atlas) -> Rect {
        self.cached(id as u64 | (alt as u64) << 16, scale, atlas, &|me: &Self, s| me.render(id, alt, s))
    }

    /// 精妙背包：颜色、储罐每个背包不一样，按样子单独存一格。
    pub fn backpack(&mut self, id: BlockId, tag: u32, scale: u32, atlas: &mut Atlas) -> Rect {
        let l = sim::backpack::look(tag);
        let tanks = l.tanks.map(|t| t.map_or(0u64, |(f, r)| 1 + f as u64 * 16 + (r * 10.0) as u64));
        // 正面展示的东西：(编号, 转, 挪) 混成 19 位
        let shown = l.shown.map_or(0u64, |(s, r, z)| {
            let h = (s.id as u64 ^ (s.tag as u64).wrapping_mul(0x9E37_79B9)).wrapping_mul(31).wrapping_add(r as u64 * 33 + (z as i64 + 16) as u64);
            (h ^ h >> 19 ^ h >> 38) & 0x7FFFF | 1
        });
        let key = id as u64 | (tag as u64 >> 20) << 16 | (tanks[0] | tanks[1] << 8) << 28 | shown << 44 | 1 << 63;
        self.cached(key, scale, atlas, &|me: &Self, s| match blockitem::paint(id, tag, false) {
            Some(p) => me.render_look(&p, s),
            None => Canvas::new(s, s).px,
        })
    }

    /// 森罗烧烤调料瓶（每层按调料染色）、串盘（带盘里的串）：样子由 tag 那一包定，包只增不改，按 (编号, tag) 存一格。
    pub fn tagged(&mut self, id: BlockId, tag: u32, scale: u32, atlas: &mut Atlas) -> Rect {
        let key = id as u64 | (tag as u64) << 16 | 1 << 62;
        self.cached(key, scale, atlas, &|me: &Self, s| match blockitem::paint(id, tag, false) {
            Some(p) => me.render_look(&p, s),
            None => Canvas::new(s, s).px,
        })
    }

    fn cached(&mut self, key: u64, scale: u32, atlas: &mut Atlas, draw: &dyn Fn(&Self, u32) -> Vec<u8>) -> Rect {
        let s = 16 * scale;
        self.clock += 1;
        let now = self.clock;
        let list = self.slots.entry(s).or_default();
        if let Some(x) = list.iter_mut().find(|x| x.key == key) {
            x.used = now;
            return x.rect;
        }
        if self.spent > BUDGET || self.bytes + s * s * 4 > BYTES && self.bytes > 0 {
            return Rect::default();
        }
        let t = std::time::Instant::now();
        let px = draw(self, s);
        self.spent += t.elapsed();
        self.bytes += s * s * 4;
        let list = self.slots.get_mut(&s).unwrap();
        // 换过资源包空出来的格子先用
        if let Some(x) = list.iter_mut().find(|x| x.key == FREE) {
            (x.key, x.used) = (key, now);
            atlas.update(x.rect, px);
            return x.rect;
        }
        if list.len() <((ROWS / (s + 1)).max(4) * (super::atlas::WIDTH / (s + 1))).min(512) as usize {
            let rect = atlas.add_raw(s, s, px);
            if rect.w > 0 {
                list.push(Slot { key, rect, used: now });
            }
            return rect;
        }
        let old = list.iter_mut().min_by_key(|x| x.used).unwrap();
        (old.key, old.used) = (key, now);
        atlas.update(old.rect, px);
        old.rect
    }

    /// 把物品画进 s×s 的图。
    fn render(&self, id: BlockId, alt: u32, s: u32) -> Vec<u8> {
        let Some(look) = (if alt > 0 { visuals().alts.get(alt as usize - 1) } else { visuals().item(id) }) else { return Canvas::new(s, s).px };
        self.render_look(&blockitem::Paint { look, colors: None, fluids: Vec::new(), shown: None, spice: Vec::new(), parts: Vec::new(), own: Vec::new() }, s)
    }

    fn render_look(&self, p: &blockitem::Paint, s: u32) -> Vec<u8> {
        let mut cv = Canvas::new(s, s);
        let look = p.look;
        let sf = s as f32;
        if !look.flat.is_empty() {
            for &(layer, tint) in &look.flat {
                let Some(t) = self.texture(layer) else { continue };
                // 记号色换成这件东西自己的颜色（森罗酒馆特调鸡尾酒）
                let tint = match p.colors {
                    Some([c, _]) if tint & 0xFF_FFFF == world::backpack::MAIN_MARK => (c >> 16 & 255) | (c & 0xFF00) | (c & 255) << 16,
                    _ => tint,
                };
                let c = [tint & 255, tint >> 8 & 255, tint >> 16 & 255].map(|v| v as f32 / 255.0);
                let v = |x: f32, y: f32| V { x: x * sf, y: y * sf, z: 0.0, u: x, v: y, c };
                cv.quad(&t, [v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 1.0)], true);
            }
            return cv.px;
        }
        let slot = Mat4::from_translation(Vec3::new(sf / 2.0, sf / 2.0, 0.0)) * Mat4::from_scale(Vec3::new(sf, -sf, sf));
        let m = slot * blockitem::display(&look.gui, false);
        let mut mats = vec![m, m * p.shown.map_or(Mat4::IDENTITY, |s| s.2)];
        mats.extend(p.parts.iter().map(|x| m * x.1));
        let nms: Vec<glam::Mat3> = mats.iter().map(|m| glam::Mat3::from_mat4(*m).inverse().transpose()).collect();
        let parts = p.parts.iter().enumerate().flat_map(|(i, x)| blockitem::quads(x.0).map(move |q| (q, None, 2 + i)));
        let mut glass = Vec::new();
        let fluids: Vec<world::visual::Quad> = p.fluids.iter().flat_map(|&(f, r, t)| blockitem::quads(f).map(move |q| blockitem::fill(q, r, t))).collect();
        let shown = p.shown.iter().flat_map(|s| blockitem::quads(s.0).map(move |q| (q, s.1, 1)));
        let base: Vec<world::visual::Quad> = if !p.own.is_empty() { p.own.clone() } else { blockitem::quads(look).map(|q| if p.spice.is_empty() { *q } else { crate::grilling::spice_quad(q, &p.spice) }).collect() };
        for (q, colors, k) in base.iter().map(|q| (q, p.colors, 0)).chain(fluids.iter().map(|q| (q, None, 0))).chain(shown).chain(parts) {
            let (m, nm) = (mats[k], nms[k]);
            // 观察者在 +Z 一侧；屏幕 y 向下，所以这里的 y 已经翻过了
            let facing = (nm * Vec3::from(q.normal())).normalize_or_zero();
            if facing.z <= 1e-4 {
                continue;
            }
            let Some(t) = self.texture(q.layer) else { continue };
            let n = (nm * Vec3::from(q.shade_normal())).normalize_or_zero();
            let b = if look.side_light { ((L0.dot(n).max(0.0) + L1.dot(n).max(0.0)) * 0.6 + 0.4).min(1.0) } else { 1.0 };
            let c = blockitem::recolor(q, colors).map(|v| v * b);
            let vs: [V; 4] = std::array::from_fn(|i| {
                let p = m.transform_point3(q.pos[i].into());
                V { x: p.x, y: p.y, z: p.z, u: q.uv[i][0], v: q.uv[i][1], c }
            });
            if q.flags & qflag::TRANSLUCENT != 0 {
                glass.push((t, vs));
            } else {
                cv.quad(&t, vs, false);
            }
        }
        let z = |v: &[V; 4]| v.iter().map(|v| v.z).sum::<f32>();
        glass.sort_by(|a, b| z(&a.1).total_cmp(&z(&b.1)));
        for (t, vs) in &glass {
            cv.quad(t, *vs, true);
        }
        cv.px
    }
}
