//! 叠了好几层颜色的贴图（旗帜、盾牌的图案；openspec 变更 vanilla-extra-banners，design.md D3）。
//!
//! 原版一层一层带透明度画在同一个位置上。这里先在 CPU 上叠成一张 64×64 的图，放进界面图集的固定格子，当不透明的贴图画。
//! 混合照原版：贴图乘颜色，在 sRGB 数值上按透明度叠。

use crate::gui::atlas::{Atlas, Rect};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use world::visual::BIG;

/// 四边形的贴图编号里的记号：低位是第几格。
pub const CLOTH: u32 = 1 << 30;
/// 图案最多画几层（`BannerRenderer.submitPatterns`）加底色。
const MAX_LAYERS: usize = 17;
const SLOTS: usize = 256;
const SIDE: u32 = 64;

/// 底图和各层的 (大图编号, 0xRRGGBB)。
type Key = (u32, Vec<(u32, u32)>);

struct Slot {
    key: Option<Key>,
    used: u64,
    px: Arc<Vec<u8>>,
    /// 合好了还没传到图集。
    fresh: bool,
}

#[derive(Default)]
struct Pool {
    big: Arc<Vec<Vec<u8>>>,
    slots: Vec<Slot>,
    /// 每格在图集里的位置，第一次用到时一次要齐。
    rects: Vec<Rect>,
    find: HashMap<Key, usize>,
    frame: u64,
}

static POOL: Mutex<Option<Pool>> = Mutex::new(None);

fn pool() -> MutexGuard<'static, Option<Pool>> {
    POOL.lock().unwrap_or_else(|e| e.into_inner())
}

/// 贴图换了：合过的都作废。
pub fn set_textures(big: Arc<Vec<Vec<u8>>>) {
    let mut p = pool();
    let p = p.get_or_insert_default();
    p.big = big;
    p.find.clear();
    p.slots.iter_mut().for_each(|s| (s.key, s.used) = (None, 0));
}

/// `base` 上叠 `layers`（大图编号带着 [`BIG`]）以后的贴图编号。这一帧的格子都占着时只给底图。
pub fn layered(base: u32, layers: &[(u32, u32)]) -> u32 {
    let mut p = pool();
    let p = p.get_or_insert_default();
    let key = (base, layers[..layers.len().min(MAX_LAYERS)].to_vec());
    if let Some(&i) = p.find.get(&key) {
        p.slots[i].used = p.frame;
        return CLOTH | i as u32;
    }
    let Some(px) = compose(&p.big, &key) else { return base };
    let slot = Slot { key: Some(key.clone()), used: p.frame, px: Arc::new(px), fresh: true };
    let i = if p.slots.len() < SLOTS {
        p.slots.push(slot);
        p.slots.len() - 1
    } else {
        let now = p.frame;
        let Some((i, old)) = p.slots.iter_mut().enumerate().filter(|(_, s)| s.key.is_none() || s.used < now).min_by_key(|(_, s)| s.used) else { return base };
        if let Some(k) = std::mem::replace(old, slot).key {
            p.find.remove(&k);
        }
        i
    };
    p.find.insert(key, i);
    CLOTH | i as u32
}

/// 合好的那张图，给在 CPU 上画图标的用。
pub fn pixels(layer: u32) -> Option<Arc<Vec<u8>>> {
    if layer & BIG != 0 || layer & CLOTH == 0 {
        return None;
    }
    pool().as_ref()?.slots.get((layer & !CLOTH) as usize).map(|s| s.px.clone())
}

/// 贴图编号 → `EntityVertex.info` 的前两项，和四个角在那张贴图里的坐标。
pub fn place(layer: u32, uv: [[f32; 2]; 4]) -> ([u32; 2], [[f32; 2]; 4]) {
    if layer & BIG != 0 || layer & CLOTH == 0 {
        return (crate::blockitem::tex_info(layer), uv);
    }
    let r = pool().as_ref().and_then(|p| p.rects.get((layer & !CLOTH) as usize).copied()).unwrap_or_default();
    let [w, h] = gfx::ATLAS.map(|v| v as f32);
    ([3, 0], uv.map(|[u, v]| [(r.x as f32 + u * r.w as f32) / w, (r.y as f32 + v * r.h as f32) / h]))
}

