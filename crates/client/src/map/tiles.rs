//! 地图图块：哪些在显存里、哪些在后台算、没算好时先拿什么顶着。
//!
//! 顶着的顺序：整个世界的底图（随程序带的）→ 上一级放大 → 下一级缩小 → 自己（淡入）。

use super::bake::{BASE, Baker, CELLS, Edits, K, SIZE, Tile};
use crate::gui::canvas::Canvas;
use gfx::{MAP_LAYERS, MAP_UPLOADS};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use world::stream::Streamer;

/// 最细、最粗的一级（一个像素 2^级 格）；再远就只有底图。
pub const FINE: i32 = -2;
pub const COARSE: i32 = 8;
/// 底图的第 0 级记成第几级（整个世界一块）。
const WORLD: i32 = 100;
/// 底图有几级（最后一级 64×64 块）。
const WORLD_LEVELS: i32 = 7;
/// 一块新图淡入多久。
const FADE: f32 = 0.18;
/// 数据没下到，多久后再试。
const RETRY: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    pub level: i32,
    pub u: i32,
    pub v: i32,
}

struct Slot {
    key: Key,
    heights: Vec<i16>,
    kinds: Vec<u8>,
    used: u64,
    born: Instant,
    /// 算好以后那里又改过方块。
    stale: bool,
}

/// 看哪里：中心（图块坐标 u、v）、一格多少屏幕像素、竖向压扁多少、画在屏幕的哪块（像素 x0 y0 x1 y1）。
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub u: f64,
    pub v: f64,
    pub zoom: f64,
    pub rect: [f32; 4],
}

impl View {
    /// 近处还原成 50° 斜看的样子，越远越接近正上方往下看。
    pub fn squash(zoom: f64) -> f64 {
        const NEAR: f64 = 0.766_044_443_118_978;
        let t = (-zoom.log2() / 6.0).clamp(0.0, 1.0);
        NEAR + (1.0 - NEAR) * t * t * (3.0 - 2.0 * t)
    }

    fn center(&self) -> [f64; 2] {
        let r = self.rect.map(|v| v as f64);
        [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]
    }

    /// 图块坐标 → 屏幕像素。
    pub fn to_screen(&self, u: f64, v: f64) -> [f32; 2] {
        let c = self.center();
        [(c[0] + (u - self.u) * self.zoom) as f32, (c[1] + (v - self.v) * self.zoom * Self::squash(self.zoom)) as f32]
    }

    /// 世界里的一点 → 屏幕像素。
    pub fn project(&self, p: glam::DVec3) -> [f32; 2] {
        self.to_screen(p.x, p.z - K * (p.y - BASE))
    }

    /// 屏幕像素 → 图块坐标。
    pub fn to_map(&self, x: f32, y: f32) -> [f64; 2] {
        let c = self.center();
        [self.u + (x as f64 - c[0]) / self.zoom, self.v + (y as f64 - c[1]) / (self.zoom * Self::squash(self.zoom))]
    }

    /// 让图块坐标 (u, v) 落在屏幕 (x, y) 上。
    pub fn pin(&mut self, x: f32, y: f32, u: f64, v: f64) {
        let at = self.to_map(x, y);
        self.u += u - at[0];
        self.v += v - at[1];
    }

    /// 屏幕上看得到的范围（图块坐标 u0 v0 u1 v1）。
    pub fn bounds(&self) -> [f64; 4] {
        let (a, b) = (self.to_map(self.rect[0], self.rect[1]), self.to_map(self.rect[2], self.rect[3]));
        [a[0], a[1], b[0], b[1]]
    }
}

/// 打包的世界图（tools/地图/打包.py）：每块一张 webp，先是各块的起点。
static PACK: &[u8] = include_bytes!("../../data/map/world.bin");

/// 底图里的一块。
fn world_tile(z: i32, x: i32, y: i32) -> Option<Vec<u8>> {
    let first = ((1i64 << (2 * z)) - 1) / 3;
    let i = (first + ((y as i64) << z) + x as i64) as usize * 4;
    let at = |i: usize| PACK.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(PACK.get(at(i)?..at(i + 4)?)?)).ok()?;
    let ch = if d.has_alpha() { 4 } else { 3 };
    let mut px = vec![0; d.output_buffer_size()?];
    d.read_image(&mut px).ok()?;
    Some(px.chunks_exact(ch).flat_map(|p| [p[0], p[1], p[2], 255]).collect())
}

