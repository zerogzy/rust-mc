//! 把地图的一块（256×256 像素）算成图片，在后台线程里跑。画法照 Diorama（MIT，见 data/map/LICENSE-Diorama.txt）：
//! 从南边 50° 俯视的平行投影，太阳在西南，带阴影、转角压暗、露天程度和轮廓线。
//!
//! 坐标：横 u = 方块 x；竖 v = z − K·(y − 63)（把原来的画面竖着拉开 1/sin50°，这样远处就是普通的俯视地图）。
//! - 第 ≤0 级（一个像素不到一格）：真的方块，一根根光线走过去。
//! - 第 1..=9 级（一个像素 2^级 格）：高度图，从远到近涂上去。7 级起直接读粗高程。
//!
//! 没有的数据返回 None，并且已经叫人去下了。

use super::looks::{self, Face, Looks, linear};
use modapi::client::map_source::MapSource;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use world::stream::ColumnEdits;
use world::terrain_gen::{Ground, Terrain};
use world::{AIR, BlockId, Column, GRASS, idx, reg};

/// 一块多少像素。
pub const SIZE: usize = 256;
/// 高度和地貌每 4 个像素记一个。
pub const CELLS: usize = 64;
/// cos50° / sin50°：高一格，画面上往上挪多少。
pub const K: f64 = 0.839_099_631_177_28;
const SIN: f64 = 0.766_044_443_118_978;
const COS: f64 = 0.642_787_609_686_539;
/// 地图上的“零高度”。
pub const BASE: f64 = 63.0;
/// 最粗的一级（打包的世界图用）。
pub const TOP_LEVEL: i32 = 9;

const SUN: [f64; 3] = [-0.691_87, 0.615_66, 0.377_46];
/// 四个采样点在像素里的位置，和各自把太阳挪一点点（影子边缘变软）。
const SAMPLES: [[f64; 2]; 4] = [[0.375, 0.125], [0.875, 0.375], [0.125, 0.625], [0.625, 0.875]];
const JITTER: [[f64; 3]; 4] = [[0.03, 0.0, -0.02], [-0.02, 0.0, 0.03], [0.02, 0.0, 0.02], [-0.03, 0.0, -0.03]];
const AMBIENT: f32 = 0.34;
const SUNLIGHT: f32 = 0.62;
const SKY_TINT: [f32; 3] = [0.74, 0.86, 1.18];
const SUN_TINT: [f32; 3] = [1.14, 1.0, 0.8];
const OCCLUSION: f32 = 0.85;
const CORNER: f32 = 1.5;
const AO: [f32; 4] = [0.6, 0.74, 0.87, 1.0];
const SIDE: f32 = 0.82;
const OUTLINE: f32 = 0.38;
const SHADOW: f64 = 40.0;
const SKY_REACH: f64 = 12.0;

/// 地貌，悬停时显示。
pub const KINDS: [&str; 13] = ["", "海洋", "河流湖泊", "森林", "灌木丛", "草地", "农田", "城镇", "荒地", "雪地", "湿地", "红树林", "苔原"];

fn kind_of(g: &Ground) -> u8 {
    if g.water > g.top {
        return if g.sea { 1 } else { 2 };
    }
    match g.cover {
        10 => 3,
        20 => 4,
        40 => 6,
        50 => 7,
        60 => 8,
        70 => 9,
        90 => 10,
        95 => 11,
        100 => 12,
        _ if g.id == GRASS => 5,
        _ => 0,
    }
}

pub struct Tile {
    /// RGBA8，行优先。
    pub px: Vec<u8>,
    /// CELLS×CELLS：画面上这里是多高的地方、什么地貌。
    pub heights: Vec<i16>,
    pub kinds: Vec<u8>,
}

/// 存档里改过的方块，某一刻的样子。
#[derive(Default)]
pub struct Edits {
    pub version: u64,
    pub map: HashMap<(i32, i32), Arc<ColumnEdits>>,
}

// ---------- 缓存 ----------

struct Lru<K, V> {
    map: HashMap<K, (u64, Arc<V>)>,
    tick: u64,
    cap: usize,
}

impl<K: std::hash::Hash + Eq + Clone, V> Lru<K, V> {
    fn new(cap: usize) -> Mutex<Self> {
        Mutex::new(Self { map: HashMap::new(), tick: 0, cap })
    }

    fn get(&mut self, k: &K) -> Option<Arc<V>> {
        self.tick += 1;
        let e = self.map.get_mut(k)?;
        e.0 = self.tick;
        Some(e.1.clone())
    }

    fn put(&mut self, k: K, v: Arc<V>) {
        if self.map.len() >= self.cap {
            let mut t: Vec<u64> = self.map.values().map(|e| e.0).collect();
            let mid = t.len() / 2;
            let cut = *t.select_nth_unstable(mid).1;
            self.map.retain(|_, e| e.0 >= cut);
        }
        self.tick += 1;
        self.map.insert(k, (self.tick, v));
    }
}

/// 一片地方的 (草, 树叶, 水) 颜色，线性。
struct Tints {
    origin: [i32; 2],
    texel: f64,
    c: Vec<[[f32; 3]; 3]>,
}

const TINTS: usize = 56;

impl Tints {
    /// None = 颜色还没到。
    fn new(t: &Terrain, size: i32, rx: i32, rz: i32) -> Option<Self> {
        let rgb = |v: u32| [v & 255, v >> 8 & 255, v >> 16 & 255].map(|v| linear(v as f32 / 255.0));
        // 有群系的世界可以细到 16 格一点；服务器发来的粗颜色也是（openspec 变更 remote-sketch）
        let fine = (size / 32).max(16);
        let texel = if t.tint_texel() <= world::tint::BIOME_TEXEL { fine } else { (size / 32).max(128) };
        let origin = [rx * size - 12 * fine, rz * size - 12 * fine];
        if let Some(c) = world::tint::biome_area(t, origin, fine, TINTS, TINTS) {
            return Some(Self { origin, texel: fine as f64, c: c.iter().map(|c| c.map(rgb)).collect() });
        }
        let origin = [rx * size - 12 * texel, rz * size - 12 * texel];
        if !t.tint_ready(origin, texel, TINTS) {
            return None;
        }
        Some(match t.climate_tint(origin, texel, TINTS) {
            None => {
                let p = world::visual::visuals().plains;
                Self { origin: [0, 0], texel: 1.0, c: vec![[rgb(p[0]), rgb(p[1]), rgb(world::tint::PLAIN_WATER)]] }
            }
            Some(c) => {
                Self { origin, texel: texel as f64, c: c.iter().map(|c| std::array::from_fn(|i| std::array::from_fn(|b| linear(c[i * 3 + b] / 255.0)))).collect() }
            }
        })
    }

    fn at(&self, x: f64, z: f64) -> [[f32; 3]; 3] {
        if self.c.len() == 1 {
            return self.c[0];
        }
        let f = |v: f64, o: i32| ((v - o as f64) / self.texel - 0.5).clamp(0.0, TINTS as f64 - 1.001);
        let (fx, fz) = (f(x, self.origin[0]), f(z, self.origin[1]));
        let (i, j) = (fx as usize, fz as usize);
        let (tx, tz) = ((fx - i as f64) as f32, (fz - j as f64) as f32);
        let (a, b, c, d) = (&self.c[j * TINTS + i], &self.c[j * TINTS + i + 1], &self.c[(j + 1) * TINTS + i], &self.c[(j + 1) * TINTS + i + 1]);
        std::array::from_fn(|k| {
            std::array::from_fn(|q| {
                let (p, r) = (a[k][q] + (b[k][q] - a[k][q]) * tx, c[k][q] + (d[k][q] - c[k][q]) * tx);
                p + (r - p) * tz
            })
        })
    }
}

