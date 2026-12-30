//! 叠了好几层颜色的贴图（旗帜、盾牌的图案；openspec 变更 vanilla-extra-banners，design.md D3）。
//!
//! 原版一层一层带透明度画在同一个位置上。这里先在 CPU 上叠成一张 64×64 的图，放进界面图集的固定格子，当不透明的贴图画。
//! 混合照原版：贴图乘颜色，在 sRGB 数值上按透明度叠。

use crate::gui::atlas::{Atlas, Rect};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use world::visual::BIG;

/// 四边形的贴图编号里的记号：低位是第几格。
pub const CLOTH: u32 = 1 << 30;
/// 图案最多画几层（`BannerRenderer.submitPatterns`）加底色。
const MAX_LAYERS: usize = 17;
const SLOTS: usize = 256;
const SIDE: u32 = 64;
/// 一帧里合图最多花多久，剩下的先画底图，下一帧接着合（一下子看见几百面不同的旗、换资源包）。
const BUDGET: Duration = Duration::from_millis(3);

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
    /// 每格在图集里的位置，有人用过以后一次要齐：没有旗帜的游戏不占图集。图集快满时要到几格用几格。
    rects: Vec<Rect>,
    wanted: bool,
    find: HashMap<Key, usize>,
    frame: u64,
    /// 这一帧合图花了多久。
    spent: Duration,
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

/// `base` 上叠 `layers`（大图编号带着 [`BIG`]）以后的贴图编号。这一帧的格子都占着、时间用完了时只给底图。
pub fn layered(base: u32, layers: &[(u32, u32)]) -> u32 {
    pool().get_or_insert_default().layered(base, layers)
}

impl Pool {
    fn layered(&mut self, base: u32, layers: &[(u32, u32)]) -> u32 {
        // 地方下一帧要（[`begin`]）；图集满了要不到的一直画底图
        self.wanted = true;
        if self.rects.is_empty() {
            return base;
        }
        let key = (base, layers[..layers.len().min(MAX_LAYERS)].to_vec());
        if let Some(&i) = self.find.get(&key) {
            self.slots[i].used = self.frame;
            return CLOTH | i as u32;
        }
        // 先看有没有地方、这一帧还有没有时间，再合：合好了又扔掉的话每帧都要重来
        if self.spent > BUDGET {
            return base;
        }
        let i = if self.slots.len() < self.rects.len() {
            self.slots.len()
        } else {
            let now = self.frame;
            let free = self.slots.iter().enumerate().filter(|(_, s)| s.key.is_none() || s.used < now).min_by_key(|(_, s)| s.used);
            let Some((i, _)) = free else { return base };
            i
        };
        let began = std::time::Instant::now();
        let Some(px) = compose(&self.big, &key) else { return base };
        self.spent += began.elapsed();
        let slot = Slot { key: Some(key.clone()), used: self.frame, px: Arc::new(px), fresh: true };
        if i == self.slots.len() {
            self.slots.push(slot);
        } else if let Some(k) = std::mem::replace(&mut self.slots[i], slot).key {
            self.find.remove(&k);
        }
        self.find.insert(key, i);
        CLOTH | i as u32
    }

    fn begin(&mut self, atlas: &mut Atlas) {
        self.frame += 1;
        self.spent = Duration::ZERO;
        if self.wanted && self.rects.is_empty() {
            self.rects = (0..SLOTS).map(|_| atlas.reserve(SIDE, SIDE)).take_while(|r| r.w > 0).collect();
        }
    }

    fn flush(&mut self, atlas: &mut Atlas) {
        let mut room = gfx::GUI_UPLOAD_BYTES.saturating_sub(atlas.uploads.iter().map(|u| (u.rgba.len() as u64).next_multiple_of(16)).sum());
        for (s, r) in self.slots.iter_mut().zip(&self.rects).filter(|(s, _)| s.fresh) {
            // 超过的那边直接不传，留到下一帧
            let Some(left) = room.checked_sub(s.px.len() as u64) else { break };
            room = left;
            s.fresh = false;
            atlas.update(*r, s.px.to_vec());
        }
    }
}