enum Done {
    Tile(Tile),
    /// 数据没下到。
    Later,
    /// 轮到时已经不要了。
    Skip,
}

type Wanted = Arc<Mutex<HashSet<Key>>>;

pub struct Tiles {
    baker: Arc<Baker>,
    pools: Arc<jobs::Pools>,
    /// 世界的四条边（西、北、东、南），超平坦没有。
    edges: Option<[f64; 4]>,
    slots: Vec<Option<Slot>>,
    by: HashMap<Key, usize>,
    inflight: HashSet<Key>,
    retry: HashMap<Key, Instant>,
    /// 算好了等着上传的。
    ready: Vec<(Key, u64, Tile)>,
    tx: Sender<(Key, u64, Done)>,
    rx: Receiver<(Key, u64, Done)>,
    wanted: Wanted,
    /// 这一帧要的：(先后, 哪块)。
    wants: Vec<(f64, Key)>,
    frame: u64,
    /// 改动的版本；每次换上新的改动加一。
    version: u64,
    /// 改过、还没告诉后台的列。
    touched: HashSet<(i32, i32)>,
    touched_at: Instant,
    pub uploads: Vec<(u32, Vec<u8>)>,
    /// 大地图上还缺几块。
    pub missing: usize,
    /// 空白处的颜色。
    blank: [f32; 4],
}

impl Tiles {
    pub fn new(baker: Baker, pools: Arc<jobs::Pools>) -> Self {
        let edges = match baker.terrain.as_ref() {
            world::terrain_gen::Terrain::Earth(e) => Some(e.earth.edges()),
            world::terrain_gen::Terrain::Flat => None,
        };
        let (tx, rx) = channel();
        Self {
            baker: Arc::new(baker),
            pools,
            edges,
            slots: (0..MAP_LAYERS).map(|_| None).collect(),
            by: HashMap::new(),
            inflight: HashSet::new(),
            retry: HashMap::new(),
            ready: Vec::new(),
            tx,
            rx,
            wanted: Default::default(),
            wants: Vec::new(),
            frame: 0,
            version: 0,
            touched: HashSet::new(),
            touched_at: Instant::now() - Duration::from_secs(60),
            uploads: Vec::new(),
            missing: 0,
            blank: if edges.is_some() { [0.05, 0.07, 0.1, 1.0] } else { [0.33, 0.5, 0.2, 1.0] },
        }
    }

    pub fn edges(&self) -> Option<[f64; 4]> {
        self.edges
    }

    /// 一格高是多少米。
    pub fn meters(&self) -> f64 {
        match self.baker.terrain.as_ref() {
            world::terrain_gen::Terrain::Earth(e) => e.earth.p.scale,
            world::terrain_gen::Terrain::Flat => 1.0,
        }
    }

    /// 每帧开头：收改动、收算好的图。`open` = 大地图开着（后台可以多用点力，改动也更快跟上）。
    pub fn begin(&mut self, streamer: &mut Streamer, open: bool) {
        self.frame += 1;
        self.missing = 0;
        self.touched.extend(streamer.touched.drain());
        let wait = Duration::from_millis(if open { 700 } else { 2500 });
        if self.version == 0 || !self.touched.is_empty() && self.touched_at.elapsed() > wait {
            let changed = std::mem::take(&mut self.touched);
            self.version += 1;
            self.touched_at = Instant::now();
            self.baker.set_edits(Edits { version: self.version, map: streamer.edits().clone() }, &changed);
            for &(cx, cz) in &changed {
                let keys = streamer.edits().get(&(cx, cz));
                let (lo, hi) = keys.into_iter().flat_map(|e| e.keys()).fold((256, 0), |(a, b), &k| {
                    let y = world::height::uncell(k).1;
                    (a.min(y), b.max(y))
                });
                self.spoil(cx, cz, lo - 16, hi + 16);
            }
        }
        while let Ok((k, version, d)) = self.rx.try_recv() {
            self.inflight.remove(&k);
            match d {
                Done::Tile(t) => self.ready.push((k, version, t)),
                Done::Later => {
                    self.retry.insert(k, Instant::now() + RETRY);
                }
                Done::Skip => {}
            }
        }
    }