/// 测试用：地图上最细的几级在 (0, 0) 起的那一片取颜色的左上角和点距。None = 颜色还没到。
#[cfg(test)]
pub(crate) fn tint_grid(t: &Terrain) -> Option<([i32; 2], f64)> {
    Tints::new(t, 1024, 0, 0).map(|t| (t.origin, t.texel))
}

/// 一列方块（改动已经套上）。
struct Chunk {
    col: Arc<Column>,
    /// 每一格最高的看得见的方块。
    top: Box<[i16; 256]>,
    max: i32,
    tints: Arc<Tints>,
}

/// 粗看一片 128×128 格：最高多高，每 8 格是什么地貌。
struct Patch {
    max: i32,
    kinds: [u8; 256],
}

const PATCH: i32 = 128;

/// 高度图的 64×64 格。
struct Square {
    /// 看得见的表面（树冠、水面也算）和底下的地面。
    h: Vec<i16>,
    ground: Vec<i16>,
    /// 颜色开了平方存。
    top: Vec<[u8; 3]>,
    side: Vec<[u8; 3]>,
    kind: Vec<u8>,
}

const SQ: usize = 64;

fn pack(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v.clamp(0.0, 1.0).sqrt() * 255.0 + 0.5) as u8)
}

fn unpack(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| (v as f32 / 255.0).powi(2))
}

/// 一列里改过的格子现在最高是什么：(x, z, y, 方块)。
type Tops = Vec<(i32, i32, i32, BlockId)>;

pub type Textures = [Arc<Vec<Vec<u8>>>; 2];

pub struct Baker {
    pub terrain: Arc<Terrain>,
    /// 世界的边界、经纬度、底图、地名；没有登记的是 None。
    pub source: Option<Arc<dyn MapSource>>,
    textures: Textures,
    looks: Arc<OnceLock<Looks>>,
    edits: Mutex<Arc<Edits>>,
    chunks: Mutex<Lru<(i32, i32), Chunk>>,
    patches: Mutex<Lru<(i32, i32), Patch>>,
    squares: Mutex<Lru<(i32, i32, i32), Square>>,
    rough: Mutex<Lru<(i32, i32, i32), i32>>,
    tints: Mutex<Lru<(i32, i32, i32), Tints>>,
    tops: Mutex<Lru<(i32, i32), Tops>>,
    groves: OnceLock<Option<Vec<Face>>>,
}

/// 照在一个面上的光。
fn lit(direct: f32, ao: f32, sky: f32, y: f64) -> [f32; 3] {
    let ao_sun = (1.0 - CORNER * (1.0 - ao)).max(0.0);
    let direct = SUNLIGHT * direct * ao_sun;
    let ambient = AMBIENT * ao.min(ao_sun) * (1.0 - OCCLUSION * (1.0 - (0.15 + 0.85 * sky)));
    let f = height_shade(y);
    std::array::from_fn(|i| (ambient * SKY_TINT[i] + direct * SUN_TINT[i]) * f)
}

/// 高的地方亮一点，低的暗一点。
fn height_shade(y: f64) -> f32 {
    1.0 + 0.22 * ((y - 64.0) / 400.0).clamp(-1.0, 1.0) as f32
}

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn face(f: &Face, climate: u8, tints: &[[f32; 3]; 3]) -> [f32; 3] {
    match climate {
        0 => f.plain,
        c => std::array::from_fn(|i| f.plain[i] + f.tinted[i] * tints[c as usize - 1][i]),
    }
}

/// 光穿过 depth 格深的水：底下的颜色 → 看到的颜色。w = 水色，light = 水面的光。
fn through_water(under: [f32; 3], w: [f32; 3], light: [f32; 3], depth: f32) -> [f32; 3] {
    let peak = w[0].max(w[1]).max(w[2]).max(1e-4);
    let l = luminance(w);
    let deep = 0.3 + 0.7 * (-depth / 18.0).exp();
    std::array::from_fn(|i| {
        let t = (-depth * (0.45 * (1.0 - w[i] / peak) + 0.16)).exp();
        under[i] * t + (l + (w[i] - l) * 1.2).max(0.0) * deep * light[i] * (1.0 - t)
    })
}

/// 线性 → 屏幕：饱和度、曝光，亮的地方（雪山）慢慢压住。
fn grade(c: [f32; 3]) -> [u8; 3] {
    static LUT: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let f = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (0..4096).map(|i| (f(i as f32 / 4095.0) * 255.0 + 0.5) as u8).collect()
    });
    let l = luminance(c);
    c.map(|v| {
        let v = ((l + (v - l) * 1.12) * 1.45).max(0.0);
        let v = if v > 0.75 { 0.75 + 0.25 * (1.0 - (-(v - 0.75) / 0.25).exp()) } else { v };
        LUT[(v * 4095.0) as usize]
    })
}

impl Baker {
    /// `hooks` 里登记了这种地形的数据来源就用它的。
    pub fn new(terrain: Arc<Terrain>, hooks: &sim::hooks::Hooks, textures: Textures, looks: Arc<OnceLock<Looks>>) -> Self {
        let stem = terrain.stem();
        Self {
            source: modapi::client::ClientContent::of(hooks).map_sources().create(stem.generator, &stem.settings),
            terrain,
            textures,
            looks,
            edits: Default::default(),
            chunks: Lru::new(1800),
            patches: Lru::new(4000),
            squares: Lru::new(900),
            rough: Lru::new(20000),
            tints: Lru::new(300),
            tops: Lru::new(4000),
            groves: Default::default(),
        }
    }

    fn looks(&self) -> &Looks {
        self.looks.get_or_init(|| Looks::new(self.textures[0].clone(), self.textures[1].clone()))
    }

    /// 换上新的改动，并扔掉受影响的缓存。
    pub fn set_edits(&self, e: Edits, changed: &HashSet<(i32, i32)>) {
        *self.edits.lock().unwrap() = Arc::new(e);
        self.chunks.lock().unwrap().map.retain(|k, _| !changed.contains(k));
        self.tops.lock().unwrap().map.retain(|k, _| !changed.contains(k));
        let hit: HashSet<(i32, i32, i32)> = (1..=4).flat_map(|l| changed.iter().map(move |c| (l, c.0 >> (l + 2), c.1 >> (l + 2)))).collect();
        self.squares.lock().unwrap().map.retain(|k, _| !hit.contains(k));
    }

    fn snapshot(&self) -> Arc<Edits> {
        self.edits.lock().unwrap().clone()
    }

    /// 算的时候改动没有更新过（更新过的话结果不能进缓存）。
    fn current(&self, e: &Edits) -> bool {
        self.edits.lock().unwrap().version == e.version
    }

    fn tint(&self, size: i32, x: i32, z: i32) -> Option<Arc<Tints>> {
        let size = size.max(1024);
        let k = (size, x.div_euclid(size), z.div_euclid(size));
        if let Some(t) = self.tints.lock().unwrap().get(&k) {
            return Some(t);
        }
        let t = Arc::new(Tints::new(&self.terrain, k.0, k.1, k.2)?);
        self.tints.lock().unwrap().put(k, t.clone());
        Some(t)
    }