/// 同 [`layered`]，直接要图、不占格子：图标画好就存着了，不能赶上格子满就存成没有图案的。
pub fn image(base: u32, layers: &[(u32, u32)]) -> Option<Vec<u8>> {
    let big = pool().as_ref()?.big.clone();
    compose(&big, &(base, layers[..layers.len().min(MAX_LAYERS)].to_vec()))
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

/// 每帧画东西之前：用得着、还没要过图集里的格子的话要好。
pub fn begin(atlas: &mut Atlas) {
    pool().get_or_insert_default().begin(atlas);
}

/// 每帧画完：新合的传上去。
pub fn flush(atlas: &mut Atlas) {
    if let Some(p) = pool().as_mut() {
        p.flush(atlas);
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

    /// 有一张底图、要好了格子的。
    fn ready(atlas: &mut Atlas) -> Pool {
        let mut p = Pool { big: Arc::new(vec![flat([200, 200, 200, 255]), flat([255; 4])]), wanted: true, ..Pool::default() };
        p.begin(atlas);
        p
    }

    /// 第几种旗。
    fn kind(n: usize) -> [(u32, u32); 1] {
        [(BIG | 1, n as u32)]
    }

    #[test]
    fn atlas_space_is_taken_only_when_used() {
        let mut atlas = Atlas::new();
        let mut p = Pool { big: Arc::new(vec![flat([255; 4]), flat([255; 4])]), ..Pool::default() };
        p.begin(&mut atlas);
        assert!(p.rects.is_empty());
        assert_eq!(p.layered(BIG, &kind(1)), BIG, "还没有地方");
        p.begin(&mut atlas);
        assert_eq!(p.rects.len(), SLOTS);
        assert_eq!(p.layered(BIG, &kind(1)), CLOTH);
    }

    /// 图集快满时只要到三格：别的旗画底图，不能拿到没有地方的格子（那样整面是白的）。
    #[test]
    fn a_nearly_full_atlas_gives_fewer_slots() {
        let mut atlas = Atlas::new();
        let fits = std::iter::repeat_with(|| atlas.reserve(SIDE, SIDE)).take_while(|r| r.w > 0).count();
        let mut atlas = Atlas::new();
        for _ in 3..fits {
            atlas.reserve(SIDE, SIDE);
        }
        let mut p = ready(&mut atlas);
        let got = [0, 1, 2, 3].map(|n| {
            p.spent = Duration::ZERO;
            p.layered(BIG, &kind(n))
        });
        assert_eq!(got, [CLOTH, CLOTH | 1, CLOTH | 2, BIG]);
        p.begin(&mut atlas);
        assert_eq!(p.layered(BIG, &kind(3)), CLOTH, "下一帧用让出来的");
    }

    /// 格子都占着时不合图：合了也没处放，每帧白做。
    #[test]
    fn a_full_pool_does_not_compose() {
        let mut p = ready(&mut Atlas::new());
        for n in 0..SLOTS {
            p.spent = Duration::ZERO;
            assert_eq!(p.layered(BIG, &kind(n)), CLOTH | n as u32);
        }
        p.spent = Duration::ZERO;
        assert_eq!(p.layered(BIG, &kind(SLOTS)), BIG);
        assert_eq!(p.spent, Duration::ZERO);
        // 下一帧只看得见一部分：没用到的让出来
        p.begin(&mut Atlas::new());
        for n in 1..SLOTS {
            p.layered(BIG, &kind(n));
        }
        assert_eq!(p.layered(BIG, &kind(SLOTS)), CLOTH);
    }

    #[test]
    fn composing_stops_at_the_budget_and_goes_on_next_frame() {
        let mut atlas = Atlas::new();
        let mut p = ready(&mut atlas);
        assert_eq!(p.layered(BIG, &kind(0)), CLOTH);
        p.spent = BUDGET * 2;
        assert_eq!(p.layered(BIG, &kind(0)), CLOTH, "合好的照样用");
        assert_eq!(p.layered(BIG, &kind(1)), BIG);
        p.begin(&mut atlas);
        assert_eq!(p.layered(BIG, &kind(1)), CLOTH | 1);
    }

    /// 一帧传不下的留到下一帧，不能当成传过了。
    #[test]
    fn uploads_over_the_limit_wait() {
        let mut atlas = Atlas::new();
        let mut p = ready(&mut atlas);
        for n in 0..2 {
            p.spent = Duration::ZERO;
            p.layered(BIG, &kind(n));
        }
        let _ = atlas.take_uploads();
        atlas.add_raw(1, 1, vec![0; gfx::GUI_UPLOAD_BYTES as usize - (SIDE * SIDE * 4) as usize]);
        p.flush(&mut atlas);
        assert_eq!(atlas.take_uploads().len(), 2);
        assert_eq!(p.slots.iter().map(|s| s.fresh).collect::<Vec<_>>(), [false, true]);
        p.flush(&mut atlas);
        assert_eq!(atlas.take_uploads().len(), 1);
    }

    /// 物品栏里的小人从图集坐标找回那一格：两个三角形的角都在格子边上。
    #[test]
    fn locate_undoes_place() {
        let mut atlas = Atlas::new();
        pool().get_or_insert_default().wanted = true;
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
        for (i, c) in [(from, 1), (from + 1, 2)] {
            let want = Arc::new(flat([c, 0, 0, 255]));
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