    /// 这一列（高度在 lo..hi 之间）变了：碰得到它的图都算过期。
    fn spoil(&mut self, cx: i32, cz: i32, lo: i32, hi: i32) {
        let (x, z) = (cx as f64 * 16.0, cz as f64 * 16.0);
        for s in self.slots.iter_mut().flatten().filter(|s| s.key.level <= 4) {
            let px = (s.key.level as f64).exp2();
            let (span, m) = (SIZE as f64 * px, if s.key.level <= 0 { 44.0 } else { 10.0 * px });
            let (u, v) = (s.key.u as f64 * span, s.key.v as f64 * span);
            let (v0, v1) = (z - K * (hi as f64 - BASE) - m, z + 16.0 - K * (lo as f64 - BASE) + m);
            if u < x + 16.0 + m && u + span > x - m && v < v1 && v + span > v0 {
                s.stale = true;
            }
        }
    }

    fn layer(&mut self, k: Key) -> Option<(usize, f32)> {
        let &i = self.by.get(&k)?;
        let s = self.slots[i].as_mut()?;
        s.used = self.frame;
        Some((i, s.born.elapsed().as_secs_f32() / FADE))
    }

    /// 画一块的一部分：屏幕矩形，图里从 (tx, ty) 起 n 个像素见方。
    fn quad(cv: &mut Canvas, layer: usize, r: [f32; 4], t: [f32; 2], n: [f32; 2], alpha: f32) {
        cv.layer = layer as f32 + 1.0;
        cv.quad_px(r[0], r[1], r[2], r[3], t[0], t[1], t[0] + n[0], t[1] + n[1], [1.0, 1.0, 1.0, alpha]);
        cv.layer = 0.0;
    }

    /// 这个缩放用第几级（比最粗的还粗 = 只画底图）。
    fn level(&self, view: &View) -> i32 {
        let l = (-view.zoom.log2()).round() as i32;
        let b = view.bounds();
        let count = |l: i32| {
            let span = SIZE as f64 * (l as f64).exp2();
            ((b[2] - b[0]) / span + 1.0) * ((b[3] - b[1]) / span + 1.0)
        };
        let mut l = l.max(FINE);
        // 屏幕特别大时用粗一级的，不然显存里放不下
        while count(l) > 170.0 {
            l += 1;
        }
        if self.edges.is_none() { l.min(COARSE) } else { l }
    }

    /// 画一个视图，并记下缺哪些。urgent = 先算它的。
    pub fn draw(&mut self, cv: &mut Canvas, view: &View, urgent: bool) {
        let r = view.rect;
        let s = cv.scale;
        let old = cv.clip(r[0] / s, r[1] / s, r[2] / s, r[3] / s);
        let w = cv.white;
        cv.quad_px(r[0], r[1], r[2], r[3], w.x as f32 + 0.5, w.y as f32 + 0.5, w.x as f32 + 0.5, w.y as f32 + 0.5, self.blank);
        let level = self.level(view);
        let b = view.bounds();
        let span = SIZE as f64 * (level as f64).exp2();
        let cell = |v: f64| (v / span).floor() as i32;
        let mut keys = Vec::new();
        if level <= COARSE {
            for v in cell(b[1])..=cell(b[3]) {
                for u in cell(b[0])..=cell(b[2]) {
                    let inside = self.edges.is_none_or(|e| (u + 1) as f64 * span > e[0] && (u as f64) * span < e[2] && (v + 1) as f64 * span > e[1] - 2000.0 && (v as f64) * span < e[3]);
                    if inside {
                        keys.push(Key { level, u, v });
                    }
                }
            }
        }
        let solid = |t: &mut Self, k: Key| t.layer(k).is_some_and(|l| l.1 >= 1.0);
        if keys.is_empty() || !keys.iter().all(|k| solid(self, *k)) {
            self.draw_world(cv, view, &b, urgent);
        }
        let rect = |u: f64, v: f64, span: f64| {
            let (a, c) = (view.to_screen(u, v), view.to_screen(u + span, v + span));
            [a[0], a[1], c[0], c[1]]
        };
        for &k in &keys {
            let (u, v) = (k.u as f64 * span, k.v as f64 * span);
            let d = ((u + span / 2.0 - view.u) / span).powi(2) + ((v + span / 2.0 - view.v) / span).powi(2);
            let own = self.layer(k);
            let stale = own.is_some_and(|o| self.slots[o.0].as_ref().unwrap().stale);
            self.missing += own.is_none() as usize;
            if own.is_none() || stale {
                self.wants.push((d + if urgent { 0.0 } else { 1e6 } + if stale { 1e3 } else { 0.0 }, k));
            }
            if own.is_none_or(|o| o.1 < 1.0) {
                // 上一级放大
                for up in 1..=(COARSE - level).min(5) {
                    let (n, p) = (SIZE as f32 / (1 << up) as f32, Key { level: level + up, u: k.u >> up, v: k.v >> up });
                    if let Some((i, a)) = self.layer(p) {
                        let m = (1 << up) - 1;
                        Self::quad(cv, i, rect(u, v, span), [(k.u & m) as f32 * n, (k.v & m) as f32 * n], [n, n], a.min(1.0));
                        if a >= 1.0 {
                            break;
                        }
                    }
                }
                // 下一级缩小
                if level > FINE {
                    for q in 0..4 {
                        let c = Key { level: level - 1, u: k.u * 2 + (q & 1), v: k.v * 2 + (q >> 1) };
                        if let Some((i, a)) = self.layer(c) {
                            let h = span / 2.0;
                            Self::quad(cv, i, rect(u + (q & 1) as f64 * h, v + (q >> 1) as f64 * h, h), [0.0; 2], [SIZE as f32; 2], a.min(1.0));
                        }
                    }
                }
            }
            if let Some((i, a)) = own {
                Self::quad(cv, i, rect(u, v, span), [0.0; 2], [SIZE as f32; 2], a.min(1.0));
            }
        }
        cv.unclip(old);
    }