    /// 一列方块，套上改动。
    fn edited(&self, e: &Edits, cx: i32, cz: i32) -> Option<Arc<Column>> {
        let changes = e.map.get(&(cx, cz));
        // 挖开的地方把矿露出来
        let mut open = 0;
        for &k in changes.iter().flat_map(|c| c.keys()) {
            let (x, y, z) = world::height::uncell(k);
            world::stream::opened(self.terrain.height(), [cx * 16 + x as i32, y, cz * 16 + z as i32], |at, m| {
                if at == (cx, cz) {
                    open |= m;
                }
            });
        }
        let mut col = self.terrain.column(cx, cz, open)?;
        if let Some(c) = changes {
            let m = Arc::make_mut(&mut col);
            for (&k, &id) in c.iter() {
                let (x, y, z) = world::height::uncell(k);
                m.set(x, y, z, id);
            }
        }
        Some(col)
    }

    fn chunk(&self, e: &Edits, cx: i32, cz: i32) -> Option<Arc<Chunk>> {
        if let Some(c) = self.chunks.lock().unwrap().get(&(cx, cz)) {
            return Some(c);
        }
        let col = self.edited(e, cx, cz)?;
        let looks = self.looks();
        // 整列没东西的停在最低一层下面一格（那里读到基岩，光线到此为止）
        let floor = col.height.min_y() as i16;
        let mut top = Box::new([floor - 1; 256]);
        let mut left = 256;
        for (sy, s) in col.sections.iter().enumerate().rev() {
            let Some(s) = s else { continue };
            for y in (0..16).rev() {
                for (k, t) in top.iter_mut().enumerate() {
                    if *t < floor && looks.of[s[idx(k & 15, y, k >> 4)] as usize].kind != looks::EMPTY {
                        *t = floor + (sy * 16 + y) as i16;
                        left -= 1;
                    }
                }
            }
            if left == 0 {
                break;
            }
        }
        let max = top.iter().copied().max().unwrap() as i32;
        let c = Arc::new(Chunk { col, top, max, tints: self.tint(0, cx * 16, cz * 16)? });
        if self.current(e) {
            self.chunks.lock().unwrap().put((cx, cz), c.clone());
        }
        Some(c)
    }

    fn patch(&self, px: i32, pz: i32) -> Option<Arc<Patch>> {
        if let Some(p) = self.patches.lock().unwrap().get(&(px, pz)) {
            return Some(p);
        }
        let g = self.terrain.grounds(px * PATCH, pz * PATCH, 8, 16)?;
        // 取样点之间还会有高出来的，再加上树
        let (lo, hi) = g.iter().fold((i32::MAX, 0), |(a, b), g| (a.min(g.top), b.max(g.top.max(g.water))));
        let max = hi + if g.iter().all(|g| g.cover == 0 || g.water > g.top) { 6 } else { 34 } + (hi - lo) / 6;
        let p = Arc::new(Patch { max, kinds: std::array::from_fn(|i| kind_of(&g[i])) });
        self.patches.lock().unwrap().put((px, pz), p.clone());
        Some(p)
    }

    /// 某一列改过的格子现在的最高方块。
    fn tops(&self, e: &Edits, cx: i32, cz: i32) -> Option<Arc<Tops>> {
        if let Some(t) = self.tops.lock().unwrap().get(&(cx, cz)) {
            return Some(t);
        }
        let col = self.edited(e, cx, cz)?;
        let at: HashSet<u32> = e.map.get(&(cx, cz))?.keys().map(|k| k & 255).collect();
        let one = |k: u32| {
            let (x, z) = ((k & 15) as usize, (k >> 4) as usize);
            let (y, id) = col.top(x, z);
            (cx * 16 + x as i32, cz * 16 + z as i32, y, id)
        };
        let t: Arc<Tops> = Arc::new(at.into_iter().map(one).collect());
        if self.current(e) {
            self.tops.lock().unwrap().put((cx, cz), t.clone());
        }
        Some(t)
    }

    /// 一块图。None = 数据还没下到。
    pub fn tile(&self, level: i32, tu: i32, tv: i32) -> Option<Tile> {
        profile::zone!("map_tile");
        let mut out = None;
        let mut draw = || out = if level <= 0 { Trace::run(self, level, tu, tv) } else { self.field(level, tu, tv) };
        match &self.source {
            Some(s) => s.low_priority(&mut draw),
            None => draw(),
        }
        out
    }
}

// ---------- 近处：真的方块 ----------

struct Trace<'a> {
    b: &'a Baker,
    looks: &'a Looks,
    edits: Arc<Edits>,
    /// 这块图用到的列：左上角和宽高（列），第一次碰到才取。
    c0: [i32; 2],
    cw: [i32; 2],
    grid: Vec<OnceCell<Option<Arc<Chunk>>>>,
    /// 缺数据了。
    missing: Cell<bool>,
    sky: RefCell<world::fast::Map<(i32, i32), f32>>,
    rays: [([f64; 3], f32); 13],
}

#[derive(Clone, Copy)]
struct Hit {
    color: [f32; 3],
    depth: f32,
    water: f32,
    y: f32,
}

impl Hit {
    const VOID: Hit = Hit { color: [0.01, 0.01, 0.015], depth: 0.0, water: 0.0, y: 0.0 };
}