/// [`place`] 反过来：图集坐标落在哪一格，返回那张图和格子里的坐标。给在 CPU 上画物品栏小人的用。
pub fn locate(uv: [[f32; 2]; 3]) -> Option<(Arc<Vec<u8>>, [[f32; 2]; 3])> {
    let [w, h] = gfx::ATLAS.map(|v| v as f32);
    let at = uv.map(|[u, v]| [u * w, v * h]);
    // 角可能正好在格子边上，拿中心找
    let [cx, cy] = [0, 1].map(|k| (at[0][k] + at[1][k] + at[2][k]) / 3.0);
    let p = pool();
    let p = p.as_ref()?;
    let inside = |r: &Rect| (r.x as f32..(r.x + r.w) as f32).contains(&cx) && (r.y as f32..(r.y + r.h) as f32).contains(&cy);
    let i = p.rects.iter().position(inside)?;
    let r = p.rects[i];
    Some((p.slots.get(i)?.px.clone(), at.map(|[x, y]| [(x - r.x as f32) / r.w as f32, (y - r.y as f32) / r.h as f32])))
}

/// 每帧画东西之前：图集里的格子没要过的话要好。
pub fn begin(atlas: &mut Atlas) {
    let mut p = pool();
    let p = p.get_or_insert_default();
    p.frame += 1;
    if p.rects.is_empty() {
        p.rects = (0..SLOTS).map(|_| atlas.add_raw(SIDE, SIDE, vec![0; (SIDE * SIDE * 4) as usize])).collect();
    }
}

/// 每帧画完：新合的传上去。
pub fn flush(atlas: &mut Atlas) {
    let mut p = pool();
    let Some(p) = p.as_mut() else { return };
    for (s, r) in p.slots.iter_mut().zip(&p.rects).filter(|(s, r)| s.fresh && r.w > 0) {
        s.fresh = false;
        atlas.update(*r, s.px.to_vec());
    }
}

fn compose(big: &[Vec<u8>], (base, layers): &Key) -> Option<Vec<u8>> {
    let image = |layer: u32| big.get((layer & !BIG) as usize).filter(|px| layer & BIG != 0 && px.len() == (SIDE * SIDE * 4) as usize);
    let mut out = image(*base)?.clone();
    for &(layer, color) in layers {
        let Some(top) = image(layer) else { continue };
        let tint = [color >> 16 & 255, color >> 8 & 255, color & 255].map(|v| v as f32 / 255.0);
        for (o, t) in out.chunks_exact_mut(4).zip(top.chunks_exact(4)) {
            let a = t[3] as f32 / 255.0;
            for c in 0..3 {
                o[c] = (t[c] as f32 * tint[c] * a + o[c] as f32 * (1.0 - a)).round() as u8;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一张大图，全是一个颜色。
    fn flat(c: [u8; 4]) -> Vec<u8> {
        c.repeat((SIDE * SIDE) as usize)
    }

    #[test]
    fn layers_blend_in_order_over_the_base() {
        let big = [flat([200, 200, 200, 255]), flat([255, 255, 255, 255]), flat([255, 255, 255, 191])];
        let key = (BIG, vec![(BIG | 1, 0xFF0000), (BIG | 2, 0x0000FF)]);
        let px = compose(&big, &key).unwrap();
        // 红底上叠 191/255 的蓝：红 255×64/255，蓝 255×191/255
        assert_eq!(px[..4], [64, 0, 191, 255]);
    }

    /// 物品栏里的小人从图集坐标找回那一格：两个三角形的角都在格子边上。
    #[test]
    fn locate_undoes_place() {
        let mut atlas = Atlas::new();
        begin(&mut atlas);
        let from = {
            let mut p = pool();
            let p = p.as_mut().unwrap();
            for c in [1, 2] {
                p.slots.push(Slot { key: None, used: 0, px: Arc::new(flat([c, 0, 0, 255])), fresh: false });
            }
            p.slots.len() as u32 - 2
        };
        let uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        for i in [from, from + 1] {
            let want = pixels(CLOTH | i).unwrap();
            let (info, at) = place(CLOTH | i, uv);
            assert_eq!(info, [3, 0]);
            for t in [[0, 1, 2], [2, 3, 0]] {
                let (px, back) = locate(t.map(|k| at[k])).unwrap();
                assert_eq!(px, want);
                for (b, k) in back.iter().zip(t) {
                    assert!((b[0] - uv[k][0]).abs() < 1e-3 && (b[1] - uv[k][1]).abs() < 1e-3, "{b:?} {:?}", uv[k]);
                }
            }
        }
    }

    #[test]
    fn missing_layer_is_skipped_and_missing_base_is_none() {
        let big = [flat([10, 20, 30, 255])];
        assert_eq!(compose(&big, &(BIG, vec![(BIG | 9, 0xFFFFFF)])).unwrap()[..4], [10, 20, 30, 255]);
        assert!(compose(&big, &(BIG | 9, vec![])).is_none());
    }
}