    /// 整个世界的底图（墨卡托，和方块坐标成正比）。
    fn draw_world(&mut self, cv: &mut Canvas, view: &View, b: &[f64; 4], urgent: bool) {
        let Some([west, north, east, south]) = self.edges else { return };
        let size = east - west;
        // 屏幕上一个像素多少格 → 用哪一级；先画已经有的粗的，再画细的
        let want = (size * view.zoom / SIZE as f64).log2().ceil().clamp(0.0, WORLD_LEVELS as f64 - 1.0) as i32;
        for z in 0..=want {
            let n = 1i32 << z;
            let span = size / n as f64;
            let cell = |v: f64| ((v / span).floor() as i32).clamp(0, n - 1);
            let (x0, x1, y0, y1) = (cell(b[0] - west), cell(b[2] - west), cell(b[1] - north), cell(b[3] - north));
            // 只留最细的一级和垫底的两级，中间的不用
            let keep = z == want || z <= 1 || z == want - 2;
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let k = Key { level: WORLD + z, u: x, v: y };
                    match self.layer(k) {
                        Some((i, a)) => {
                            let (p, q) = (view.to_screen(west + x as f64 * span, north + y as f64 * span), view.to_screen(west + (x + 1) as f64 * span, north + (y + 1) as f64 * span));
                            Self::quad(cv, i, [p[0], p[1], q[0], q[1]], [0.0; 2], [SIZE as f32; 2], a.min(1.0));
                        }
                        None if keep => self.wants.push((if urgent { -1e6 } else { 5e5 } + z as f64, k)),
                        None => {}
                    }
                }
            }
        }
        let _ = south;
    }

    /// 每帧末尾：派活、准备上传。few = 最多同时算几块（None = 大地图开着，放开算）。
    pub fn finish(&mut self, few: Option<usize>) {
        // 上传：先挑这一帧要画的
        let wanted: HashSet<Key> = self.wants.iter().map(|w| w.1).collect();
        self.ready.sort_by_key(|r| !wanted.contains(&r.0));
        let n = self.ready.len().min(MAP_UPLOADS);
        for (key, version, t) in self.ready.drain(..n).collect::<Vec<_>>() {
            let fresh = self.by.get(&key).copied();
            let i = fresh.or_else(|| self.slots.iter().position(|s| s.is_none())).or_else(|| {
                let old = self.slots.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (s.used, i))).min()?;
                (old.0 + 1 < self.frame).then_some(old.1)
            });
            let Some(i) = i else { continue };
            let mut born = Instant::now();
            if let Some(old) = self.slots[i].take() {
                self.by.remove(&old.key);
                // 同一块重新算的：直接换，不闪
                if old.key == key {
                    born = old.born;
                }
            }
            self.by.insert(key, i);
            self.slots[i] = Some(Slot { key, heights: t.heights, kinds: t.kinds, used: self.frame, born, stale: version < self.version && key.level <= 4 && self.late(key) });
            self.uploads.push((i as u32, t.px));
        }

        let open = few.is_none();
        let limit = few.unwrap_or(self.pools.background_threads + self.pools.fast_threads / 2);
        self.wants.sort_by(|a, b| a.0.total_cmp(&b.0));
        *self.wanted.lock().unwrap() = wanted;
        let now = Instant::now();
        self.retry.retain(|_, t| *t > now);
        let waiting: HashSet<Key> = self.ready.iter().map(|r| r.0).collect();
        for (_, k) in std::mem::take(&mut self.wants) {
            if self.inflight.len() >= limit {
                break;
            }
            if self.inflight.contains(&k) || self.retry.contains_key(&k) || waiting.contains(&k) {
                continue;
            }
            self.inflight.insert(k);
            let (tx, baker, wanted, version) = (self.tx.clone(), self.baker.clone(), self.wanted.clone(), self.version);
            let job = move || {
                let d = if !wanted.lock().unwrap().contains(&k) {
                    Done::Skip
                } else if k.level >= WORLD {
                    world_tile(k.level - WORLD, k.u, k.v).map_or(Done::Later, |px| Done::Tile(Tile { px, heights: Vec::new(), kinds: Vec::new() }))
                } else {
                    baker.tile(k.level, k.u, k.v).map_or(Done::Later, Done::Tile)
                };
                let _ = tx.send((k, version, d));
            };
            // 一半给大核：开着大地图时人站着不动，近处的活很少
            if open && self.inflight.len() > self.pools.background_threads { self.pools.fast.spawn(job) } else { self.pools.background.spawn(job) }
        }
    }

    /// 算的时候改动又更新过：保险起见当作过期再算一次（只对正在画的近处）。
    fn late(&self, _: Key) -> bool {
        self.touched_at.elapsed() < Duration::from_secs(3)
    }

    /// 图块坐标这一点是多高的地方、什么地貌。
    pub fn pick(&self, view: &View, u: f64, v: f64) -> Option<(i32, u8)> {
        let l = self.level(view);
        (l..=COARSE).chain(FINE..l).find_map(|level| {
            let span = SIZE as f64 * (level as f64).exp2();
            let (a, b) = (u / span, v / span);
            let &i = self.by.get(&Key { level, u: a.floor() as i32, v: b.floor() as i32 })?;
            let s = self.slots[i].as_ref()?;
            let at = |f: f64| (((f - f.floor()) * CELLS as f64) as usize).min(CELLS - 1);
            let i = at(b) * CELLS + at(a);
            Some((*s.heights.get(i)? as i32, *s.kinds.get(i)?))
        })
    }
}