impl Trace<'_> {
    fn run(b: &Baker, level: i32, tu: i32, tv: i32) -> Option<Tile> {
        let s = (level as f64).exp2();
        let span = SIZE as f64 * s;
        let (u0, v0) = (tu as f64 * span, tv as f64 * span);
        let edits = b.snapshot();
        // 先粗看：每 128 格一段，光线最远从哪开始走
        let cell = |v: f64| (v / PATCH as f64).floor() as i32;
        let (px0, px1) = (cell(u0 - 1.0), cell(u0 + span + 1.0));
        // 最低一层、最高一层离基准面多远
        let height = b.terrain.height();
        let (down, up) = (BASE - height.min_y() as f64, height.end() as f64 - BASE);
        let (pz0, pz1) = (cell(v0 - K * down) - 1, cell(v0 + span + K * up));
        let mut patches = Vec::new();
        let mut missing = false;
        for pz in pz0..=pz1 {
            for px in px0..=px1 {
                let p = b.patch(px, pz);
                missing |= p.is_none();
                let built = (0..64).filter_map(|i| edits.map.get(&(px * 8 + (i & 7), pz * 8 + (i >> 3)))?.keys().map(|&k| world::height::uncell(k).1).max()).max();
                patches.push(p.map(|p| (p.max.max(built.unwrap_or(0)), p)));
            }
        }
        if missing {
            return None;
        }
        let pw = (px1 - px0 + 1) as usize;
        // 每一竖条：从南往北，第一个够高、够得着这块图的地方
        let start = |i: usize| {
            let reach = |j: &usize| ((pz0 + *j as i32) * PATCH) as f64 - K * (patches[j * pw + i].as_ref().unwrap().0 as f64 - BASE) <= v0 + span + s;
            (0..=(pz1 - pz0) as usize).rev().find(reach).map_or(v0 + span, |j| ((pz0 + j as i32 + 1) * PATCH) as f64)
        };
        let starts: Vec<f64> = (0..pw).map(start).collect();
        let far = starts.iter().copied().fold(v0 + span, f64::max);
        let chunk = |v: f64| (v / 16.0).floor() as i32;
        let c0 = [chunk(u0 - 60.0), chunk(v0 - K * down - 20.0)];
        let c1 = [chunk(u0 + span + 20.0), chunk(far + 40.0)];
        let cw = [c1[0] - c0[0] + 1, c1[1] - c0[1] + 1];
        let mut rays = [([0.0, 1.0, 0.0], 1.5); 13];
        for (i, r) in rays.iter_mut().take(12).enumerate() {
            let (e, a) = if i < 6 { (25f64, i as f64 * 60.0) } else { (55f64, i as f64 * 60.0 + 30.0) };
            let (e, a) = (e.to_radians(), a.to_radians());
            *r = ([a.cos() * e.cos(), e.sin(), a.sin() * e.cos()], e.sin() as f32);
        }
        let grid = (0..cw[0] * cw[1]).map(|_| OnceCell::new()).collect();
        let t = Trace { b, looks: b.looks(), edits, c0, cw, grid, missing: Cell::new(false), sky: Default::default(), rays };

        // 多算一圈，轮廓线要看旁边
        const W: usize = SIZE + 2;
        let mut px = vec![Hit::VOID; W * W];
        for x in 0..W {
            for y in 0..W {
                let mut sum = Hit { color: [0.0; 3], depth: 0.0, water: 0.0, y: 0.0 };
                for (k, o) in SAMPLES.iter().enumerate() {
                    let u = u0 + (x as f64 - 1.0 + o[0]) * s;
                    let v = v0 + (y as f64 - 1.0 + o[1]) * s;
                    let i = ((u.floor() as i32).div_euclid(PATCH) - px0) as usize;
                    let h = t.ray(u, v, starts[i.min(pw - 1)], k);
                    (0..3).for_each(|i| sum.color[i] += h.color[i] * 0.25);
                    sum.depth += h.depth * 0.25;
                    sum.water += h.water * 0.25;
                    if k == 0 {
                        sum.y = h.y;
                    }
                }
                px[y * W + x] = sum;
            }
            if t.missing.get() {
                // 一次把这块图要的都叫上
                let n = (cw[0].max(16) * 16) as usize;
                for z in (c0[1] * 16..=c1[1] * 16 + 15).step_by(n) {
                    b.terrain.prefetch(c0[0] * 16 - 16, z - 16, n + 32);
                }
                return None;
            }
        }
        let mut heights = vec![0i16; CELLS * CELLS];
        let mut kinds = vec![0u8; CELLS * CELLS];
        for j in 0..CELLS {
            for i in 0..CELLS {
                let h = px[(j * 4 + 3) * W + i * 4 + 3].y as f64;
                heights[j * CELLS + i] = h as i16;
                let x = (u0 + (i as f64 * 4.0 + 2.0) * s).floor() as i32;
                let z = (v0 + (j as f64 * 4.0 + 2.0) * s + K * (h - BASE)).floor() as i32;
                let (a, c) = ((x.div_euclid(PATCH) - px0).clamp(0, pw as i32 - 1), (z.div_euclid(PATCH) - pz0).clamp(0, pz1 - pz0));
                let p = &patches[c as usize * pw + a as usize].as_ref().unwrap().1;
                kinds[j * CELLS + i] = p.kinds[(z.rem_euclid(PATCH) / 8 * 16 + x.rem_euclid(PATCH) / 8) as usize];
            }
        }
        let mut out = Vec::with_capacity(SIZE * SIZE * 4);
        for y in 1..=SIZE {
            for x in 1..=SIZE {
                let i = y * W + x;
                let p = &px[i];
                let mut c = grade(p.color);
                // 平地上下相邻两个像素本来就差 COS·s
                if [(i - 1, 0.0), (i + 1, 0.0), (i - W, 0.0), (i + W, COS * s)].iter().any(|&(q, o)| p.depth - px[q].depth > 1.5 + o as f32 + 0.6 * s as f32) {
                    let keep = 1.0 - OUTLINE * (-p.water / 6.0).exp();
                    c = c.map(|v| (v as f32 * keep) as u8);
                }
                out.extend([c[0], c[1], c[2], 255]);
            }
        }
        Some(Tile { px: out, heights, kinds })
    }

    fn chunk(&self, cx: i32, cz: i32) -> Option<&Chunk> {
        let (i, j) = (cx - self.c0[0], cz - self.c0[1]);
        if i < 0 || j < 0 || i >= self.cw[0] || j >= self.cw[1] {
            return None;
        }
        let load = || {
            let c = self.b.chunk(&self.edits, cx, cz);
            if c.is_none() {
                self.missing.set(true);
            }
            c
        };
        self.grid[(j * self.cw[0] + i) as usize].get_or_init(load).as_deref()
    }

    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.chunk(x >> 4, z >> 4).map_or(AIR, |c| c.col.get((x & 15) as usize, y, (z & 15) as usize))
    }

    /// 挡光的：它的形状（0 = 整格）。
    #[inline]
    fn solid(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        let o = &self.looks.of[self.block(x, y, z) as usize];
        (o.kind == looks::SOLID).then_some(o.shape)
    }

    /// 从南边高处往下、往北走，看到的第一样东西。
    fn ray(&self, u: f64, v: f64, start: f64, sample: usize) -> Hit {
        let x = u.floor() as i32;
        let fx = u - x as f64;
        let (z0, y0) = (start, BASE + (start - v) / K);
        let mut bz = start.floor() as i32 - 1;
        let mut t = 0.0;
        // 一路上的花草、玻璃
        let (mut over, mut clear) = ([0f32; 3], 1f32);
        let mut water: Option<(f64, i32, i32)> = None;
        loop {
            let Some(c) = self.chunk(x >> 4, bz >> 4) else { return Hit::VOID };
            // 整列都在脚下：一步跨过去
            let north = (bz >> 4) * 16;
            let tn = (z0 - north as f64) / COS;
            if y0 - tn * SIN >= c.max as f64 + 1.0 {
                (bz, t) = (north - 1, tn);
                continue;
            }
            let t_out = (z0 - bz as f64) / COS;
            let top = c.top[((bz & 15) << 4 | x & 15) as usize] as i32;
            if y0 - t_out * SIN >= top as f64 + 1.0 {
                (bz, t) = (bz - 1, t_out);
                continue;
            }
            let t_top = (y0 - top as f64 - 1.0) / SIN;
            let (mut by, mut from_top) = if t_top > t { (top, true) } else { ((y0 - t * SIN).floor() as i32, false) };
            t = t.max(t_top);
            let tints = OnceCell::new();
            loop {
                let id = c.col.get((x & 15) as usize, by, (bz & 15) as usize);
                let o = &self.looks.of[id as usize];
                let t_down = (y0 - by as f64) / SIN;
                let mut hit = o.kind == looks::SOLID;
                let (mut th, mut up) = (t, from_top);
                if hit && o.shape != 0 {
                    let r = enter(self.looks.shapes[o.shape as usize], fx, y0 - by as f64, z0 - bz as f64, t, t_down.min(t_out), from_top);
                    hit = r.is_some();
                    if let Some(r) = r {
                        (th, up) = r;
                    }
                    if o.wet && water.is_none() && (!hit || th > t) {
                        water = Some((t, by, bz));
                    }
                }
                if hit {
                    let (hy, hz) = (y0 - th * SIN, z0 - th * COS);
                    let tints = tints.get_or_init(|| c.tints.at(u, hz));
                    let albedo = face(if up { &o.top } else { &o.side }, o.climate, tints);
                    let light = self.light(o, [x, by, bz], [fx, hy, hz], up, sample);
                    let mut color: [f32; 3] = std::array::from_fn(|i| albedo[i] * light[i]);
                    if clear < 1.0 {
                        let l = luminance(color) / luminance(albedo).max(0.05);
                        color = std::array::from_fn(|i| color[i] * clear + over[i] * l);
                    }
                    let mut h = Hit { color, depth: -(SIN * hy + COS * (hz - self.c0[1] as f64 * 16.0)) as f32, water: 0.0, y: by as f32 };
                    if let Some((tw, wy, wz)) = water {
                        let oz = z0 - tw * COS;
                        let dark = self.blocked([u, y0 - tw * SIN + 1e-4, oz], SUN, SHADOW, true);
                        let open = self.sky_at(x, wy + 1, wz, fx, oz - wz as f64, true);
                        let l = (AMBIENT * (1.0 - OCCLUSION * (1.0 - (0.15 + 0.85 * open))) + if dark { 0.0 } else { SUNLIGHT }) * height_shade(wy as f64 + 1.0);
                        h.water = (th - tw).max(0.0) as f32;
                        h.color = through_water(h.color, tints[2], [l; 3], h.water);
                        h.y = wy as f32;
                    }
                    return h;
                }
                match o.kind {
                    looks::WATER if water.is_none() => water = Some((t, by, bz)),
                    looks::PLANT | looks::GLASS => {
                        let w = if o.kind == looks::PLANT { 0.4 } else { 0.25 };
                        let a = face(&o.top, o.climate, tints.get_or_init(|| c.tints.at(u, bz as f64)));
                        (0..3).for_each(|i| over[i] += clear * w * a[i]);
                        clear *= 1.0 - w;
                        if o.wet && water.is_none() {
                            water = Some((t, by, bz));
                        }
                    }
                    _ => {}
                }
                if t_down < t_out {
                    (by, t, from_top) = (by - 1, t_down, true);
                } else {
                    (bz, t) = (bz - 1, t_out);
                    break;
                }
            }
        }
    }

    /// 打在面上的光。后一组 = (面里的 fx, 世界 y, 世界 z)。
    fn light(&self, o: &looks::Of, [x, by, bz]: [i32; 3], [fx, hy, hz]: [f64; 3], up: bool, sample: usize) -> [f32; 3] {
        let j = JITTER[sample];
        let sun = [SUN[0] + j[0], SUN[1] + j[1], SUN[2] + j[2]];
        let lambert = if up { 1.0 } else { sun[2] / sun[1] };
        let partial = o.shape != 0;
        let oy = if !up { hy } else { 1e-4 + if partial { hy } else { by as f64 + 1.0 } };
        let oz = if up { hz } else { 1e-4 + if partial { hz } else { bz as f64 + 1.0 } };
        let dark = self.blocked([x as f64 + fx, oy, oz], sun, SHADOW, true);
        let (ao, sky) = if up {
            let f = hz - bz as f64;
            (self.ao(|a, b| [x + a, by + 1, bz + b], fx, f), self.sky_at(x, by + 1, bz, fx, f, true))
        } else {
            let f = 1.0 - (hy - by as f64);
            (self.ao(|a, b| [x + a, by - b, bz + 1], fx, f), self.sky_at(x, by, bz + 1, fx, f, false))
        };
        let mut l = lit(if dark { 0.0 } else { lambert as f32 }, ao, sky, hy);
        if o.emission > 0.0 {
            let e = 0.35 + o.emission * 0.85;
            l = l.map(|v| v.max(e));
        }
        if up { l } else { l.map(|v| v * SIDE) }
    }

    /// 四角的环境光遮蔽。at(横, 竖) 是面前那一层的格子。
    fn ao(&self, at: impl Fn(i32, i32) -> [i32; 3], fx: f64, fy: f64) -> f32 {
        let s = |a: i32, b: i32| {
            let p = at(a, b);
            self.solid(p[0], p[1], p[2]).is_some()
        };
        let (n, d, w, e) = (s(0, -1), s(0, 1), s(-1, 0), s(1, 0));
        let c = |a: bool, b: bool, k: bool| if a && b { AO[0] } else { AO[3 - a as usize - b as usize - k as usize] };
        bilinear(c(w, n, s(-1, -1)), c(e, n, s(1, -1)), c(w, d, s(-1, 1)), c(e, d, s(1, 1)), fx, fy)
    }

    /// 能看到多少天：四个角各往上放十几根短光线。
    fn sky_at(&self, x: i32, y: i32, z: i32, fx: f64, f: f64, up: bool) -> f32 {
        if up {
            bilinear(self.corner(x, y, z), self.corner(x + 1, y, z), self.corner(x, y, z + 1), self.corner(x + 1, y, z + 1), fx, f)
        } else {
            bilinear(self.corner(x, y + 1, z), self.corner(x + 1, y + 1, z), self.corner(x, y, z), self.corner(x + 1, y, z), fx, f)
        }
    }

    fn corner(&self, x: i32, y: i32, z: i32) -> f32 {
        let k = ((x - self.c0[0] * 16) << 12 | y, z);
        if let Some(v) = self.sky.borrow().get(&k) {
            return *v;
        }
        let (mut open, mut total) = (0.0, 0.0);
        for (d, w) in &self.rays {
            let o = [x as f64 + d[0] * 1e-3, y as f64 + d[1] * 1e-3, z as f64 + d[2] * 1e-3];
            if !self.blocked(o, *d, SKY_REACH, false) {
                open += w;
            }
            total += w;
        }
        let v = open / total;
        self.sky.borrow_mut().insert(k, v);
        v
    }

    /// 沿着往上的方向走，有没有东西挡着。shapes = 半砖这类按真实形状算。
    fn blocked(&self, o: [f64; 3], d: [f64; 3], reach: f64, shapes: bool) -> bool {
        let mut c = o.map(|v| v.floor() as i32);
        // 高过这一带所有方块就不用走了
        let end = [o[0] + d[0] * reach, o[2] + d[2] * reach];
        let r = |a: f64, b: f64| (a.min(b).floor() as i32 - 1) >> 4..=(a.max(b).floor() as i32 + 1) >> 4;
        let mut top = -1;
        for cz in r(o[2], end[1]) {
            for cx in r(o[0], end[0]) {
                top = self.chunk(cx, cz).map_or(top, |c| top.max(c.max));
            }
        }
        if c[1] > top {
            return false;
        }
        let inv = d.map(|v| 1.0 / v);
        let hits = |c: [i32; 3]| match self.solid(c[0], c[1], c[2]) {
            None => false,
            Some(0) => true,
            Some(s) => !shapes || meets(self.looks.shapes[s as usize], std::array::from_fn(|i| o[i] - c[i] as f64), d, inv),
        };
        if hits(c) {
            return true;
        }
        let step = d.map(|v| if v > 0.0 { 1 } else { -1 });
        let delta = inv.map(f64::abs);
        let first = |i: usize| {
            if d[i] == 0.0 {
                f64::MAX
            } else if d[i] > 0.0 {
                (c[i] as f64 + 1.0 - o[i]) * delta[i]
            } else {
                (o[i] - c[i] as f64) * delta[i]
            }
        };
        let mut next: [f64; 3] = std::array::from_fn(first);
        loop {
            let a = if next[0] < next[1] && next[0] < next[2] {
                0
            } else if next[1] < next[2] {
                1
            } else {
                2
            };
            if next[a] > reach {
                return false;
            }
            c[a] += step[a];
            next[a] += delta[a];
            if c[1] > top {
                return false;
            }
            if hits(c) {
                return true;
            }
        }
    }
}

