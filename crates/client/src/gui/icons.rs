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
use crate::inventory::Stack;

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
        crate::cloth::set_textures(self.big.clone());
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

    /// 模组按内容选模型的（规格 mod-item-models）：按选出来的样子单独存一格。
    pub fn modded(&mut self, s: &Stack, look: &modapi::client::item_model::ItemLook, scale: u32, atlas: &mut Atlas) -> Rect {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.id.hash(&mut h);
        for p in &look.parts {
            (p.model, p.tints, p.fill.to_bits()).hash(&mut h);
        }
        look.tints.hash(&mut h);
        for (s, m) in &look.shown {
            (s.id, s.tag, &s.data, m.to_cols_array().map(f32::to_bits)).hash(&mut h);
        }
        let s = s.clone();
        self.cached(h.finish() | 1 << 63, scale, atlas, &|me: &Self, n| match blockitem::paint_stack(&s, false, blockitem::At::Gui) {
            Some(p) => me.render_look(&p, n),
            None => Canvas::new(n, n).px,
        })
    }

    /// 模组按内容现拼四边形的（旗帜的图案）：按画出来的东西单独存一格。
    pub fn special(&mut self, s: &Stack, m: &modapi::client::special_model::SpecialModel, scale: u32, atlas: &mut Atlas) -> Rect {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (s.id, m.base.0).hash(&mut h);
        for l in &m.layers {
            (l.texture.0, l.color).hash(&mut h);
        }
        let s = s.clone();
        let draw = |me: &Self, n| {
            let p = blockitem::paint_stack(&s, false, blockitem::At::Gui)?;
            // 不看世界里用的格子有没有空
            let own = blockitem::special_quads(m, |_| crate::cloth::CLOTH);
            Some(me.render_with(&blockitem::Paint { own, ..p }, n, crate::modworld::layered_image(m)))
        };
        self.cached(h.finish() | 1 << 63, scale, atlas, &|me: &Self, n| draw(me, n).unwrap_or_else(|| Canvas::new(n, n).px))
    }

    /// 样子跟着带的数据走的物品（沉浸工程的岩芯样本）：按 (编号, 数据的内容) 存一格。
    pub fn by_data(&mut self, s: &Stack, scale: u32, atlas: &mut Atlas) -> Rect {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (s.id, &s.data).hash(&mut h);
        let key = h.finish() & !(1 << 63) | 1 << 62;
        let stack = s.clone();
        self.cached(key, scale, atlas, &|me: &Self, s| match blockitem::paint(&stack, false) {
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
        self.render_look(&blockitem::Paint { foil: 0, look, colors: None, fluids: Vec::new(), shown: Vec::new(), spice: Vec::new(), own: Vec::new() }, s)
    }

    fn render_look(&self, p: &blockitem::Paint, s: u32) -> Vec<u8> {
        self.render_with(p, s, None)
    }

    /// `cloth`：叠好图案的那张图，不在贴图数组里。
    fn render_with(&self, p: &blockitem::Paint, s: u32, cloth: Option<Vec<u8>>) -> Vec<u8> {
        let mut cv = Canvas::new(s, s);
        let look = p.look;
        let sf = s as f32;
        if !look.flat.is_empty() {
            for &(layer, tint) in &look.flat {
                let Some(t) = self.texture(layer) else { continue };
                // 记号色换成这件东西自己的颜色，和拿在手里的一样换
                let tint = if p.spice.is_empty() { tint } else { blockitem::marked_tint(tint, &p.spice) };
                let c = blockitem::recolor_tint(tint, p.colors);
                let v = |x: f32, y: f32| V { x: x * sf, y: y * sf, z: 0.0, u: x, v: y, c };
                cv.quad(&t, [v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 1.0)], true);
            }
            return cv.px;
        }
        let slot = Mat4::from_translation(Vec3::new(sf / 2.0, sf / 2.0, 0.0)) * Mat4::from_scale(Vec3::new(sf, -sf, sf));
        let m = slot * blockitem::display(&look.gui, false);
        let mut mats = vec![m];
        mats.extend(p.shown.iter().map(|x| m * x.2));
        let nms: Vec<glam::Mat3> = mats.iter().map(|m| glam::Mat3::from_mat4(*m).inverse().transpose()).collect();
        let mut glass = Vec::new();
        let fluids: Vec<world::visual::Quad> = p.fluids.iter().flat_map(|&(f, r, t)| blockitem::quads(f).map(move |q| blockitem::fill(q, r, t))).collect();
        let shown = p.shown.iter().enumerate().flat_map(|(i, s)| blockitem::quads(s.0).map(move |q| (q, s.1, 1 + i)));
        let base: Vec<world::visual::Quad> = if !p.own.is_empty() { p.own.clone() } else { blockitem::quads(look).map(|q| if p.spice.is_empty() { *q } else { blockitem::marked(q, &p.spice) }).collect() };
        for (q, colors, k) in base.iter().map(|q| (q, p.colors, 0)).chain(fluids.iter().map(|q| (q, None, 0))).chain(shown) {
            let (m, nm) = (mats[k], nms[k]);
            // 观察者在 +Z 一侧；屏幕 y 向下，所以这里的 y 已经翻过了
            let facing = (nm * Vec3::from(q.normal())).normalize_or_zero();
            if facing.z <= 1e-4 {
                continue;
            }
            let cloth = cloth.as_ref().filter(|_| q.layer & (BIG | crate::cloth::CLOTH) == crate::cloth::CLOTH);
            let Some(t) = cloth.map(|px| Texture { w: 64, h: 64, px }).or_else(|| self.texture(q.layer)) else { continue };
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

#[cfg(test)]
mod tests {
    use super::*;
    use world::visual::{ACCENT_MARK, ItemLook, MAIN_MARK, TINT_MARK};

    /// 平面图标的每一层都换记号色：第 0、1 层用 `colors`，再往后用 `spice`；不是记号的照旧。
    #[test]
    fn flat_icons_recolour_every_layer() {
        let icons = Icons { layers: Arc::new(vec![vec![255; 16 * 16 * 4]]), ..Icons::default() };
        let pixel = |tint: u32| {
            let look = Box::leak(Box::new(ItemLook { flat: vec![(0, tint)], ..ItemLook::default() }));
            let p = blockitem::Paint { foil: 0, look, colors: Some([0x33_EBFF, 0xFF_FFFF]), fluids: Vec::new(), shown: Vec::new(), spice: vec![0xFF_FFFF, 0xFF_FFFF, 0x12_3456], own: Vec::new() };
            icons.render_look(&p, 16)[..4].to_vec()
        };
        assert_eq!(pixel(MAIN_MARK), [0x33, 0xEB, 0xFF, 255], "药水的颜色");
        assert_eq!(pixel(ACCENT_MARK), [255; 4], "瓶身不染");
        assert_eq!(pixel(TINT_MARK + 2 * 0x01_0001), [0x12, 0x34, 0x56, 255]);
        assert_eq!(pixel(0x56_3412), [0x12, 0x34, 0x56, 255], "0xBBGGRR");
    }
}