/// 换世界了：排着队的都别算了。
impl Drop for Tiles {
    fn drop(&mut self) {
        self.wanted.lock().unwrap().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_pack_is_whole() {
        let last = (1 << (WORLD_LEVELS - 1)) - 1;
        for (z, x, y) in [(0, 0, 0), (3, 5, 2), (WORLD_LEVELS - 1, 0, 0), (WORLD_LEVELS - 1, last, last)] {
            assert_eq!(world_tile(z, x, y).map(|p| p.len()), Some(SIZE * SIZE * 4), "{z}/{x}/{y}");
        }
        assert!(world_tile(WORLD_LEVELS, 0, 0).is_none());
    }

    #[test]
    fn view_round_trip() {
        for zoom in [8.0, 1.0, 0.1, 0.001] {
            let mut v = View { u: 3e6, v: -2e6, zoom, rect: [0.0, 0.0, 1600.0, 900.0] };
            let [u, w] = v.to_map(300.0, 700.0);
            let [x, y] = v.to_screen(u, w);
            assert!((x - 300.0).abs() < 0.01 && (y - 700.0).abs() < 0.01);
            v.zoom *= 1.25;
            v.pin(300.0, 700.0, u, w);
            let [x, y] = v.to_screen(u, w);
            assert!((x - 300.0).abs() < 0.01 && (y - 700.0).abs() < 0.01);
        }
    }
}