fn bilinear(a: f32, b: f32, c: f32, d: f32, fx: f64, fy: f64) -> f32 {
    let (t, l) = (a + (b - a) * fx as f32, c + (d - c) * fx as f32);
    t + (l - t) * fy as f32
}

/// 视线在这一格里先碰到哪个盒子：(距离, 是不是顶面)。y、z = 光线起点相对这一格。
fn enter(boxes: &[[f32; 6]], fx: f64, y: f64, z: f64, t_in: f64, t_out: f64, in_top: bool) -> Option<(f64, bool)> {
    let mut best: Option<(f64, bool)> = None;
    for b in boxes.iter().map(|b| b.map(|v| v as f64)) {
        if fx < b[0] || fx >= b[3] {
            continue;
        }
        let (top, south) = ((y - b[4]) / SIN, (z - b[5]) / COS);
        let a = t_in.max(top).max(south);
        let e = t_out.min((y - b[1]) / SIN).min((z - b[2]) / COS);
        if a < e && best.is_none_or(|v| a < v.0) {
            best = Some((a, if a == t_in { in_top } else { top >= south }));
        }
    }
    best
}

fn meets(boxes: &[[f32; 6]], p: [f64; 3], d: [f64; 3], inv: [f64; 3]) -> bool {
    boxes.iter().any(|b| {
        let (mut near, mut far) = (0f64, f64::MAX);
        for i in 0..3 {
            if d[i] == 0.0 {
                if p[i] < b[i] as f64 || p[i] > b[i + 3] as f64 {
                    return false;
                }
                continue;
            }
            let (a, c) = ((b[i] as f64 - p[i]) * inv[i], (b[i + 3] as f64 - p[i]) * inv[i]);
            near = near.max(a.min(c));
            far = far.min(a.max(c));
        }
        near <= far
    })
}

// ---------- 远处：高度图 ----------

/// 影子最多拖几格。
const CAST: usize = 24;

/// 高度图的一格：(看得见的高度, 地面, 顶面颜色, 侧面颜色)。
type Spot = (i32, i32, [f32; 3], [f32; 3]);

fn spot(looks: &Looks, g: &Ground, crown: (i32, BlockId), t: &[[f32; 3]; 3]) -> Spot {
    let o = &looks.of[g.id as usize];
    let (top, side) = (face(&o.top, o.climate, t), face(&o.side, o.climate, t));
    if g.water > g.top {
        // 水面当成一块有颜色的平地：水色不吃太阳的暖色，所以先除掉
        let flat = lit(1.0, 1.0, 1.0, 64.0);
        let w = through_water(top, t[2], flat.map(|v| (AMBIENT + SUNLIGHT) / v), ((g.water - g.top) as f64 / SIN) as f32);
        return (g.water, g.water, w, w);
    }
    if crown.1 != AIR {
        let l = &looks.of[crown.1 as usize];
        return (crown.0.max(g.top), g.top, face(&l.top, l.climate, t), face(&l.side, l.climate, t));
    }
    (g.top, g.top, top, side)
}

/// 越远越不像方块、越像地图：水按深浅上色（不然一条纬度一个颜色，深海又全一样），陆地的颜色收一收。
fn natural(c: [f32; 3], g: &Ground, level: i32) -> [f32; 3] {
    let t = ((level - 3) as f32 / 3.0).clamp(0.0, 1.0);
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
    if g.water <= g.top {
        let l = luminance(c);
        return mix(c, c.map(|v| l + (v - l) * 0.72), t);
    }
    // 深度（格）→ 想要的颜色；深海那头大陆架以外 57 格封顶
    const SEA: [(f32, [f32; 3]); 5] = [(0.0, [0.110, 0.315, 0.370]), (8.0, [0.062, 0.235, 0.340]), (28.0, [0.028, 0.135, 0.250]), (44.0, [0.014, 0.070, 0.165]), (57.0, [0.008, 0.036, 0.098])];
    let d = (g.water - g.top) as f32;
    let want = if g.sea {
        let i = SEA.iter().skip(1).position(|s| d < s.0).unwrap_or(3);
        let (a, b) = (SEA[i], SEA[i + 1]);
        mix(a.1, b.1, ((d - a.0) / (b.0 - a.0)).min(1.0))
    } else {
        [0.030, 0.150, 0.270]
    };
    let flat = lit(1.0, 1.0, 1.0, 64.0);
    mix(c, mix(std::array::from_fn(|i| want[i] / flat[i]), c, 0.15), t)
}

impl Square {
    fn new() -> Self {
        let n = SQ * SQ;
        Self { h: Vec::with_capacity(n), ground: Vec::with_capacity(n), top: Vec::with_capacity(n), side: Vec::with_capacity(n), kind: Vec::with_capacity(n) }
    }

    fn push(&mut self, s: Spot, kind: u8) {
        self.h.push(s.0 as i16);
        self.ground.push(s.1 as i16);
        self.top.push(pack(s.2));
        self.side.push(pack(s.3));
        self.kind.push(kind);
    }
}

impl Baker {
    /// 这一级里一块 64 格的最高处（粗看）。
    fn rough(&self, level: i32, sx: i32, sz: i32) -> Option<i32> {
        let k = (level, sx, sz);
        if let Some(r) = self.rough.lock().unwrap().get(&k) {
            return Some(*r);
        }
        let s = 1i32 << level;
        let (x, z) = (sx * SQ as i32 * s, sz * SQ as i32 * s);
        let g = if level >= 4 { self.terrain.sketch(x, z, 8 * s, 8)? } else { self.terrain.grounds(x, z, 8 * s, 8)? };
        let (lo, hi) = g.iter().fold((i32::MAX, 0), |(a, b), g| (a.min(g.top.max(g.water)), b.max(g.top.max(g.water))));
        let r = hi + 34 + (hi - lo) / 3;
        self.rough.lock().unwrap().put(k, Arc::new(r));
        Some(r)
    }

    fn square(&self, e: &Edits, level: i32, sx: i32, sz: i32) -> Option<Arc<Square>> {
        let k = (level, sx, sz);
        if let Some(r) = self.squares.lock().unwrap().get(&k) {
            return Some(r);
        }
        let s = 1i32 << level;
        let (x0, z0) = (sx * SQ as i32 * s, sz * SQ as i32 * s);
        let q = if level >= 7 { self.far_square(s, x0, z0)? } else { self.near_square(e, level, x0, z0)? };
        let q = Arc::new(q);
        if level > 4 || self.current(e) {
            self.squares.lock().unwrap().put(k, q.clone());
        }
        Some(q)
    }

    /// 细一倍地取，四个合成一个，海岸线才不毛。
    fn far_square(&self, s: i32, x0: i32, z0: i32) -> Option<Square> {
        let (looks, tints) = (self.looks(), self.tint(SQ as i32 * s, x0, z0)?);
        let n = SQ * 2;
        let mut g = self.terrain.sketch(x0, z0, s / 2, n)?;
        // 给了树林的由 wooded 掺颜色
        let crowns = if self.groves().is_none() { world::lod::canopy(&self.terrain, n, &mut g, s.ilog2() - 1, x0, z0, &Default::default()) } else { vec![(0, AIR); n * n] };
        let mut q = Square::new();
        for j in 0..SQ {
            for i in 0..SQ {
                let (mut h, mut top) = (0, [0f32; 3]);
                for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (ii, jj) = (i * 2 + a, j * 2 + b);
                    let (g, crown) = (&g[jj * n + ii], crowns[jj * n + ii]);
                    let (x, z) = (x0 + ii as i32 * s / 2 + s / 4, z0 + jj as i32 * s / 2 + s / 4);
                    let t = tints.at(x as f64, z as f64);
                    let c = spot(looks, g, crown, &t);
                    let color = natural(self.wooded(g, x, z, &t, c.2), g, 7);
                    h += c.0;
                    (0..3).for_each(|k| top[k] += color[k] * 0.25);
                }
                q.push((h / 4, h / 4, top, top), kind_of(&g[(j * 2 + 1) * n + i * 2 + 1]));
            }
        }
        Some(q)
    }

    fn near_square(&self, e: &Edits, level: i32, x0: i32, z0: i32) -> Option<Square> {
        let s = 1i32 << level;
        let (looks, tints) = (self.looks(), self.tint(SQ as i32 * s, x0, z0)?);
        // 树冠会从旁边伸过来，多取一圈
        let m = (16 >> level).max(1) as usize;
        let n = SQ + 2 * m;
        let (gx, gz) = (x0 - m as i32 * s, z0 - m as i32 * s);
        let mut ground = self.terrain.grounds(gx, gz, s, n)?;
        let mut over = world::lod::TopOverrides::new();
        let mut cells: HashMap<usize, (i32, BlockId, i32)> = HashMap::new();
        let floor = self.terrain.height().min_y();
        if level <= 4 && !e.map.is_empty() {
            let last = SQ as i32 * s - 1;
            let (cx, cz) = (x0 >> 4..=(x0 + last) >> 4, z0 >> 4..=(z0 + last) >> 4);
            for &(i, j) in e.map.keys().filter(|c| cx.contains(&c.0) && cz.contains(&c.1)) {
                for &(x, z, y, id) in self.tops(e, i, j)?.iter() {
                    over.insert((x, z), (y, id));
                    let k = ((z - gz) >> level) as usize * n + ((x - gx) >> level) as usize;
                    let c = cells.entry(k).or_insert((floor - 1, AIR, 0));
                    c.2 += 1;
                    if y > c.0 {
                        (c.0, c.1) = (y, id);
                    }
                }
            }
        }
        // 给了树林的，再远由 wooded 掺颜色
        let mut crowns = if level <= 3 || self.groves().is_none() { world::lod::canopy(&self.terrain, n, &mut ground, level as u32, gx, gz, &over) } else { vec![(0, AIR); n * n] };
        for (k, (y, id, count)) in cells {
            let g = &mut ground[k];
            // 只有零星几格改过、又没高出来的，看不出来
            if y < floor || y <= g.top.max(g.water) && count * 3 < s * s {
                continue;
            }
            crowns[k] = (0, AIR);
            let st = reg().state(id);
            *g = if st.water() && !st.flag(world::blocks::flag::SOLID_RENDER) { Ground { top: g.top.min(y - 1), water: y, ..*g } } else { Ground { top: y, id, fill: id, water: -1, ..*g } };
        }
        let mut q = Square::new();
        for j in m..m + SQ {
            for i in m..m + SQ {
                let g = &ground[j * n + i];
                let (x, z) = (gx + i as i32 * s + s / 2, gz + j as i32 * s + s / 2);
                let t = tints.at(x as f64, z as f64);
                let crown = crowns[j * n + i];
                let mut c = spot(looks, g, crown, &t);
                if level == 3 && crown.1 != AIR
                    && let Some(groves) = self.groves()
                {
                    c.2 = face(&groves[self.terrain.forest(x, z, g).0], 2, &t);
                }
                if level >= 4 {
                    c.2 = natural(self.wooded(g, x, z, &t, c.2), g, level);
                }
                q.push(c, kind_of(g));
            }
        }
        Some(q)
    }

    /// 一格比树宽了：按疏密把树叶的颜色掺进去（树之间有影子，掺的是暗一点的）。
    fn wooded(&self, g: &Ground, x: i32, z: i32, tints: &[[f32; 3]; 3], c: [f32; 3]) -> [f32; 3] {
        let Some(groves) = self.groves() else { return c };
        if g.water > g.top || g.cover == 0 {
            return c;
        }
        let (kind, density) = self.terrain.forest(x, z, g);
        let d = (density * 1.15).min(0.95);
        if d < 0.02 {
            return c;
        }
        let leaf = face(&groves[kind], 2, tints);
        std::array::from_fn(|i| c[i] + (leaf[i] * 0.8 - c[i]) * d)
    }

    /// 生成器给的每种树林平均是什么颜色（各种树按比例混）；没给是 None。
    fn groves(&self) -> Option<&[Face]> {
        let mix = |kinds: Vec<world::trees::Kind>| {
            let (mut f, mut sum) = (Face::default(), 0.0);
            for kind in kinds {
                let shape = world::trees::shape(kind, world::trees::STAGES, 0);
                let l = &self.looks().of[shape.cells[shape.branches].1 as usize];
                // 橙的杨树、粉的樱花比绿叶亮得多，照实平均整片林子会变成棕色，所以少算一点
                let w = if l.climate == 0 { 0.35 } else { 1.0 };
                for k in 0..3 {
                    f.plain[k] += l.top.plain[k] * w;
                    f.tinted[k] += l.top.tinted[k] * w;
                }
                sum += w;
            }
            Face { plain: f.plain.map(|v| v / sum), tinted: f.tinted.map(|v| v / sum) }
        };
        self.groves.get_or_init(|| Some(self.terrain.forests()?.into_iter().map(mix).collect())).as_deref()
    }

    fn field(&self, level: i32, tu: i32, tv: i32) -> Option<Tile> {
        let s = 1i32 << level;
        let sf = s as f64;
        let sq = SQ as i32;
        let size = SIZE as i32;
        let edits = self.snapshot();
        // 坐标都以“格”为单位
        let (u0, v0) = (tu * size, tv * size);
        let k = K / sf;
        let cast_z = CAST as i32 * 6 / 10 + 1;
        let (sx0, sx1) = ((u0 - CAST as i32 - 4).div_euclid(sq), (u0 + size + 4).div_euclid(sq));
        let height = self.terrain.height();
        let sz0 = (v0 - (k * (BASE - height.min_y() as f64)) as i32 - 5).div_euclid(sq);
        let sz1 = (v0 + size + (k * (height.end() as f64 - BASE)) as i32 + cast_z).div_euclid(sq);
        let (nx, nz) = ((sx1 - sx0 + 1) as usize, (sz1 - sz0 + 1) as usize);
        let at = |i: usize| (sx0 + (i % nx) as i32, sz0 + (i / nx) as i32);
        let high: Vec<Option<i32>> = (0..nx * nz).map(|i| self.rough(level, at(i).0, at(i).1)).collect();
        if high.iter().any(|h| h.is_none()) {
            return None;
        }
        // 画面上碰不到这块图（影子也算）的不用细算
        let used = |i: usize| (at(i).1 * sq - cast_z) as f64 - k * (high[i].unwrap() as f64 - BASE) <= (v0 + size) as f64;
        let grid: Vec<Option<Option<Arc<Square>>>> = (0..nx * nz).map(|i| used(i).then(|| self.square(&edits, level, at(i).0, at(i).1))).collect();
        if grid.iter().any(|g| matches!(g, Some(None))) {
            return None;
        }
        let grid: Vec<Option<Arc<Square>>> = grid.into_iter().map(|g| g.flatten()).collect();
        let (gx0, gz0) = (sx0 * sq, sz0 * sq);
        let (w, rows) = (nx * SQ, nz * SQ);
        // 拼成一整张，后面查得快
        let mut h = vec![0i16; w * rows];
        let mut ground = vec![0i16; w * rows];
        for (g, q) in grid.iter().enumerate() {
            let Some(q) = q else { continue };
            for r in 0..SQ {
                let o = ((g / nx) * SQ + r) * w + g % nx * SQ;
                h[o..o + SQ].copy_from_slice(&q.h[r * SQ..][..SQ]);
                ground[o..o + SQ].copy_from_slice(&q.ground[r * SQ..][..SQ]);
            }
        }
        // 最南边有内容的一行
        let end = (0..nz).rev().find(|j| grid[j * nx..][..nx].iter().any(|g| g.is_some())).map_or(0, |j| (j + 1) * SQ);

        // 远处地势看起来太平：越远越夸张
        let l = level as f32;
        let hill = ((l - 1.0) / 3.0).clamp(0.0, 1.0);
        let steep = if level <= 3 { 1.0 } else { 1.0 + (l - 3.0) * 0.4 };
        let light = |x: usize, z: usize| -> [f32; 3] {
            let at = |a: &[i16], dx: i32, dz: i32| a[((z as i32 + dz).clamp(0, rows as i32 - 1) as usize) * w + (x as i32 + dx).clamp(0, w as i32 - 1) as usize] as f32;
            let here = at(&h, 0, 0);
            let mut direct = 1.0;
            if hill > 0.0 {
                let d = steep / (2.0 * s as f32);
                let (gx, gz) = ((at(&ground, 1, 0) - at(&ground, -1, 0)) * d, (at(&ground, 0, 1) - at(&ground, 0, -1)) * d);
                let n = glam::Vec3::new(-gx, 1.0, -gz).normalize();
                let lambert = (n.dot(glam::Vec3::from(SUN.map(|v| v as f32))) / SUN[1] as f32).clamp(0.3, 1.4);
                direct = 1.0 + (lambert - 1.0) * hill;
            }
            // 影子：朝太阳走，地势高过光线就挡住，边缘软一点
            let (dx, dz) = (-0.878f32, 0.479f32);
            let rise = (SUN[1] / (SUN[0] * SUN[0] + SUN[2] * SUN[2]).sqrt()) as f32 * s as f32;
            let mut shade = 1.0f32;
            let mut t = 1.0f32;
            while t < CAST as f32 && shade > 0.0 {
                let o = at(&h, (dx * t).round() as i32, (dz * t).round() as i32);
                let over = (o - here - rise * t) / (rise * 0.6).max(1.0);
                shade = shade.min(1.0 - over.clamp(0.0, 1.0));
                t += if t < 8.0 { 1.0 } else { 2.0 };
            }
            // 露天程度：八个方向看出去，最近几圈里最高的仰角
            let mut closed = 0.0;
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let len = if dx != 0 && dz != 0 { 1.414f32 } else { 1.0 };
                let up = |r: i32| (at(&h, dx * r, dz * r) - here) * steep / (r as f32 * len * s as f32);
                let best = [1, 2, 4].map(up).into_iter().fold(0f32, f32::max);
                closed += best / (1.0 + best * best).sqrt();
            }
            lit(direct * shade, 1.0, 1.0 - closed / 8.0, here as f64)
        };

        const SUB: usize = 4;
        const NONE: u32 = u32::MAX;
        let mut px = vec![[0f32; 3]; SIZE * SIZE];
        let mut depth = vec![0f32; SIZE * SIZE];
        let mut heights = vec![0i16; CELLS * CELLS];
        let mut kinds = vec![0u8; CELLS * CELLS];
        // 一竖条：每个小格记住是哪一行的顶（偶数）还是侧面（奇数）
        let mut line = vec![NONE; SIZE * SUB];
        let mut shaded: Vec<Option<[f32; 3]>> = vec![None; rows];
        let box_side = (SUN[2] / SUN[1]) as f32 * SIDE;
        for x in 0..SIZE {
            let cx = (u0 + x as i32 - gx0) as usize;
            line.fill(NONE);
            shaded.fill(None);
            let v_of = |z: usize, y: i16| (((z as i32 + gz0 - v0) as f64 - k * (y as f64 - BASE)) * SUB as f64).round().clamp(0.0, (SIZE * SUB) as f64) as usize;
            for z in 0..end {
                let y = h[z * w + cx];
                let (a, b) = (v_of(z, y), v_of(z + 1, y));
                line[a..b].fill(z as u32 * 2);
                let next = if z + 1 < end { h[(z + 1) * w + cx] } else { 0 };
                if next < y {
                    line[b..v_of(z + 1, next).max(b)].fill(z as u32 * 2 + 1);
                }
            }
            for py in 0..SIZE {
                let (mut c, mut d) = ([0f32; 3], 0f32);
                for sub in 0..SUB {
                    let at = line[py * SUB + sub];
                    if at == NONE {
                        continue;
                    }
                    let (z, side) = ((at / 2) as usize, at & 1 != 0);
                    let Some(q) = &grid[z / SQ * nx + cx / SQ] else { continue };
                    let i = z % SQ * SQ + cx % SQ;
                    let l = *shaded[z].get_or_insert_with(|| light(cx, z));
                    let (mut a, mut f) = (unpack(q.top[i]), 1.0);
                    if side {
                        let e = unpack(q.side[i]);
                        a = std::array::from_fn(|k| e[k] + (a[k] - e[k]) * hill);
                        f = box_side + (1.0 - box_side) * hill;
                    }
                    (0..3).for_each(|k| c[k] += a[k] * l[k] * f / SUB as f32);
                    let y = h[z * w + cx];
                    let v = (v0 - gz0 + py as i32) as f64 + (sub as f64 + 0.5) / SUB as f64;
                    d -= (SIN * y as f64 + COS * (v * sf + K * (y as f64 - BASE))) as f32 / SUB as f32;
                    if sub == 2 && x % 4 == 2 && py % 4 == 2 {
                        let o = py / 4 * CELLS + x / 4;
                        heights[o] = y;
                        kinds[o] = q.kind[i];
                    }
                }
                px[py * SIZE + x] = c;
                depth[py * SIZE + x] = d;
            }
        }
        let line = if level <= 3 { OUTLINE * [0.0, 0.75, 0.5, 0.25][level as usize] } else { 0.0 };
        let mut out = Vec::with_capacity(SIZE * SIZE * 4);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let i = y * SIZE + x;
                let mut c = grade(px[i]);
                if line > 0.0 {
                    let near = |ok: bool, q: usize| ok && depth[i] - depth[q.min(SIZE * SIZE - 1)] > 1.5 + 0.8 * s as f32;
                    if near(x > 0, i.wrapping_sub(1)) || near(x + 1 < SIZE, i + 1) || near(y > 0, i.wrapping_sub(SIZE)) || near(y + 1 < SIZE, i + SIZE) {
                        c = c.map(|v| (v as f32 * (1.0 - line)) as u8);
                    }
                }
                out.extend([c[0], c[1], c[2], 255]);
            }
        }
        Some(Tile { px: out, heights, kinds })
    }
}
