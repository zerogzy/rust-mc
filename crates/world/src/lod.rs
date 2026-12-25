//! 远景 LOD：近处 view 区块是完整方块（第 0 级），往外每一级半径和格子都放大一倍。
//!
//! - 第 L 级（L ≥ 1）一个格子水平 2^(L−1) 格、竖直最多 4 格；一块“瓦片”是 16×16 个格子。第 1 级和近处一样细，只是不加载方块、只画外形。
//! - 第 L 级只负责半径 [R(L-1), R(L)) 这一圈，R(L) = R0 × 2^L；渲染时按水平距离逐像素裁掉不归自己管的部分，
//!   所以两级之间不会重叠闪烁。加载时每圈内外各多留一块瓦片，移动时来得及补。
//! - 飞得快来不及补时：不归自己管了的瓦片先不扔，等那块地方有别的级到了显卡上再扔；
//!   哪级哪块能画记在 `cover` 里交给显卡，该画的那级还没到的地方就用别的级顶上，不会空着。
//! - 远景只看地表：直接用地形的层高和玩家改过的地表算，不生成完整区块，所以很快。

use crate::mesh::{P, SectionMesh, mesh_section, pidx};
use crate::stream::RETRY;
use crate::flora;
use crate::terrain_gen::{Ground, Planet, Terrain};
use crate::trees;
use crate::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

pub fn horizontal_log2(level: u32) -> u32 {
    level - 1
}

pub fn vertical_log2(level: u32) -> u32 {
    (level - 1).min(2)
}

/// 第 `level` 级负责的外半径（格）。
pub fn radius(base: f32, level: u32) -> f32 {
    base * (1u32 << level) as f32
}

pub struct LodMesh {
    pub level: u32,
    /// 区段在世界里的原点（格）。
    pub origin: [i32; 3],
    pub h_log2: u32,
    pub v_log2: u32,
    pub mesh: SectionMesh,
}

pub enum LodEvent {
    Mesh(LodMesh),
    /// (级, 瓦片 x, 竖直序号, 瓦片 z)
    Remove([i32; 4]),
}

/// 玩家改过的地表：(x, z) → (最高方块 y, 方块)。远景在这一格取样时用它代替地形公式。
pub type TopOverrides = HashMap<(i32, i32), (i32, BlockId)>;

/// 远景里一格上方的树冠：叶子从 lo 到 hi；下面是树干（AIR = 空着）。`leaf` 是 AIR 就是没有树冠。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crown {
    pub lo: i32,
    pub hi: i32,
    pub leaf: BlockId,
    pub trunk: BlockId,
}

impl Crown {
    /// 最高处比任何世界都低：和地面的高度取最大值时不起作用。
    pub const NONE: Crown = Crown { lo: 0, hi: i32::MIN, leaf: AIR, trunk: AIR };

    pub fn is_none(&self) -> bool {
        self.leaf == AIR
    }
}

/// n×n 格上的树冠，cell = 一格宽 2^cell。生成器自己会给的用它的，真实地球按植被长。
fn crowns(terrain: &Terrain, n: usize, ground: &mut [Ground], cell: u32, x0: i32, z0: i32, overrides: &TopOverrides) -> Vec<Crown> {
    let s = 1i32 << cell;
    if let Some(mut crowns) = terrain.cover(x0, z0, s, n, ground) {
        // 玩家改过、现在最高的不是树叶：原来的树没了
        if !overrides.is_empty() {
            for (k, c) in crowns.iter_mut().enumerate() {
                let at = (x0 + (k % n) as i32 * s + s / 2, z0 + (k / n) as i32 * s + s / 2);
                if overrides.get(&at).is_some_and(|o| !is_leaf(o.1)) {
                    *c = Crown::NONE;
                }
            }
        }
        return crowns;
    }
    let mut crowns = vec![Crown::NONE; n * n];
    if let Some(e) = terrain.planet() {
        forest(e, n, ground, &mut crowns, cell, x0, z0, overrides);
    }
    crowns
}

/// n×n 格上的树，cell = 一格宽 2^cell。前三级（1、2、4 格）和近处是同一棵树（按坐标算，位置、种类都一样）；再远的一格比一棵树还宽，按疏密铺树冠。
fn forest(e: &Planet, n: usize, ground: &[Ground], crowns: &mut [Crown], cell: u32, x0: i32, z0: i32, overrides: &TopOverrides) {
    if ground.iter().all(|g| g.cover == 0) {
        return;
    }
    let s = 1i32 << cell;
    let span = s * n as i32;
    if cell <= 2 {
        let g0 = |v: i32| v.div_euclid(flora::GRID);
        // 同一列的气候一样
        let mut codes: HashMap<(i32, i32), &'static str> = HashMap::new();
        for gz in g0(z0 - 8)..=g0(z0 + span + 8) {
            for gx in g0(x0 - 8)..=g0(x0 + span + 8) {
                let (x, z) = flora::place(gx, gz);
                let at = |v: i32, o: i32| ((v - o) >> cell).clamp(0, n as i32 - 1) as usize;
                let g = &ground[at(z, z0) * n + at(x, x0)];
                if g.cover == 0 || e.cleared(x, z) {
                    continue;
                }
                let code = *codes.entry((x >> 4, z >> 4)).or_insert_with(|| e.code(x, z));
                let Some(t) = flora::tree(gx, gz, g, code) else { continue };
                // 砍掉了的
                if overrides.get(&(x, z)).is_some_and(|o| o.0 < t.y + 2 || !is_leaf(o.1)) {
                    continue;
                }
                let shape = trees::shape(t.kind, t.stage, t.variant);
                let leaf = shape.cells[shape.branches].1;
                for &[cx, cz, lo, hi] in &shape.crown {
                    let (px, pz) = (x + cx as i32 - x0 - s / 2, z + cz as i32 - z0 - s / 2);
                    if px < 0 || pz < 0 || (px | pz) & (s - 1) != 0 || px >= span || pz >= span {
                        continue;
                    }
                    let c = &mut crowns[(pz >> cell) as usize * n + (px >> cell) as usize];
                    let (lo, hi) = (t.y + lo as i32, t.y + hi as i32);
                    *c = if c.is_none() { Crown { lo, hi, leaf, trunk: c.trunk } } else { Crown { lo: c.lo.min(lo), hi: c.hi.max(hi), ..*c } };
                }
                if cell <= 1 && (0..span).contains(&(x - x0)) && (0..span).contains(&(z - z0)) {
                    let c = &mut crowns[at(z, z0) * n + at(x, x0)];
                    c.trunk = log_of(t.kind);
                    if c.is_none() {
                        (c.lo, c.hi, c.leaf) = (t.y + shape.low, t.y + shape.high, leaf);
                    }
                }
            }
        }
        if cell == 2 {
            // 一公里外看不见树冠底下：一直填到地面，少画树冠底和被盖住的地
            crowns.iter_mut().zip(ground).filter(|(c, _)| !c.is_none()).for_each(|(c, g)| c.lo = g.top + 1);
        }
        return;
    }
    let code = e.code(x0 + span / 2, z0 + span / 2);
    let zone = flora::zone(code);
    for (k, g) in ground.iter().enumerate() {
        let (x, z) = (x0 + (k % n) as i32 * s + s / 2, z0 + (k / n) as i32 * s + s / 2);
        let d = flora::density(g.cover, zone);
        // 稀稀拉拉的树再远就看不见了
        if d == 0.0 || g.water > g.top || g.id != GRASS && g.cover != 95 || cell > 3 && d < 0.3 {
            continue;
        }
        // 四格一簇，一样高、一样的树：连成整片画，边少
        let (bx, bz) = (x >> (cell + 1), z >> (cell + 1));
        let h = trees::hash01(bx, bz, 301);
        if h >= if d > 0.3 { d } else { d * 1.6 } {
            continue;
        }
        let kind = flora::species(zone, g.cover, bx << (cell + 1), bz << (cell + 1), trees::hash01(bx, bz, 302));
        let shape = trees::shape(kind, trees::STAGES, (h * 997.0) as u8);
        let top = g.top + (shape.high as f32 * (0.6 + 0.35 * trees::hash01(bx, bz, 303))) as i32;
        crowns[k] = Crown { lo: g.top + 1, hi: top, leaf: shape.cells[shape.branches].1, trunk: AIR };
    }
}

/// 地图用：n×n 格每格的树冠顶和树叶（没有 = AIR），同远景一样的算法；盖着雪、结了冰的地面在 `ground` 里换掉。
pub fn canopy(terrain: &Terrain, n: usize, ground: &mut [Ground], cell: u32, x0: i32, z0: i32, overrides: &TopOverrides) -> Vec<(i32, BlockId)> {
    crowns(terrain, n, ground, cell, x0, z0, overrides).iter().map(|c| if c.is_none() { (0, AIR) } else { (c.hi, c.leaf) }).collect()
}

pub(crate) fn is_leaf(id: BlockId) -> bool {
    crate::visual::visuals().skip[id as usize] == 4
}

fn log_of(k: trees::Kind) -> BlockId {
    reg().default_of(&format!("{}_log", k.wood())).unwrap_or(AIR)
}

/// 生成一块瓦片的全部非空区段，和这一块最高到哪。None = 地形数据还在下载。
pub fn mesh_tile(terrain: &Terrain, level: u32, tx: i32, tz: i32, overrides: &TopOverrides) -> Option<(Vec<LodMesh>, i32)> {
    profile::zone!("lod_tile");
    let hl = horizontal_log2(level);
    let vl = vertical_log2(level);
    let s = 1i32 << hl;
    let sv = 1i32 << vl;
    let x0 = tx * 16 * s;
    let z0 = tz * 16 * s;

    let mut ground = terrain.grounds(x0 - s, z0 - s, s, P)?;
    let mut crowns = crowns(terrain, P, &mut ground, hl, x0 - s, z0 - s, overrides);
    for j in 0..P {
        for i in 0..P {
            let wx = x0 + (i as i32 - 1) * s + s / 2;
            let wz = z0 + (j as i32 - 1) * s + s / 2;
            if let Some(&(h, id)) = overrides.get(&(wx, wz)) {
                let g = &mut ground[j * P + i];
                if is_leaf(id) {
                    // 树冠：地面还是原来的，上面盖几格叶子（自然长的树已经有了）
                    let c = &mut crowns[j * P + i];
                    if c.is_none() && h > g.top {
                        *c = Crown { lo: (h - 3).max(g.top + 1), hi: h, leaf: id, trunk: AIR };
                    }
                    continue;
                }
                crowns[j * P + i] = Crown { trunk: AIR, ..crowns[j * P + i] };
                *g = if reg().states[id as usize].fluid != 0 {
                    Ground { top: g.top.min(h - 1), water: h, ..*g }
                } else {
                    Ground { top: h, id, fill: if id == GRASS { DIRT } else { id }, water: -1, ..*g }
                };
            }
        }
    }
    let sea = crate::terrain_gen::water();
    let height = |g: &Ground| g.top.max(g.water);
    let min_h = ground.iter().map(height).min().unwrap();
    let max_h = ground.iter().map(height).chain(crowns.iter().map(|c| c.hi)).max().unwrap();
    let center = |cy: i32| cy * sv + sv / 2;

    let mut out = Vec::new();
    let mut padded = vec![AIR; P * P * P];
    let (world, tall) = (terrain.height(), 16 * sv);
    let bottom = world.min_y().div_euclid(tall);
    let end = (world.end() + tall - 1).div_euclid(tall);
    for sy in (min_h.div_euclid(tall) - 1).max(bottom)..end.min(max_h.div_euclid(tall) + 2) {
        let first = sy * 16 - 1;
        let last = sy * 16 + 16;
        if center(first) > max_h || center(last) <= min_h {
            continue; // 全是空气，或者连边框都全是实心：没有面
        }
        for py in 0..P {
            let cy = first + py as i32;
            let cyc = center(cy);
            let above = center(cy + 1);
            for j in 0..P {
                for i in 0..P {
                    let g = &ground[j * P + i];
                    let h = height(g);
                    let b = if cy * sv < world.min_y() {
                        BEDROCK
                    } else if cyc > h {
                        let c = &crowns[j * P + i];
                        let floor = cy * sv;
                        if floor <= c.hi && floor + sv > c.lo {
                            c.leaf
                        } else if floor <= c.lo && c.trunk != AIR {
                            c.trunk
                        } else {
                            AIR
                        }
                    } else if g.water > g.top {
                        sea
                    } else if above > h {
                        g.id // 粗格子里最上面那一格
                    } else if cyc >= g.top - 8 {
                        if g.id == GRASS { GRASS } else { g.fill }
                    } else {
                        STONE
                    };
                    padded[pidx(i, py, j)] = b;
                }
            }
        }
        if let Some(mesh) = mesh_section(&padded, [tx, sy, tz], true, false) {
            out.push(LodMesh { level, origin: [x0, sy * 16 * sv, z0], h_log2: hl, v_log2: vl, mesh });
        }
    }
    Some((out, max_h))
}

#[derive(Default)]
struct Tile {
    scheduled: bool,
    /// 数据没下到，这时候再试。
    retry: Option<Instant>,
    sections: Vec<i32>,
    /// 每次要重做就加一；回来的结果代数不对就丢掉（改方块后重做时防止旧结果覆盖新的）。
    generation: u32,
    /// 最近一次算“要哪些”时的轮次；和这一级现在的轮次一样 = 现在要的。
    round: u32,
    /// 网格已经全到显卡上了。
    shown: bool,
    /// 不要了，但那块地方还没有别的能顶上，先留着。
    held: bool,
    /// 这一块里最高到哪（地面、水、树冠）。
    high: i32,
}

type Key = (u32, i32, i32);
type Tiles = crate::fast::Map<(i32, i32), Tile>;

/// 最多几级（含第 0 级）。
pub const LEVELS: usize = 8;
/// “哪一级的哪块已经能画”交给显卡的表：每级 SIDE×SIDE 位，环形存放。
const SIDE: i32 = 256;
pub const COVER_WORDS: usize = LEVELS * (SIDE * SIDE / 32) as usize;
/// 离相机多少块以外的一律不留，免得在环形表里和近处的撞上。
const FAR_TILES: i32 = 120;

/// 在表里的哪个字、哪一位。
fn place((level, x, z): Key) -> (usize, u32) {
    let i = (z & (SIDE - 1)) * SIDE + (x & (SIDE - 1));
    ((level as i32 * SIDE * SIDE / 32 + i / 32) as usize, 1 << (i & 31))
}

/// 表的版本号：换了世界也不会重复。
fn version() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// 这一级一块瓦片宽 2 的几次方格（第 0 级是区块）。
fn tile_log2(level: u32) -> u32 {
    4 + horizontal_log2(level.max(1))
}

pub struct LodStreamer {
    terrain: Arc<Terrain>,
    /// 第 0 级（完整方块）的半径，格。
    pub base: f32,
    pub levels: u32,
    /// 每一级上次算“要哪些”时的 (相机, 预计要到的地方)。
    last: [Option<[f64; 4]>; LEVELS],
    round: [u32; LEVELS],
    tiles: [Tiles; LEVELS],
    /// 每一级排着队的，分数小的在末尾。
    queue: [Vec<(f32, (i32, i32))>; LEVELS],
    /// 每一级还有几块现在要、但没画出来。
    missing: [usize; LEVELS],
    /// 已经在显卡上的完整区块。
    near: crate::fast::Set<(i32, i32)>,
    near_full: bool,
    near_dirty: bool,
    /// 网格交出去了、等着传到显卡上的。
    fresh: Vec<Key>,
    held: Vec<Key>,
    held_dirty: bool,
    cover: Arc<Vec<u32>>,
    cover_version: u64,
    cam: (f64, f64),
    inflight: usize,
    fast_inflight: usize,
    limit: usize,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    pools: Arc<jobs::Pools>,
    pub events: Vec<LodEvent>,
    overrides: Arc<TopOverrides>,
    /// 改方块后要重做的瓦片，优先于普通队列。
    redo: Vec<Key>,
    /// 等数据的瓦片：到点放回队里。
    waiting: std::collections::VecDeque<(Instant, Key)>,
}

struct Reply {
    key: Key,
    generation: u32,
    fast: bool,
    made: Option<(Vec<LodMesh>, i32)>,
}

impl LodStreamer {
    pub fn new(terrain: Arc<Terrain>, base: f32, levels: u32, pools: Arc<jobs::Pools>) -> Self {
        let (tx, rx) = channel();
        Self {
            terrain,
            base,
            levels,
            last: [None; LEVELS],
            round: [0; LEVELS],
            tiles: Default::default(),
            queue: Default::default(),
            missing: [0; LEVELS],
            near: Default::default(),
            near_full: false,
            near_dirty: true,
            fresh: Vec::new(),
            held: Vec::new(),
            held_dirty: false,
            cover: Arc::new(vec![0; COVER_WORDS]),
            cover_version: version(),
            cam: (0.0, 0.0),
            inflight: 0,
            fast_inflight: 0,
            limit: pools.background_threads * 24,
            tx,
            rx,
            pools,
            events: Vec::new(),
            overrides: Arc::new(HashMap::new()),
            redo: Vec::new(),
            waiting: Default::default(),
        }
    }

    /// 运行中改视距或远景级数：下一次 update 重新算需要哪些瓦片。
    pub fn configure(&mut self, base: f32, levels: u32) {
        if base != self.base || levels != self.levels {
            (self.base, self.levels) = (base, levels);
            self.last = [None; LEVELS];
            self.near_dirty = true;
        }
    }

    /// 某一格的地表被玩家改了：记下来，重做每一级里在这一格取样的瓦片（含把它当边框的邻居瓦片）。
    pub fn top_changed(&mut self, x: i32, z: i32, h: i32, id: BlockId) {
        Arc::make_mut(&mut self.overrides).insert((x, z), (h, id));
        for level in 1..=self.levels {
            let s = 1i32 << horizontal_log2(level);
            let half = s / 2;
            if (x - half).rem_euclid(s) != 0 || (z - half).rem_euclid(s) != 0 {
                continue; // 这一级不在这一格取样
            }
            let gx = (x - half).div_euclid(s);
            let gz = (z - half).div_euclid(s);
            let mut txs = vec![gx.div_euclid(16)];
            let mut tzs = vec![gz.div_euclid(16)];
            match gx.rem_euclid(16) {
                0 => txs.push(gx.div_euclid(16) - 1),
                15 => txs.push(gx.div_euclid(16) + 1),
                _ => {}
            }
            match gz.rem_euclid(16) {
                0 => tzs.push(gz.div_euclid(16) - 1),
                15 => tzs.push(gz.div_euclid(16) + 1),
                _ => {}
            }
            for &tx in &txs {
                for &tz in &tzs {
                    let key = (level, tx, tz);
                    if let Some(t) = self.tiles[level as usize].get_mut(&(tx, tz)) {
                        t.generation += 1;
                        t.scheduled = false;
                        if !self.redo.contains(&key) {
                            self.redo.push(key);
                        }
                    }
                }
            }
        }
    }

    // ---------- 哪里已经能画 ----------

    /// 交给显卡的表和它的版本号（变了才要重传）。
    pub fn cover(&self) -> (Arc<Vec<u32>>, u64) {
        (self.cover.clone(), self.cover_version)
    }

    /// 有地方还没画出自己该画的那一级：显卡要查表，用别的级顶上。
    pub fn gaps(&self) -> bool {
        self.levels > 0 && (!self.near_full || !self.held.is_empty() || self.missing.iter().any(|&n| n > 0))
    }

    fn mark(&mut self, (level, x, z): Key, on: bool) {
        let (i, bit) = place((level, x, z));
        let w = &mut Arc::make_mut(&mut self.cover)[i];
        *w = if on { *w | bit } else { *w & !bit };
        self.cover_version = version();
    }

    fn shown(&self, k: Key) -> bool {
        let (i, bit) = place(k);
        self.cover[i] & bit != 0
    }

    /// 这块地方有更粗的能顶上。
    fn coarser(&self, (level, x, z): Key) -> bool {
        (level.max(1)..=self.levels).any(|l| {
            let s = l - level.max(1);
            l != level && self.shown((l, x >> s, z >> s))
        })
    }

    /// 这块地方全被更细的盖住了。
    fn finer(&self, (level, x, z): Key) -> bool {
        match level {
            0 => false,
            1 => self.shown((0, x, z)),
            l => (0..4).all(|i| {
                let k = (l - 1, x * 2 + (i & 1), z * 2 + (i >> 1));
                self.shown(k) || self.finer(k)
            }),
        }
    }

    /// 离相机太远，留着也没用。
    fn out_of_reach(&self, (level, x, z): Key) -> bool {
        let s = tile_log2(level);
        let d = |v: i32, c: f64| v - ((c.floor() as i32) >> s);
        let (dx, dz) = (d(x, self.cam.0), d(z, self.cam.1));
        let (t, far) = ((1i64 << s) as f64, radius(self.base, self.levels) as f64);
        dx.abs() > FAR_TILES || dz.abs() > FAR_TILES || (dx as f64).hypot(dz as f64) * t > far + t * 2.0
    }

    /// 有没有刚交出去、还不知道到没到显卡的。
    pub fn awaiting(&self) -> bool {
        !self.fresh.is_empty()
    }

    /// 刚交出去的里面，landed 说已经传完的，从现在起算能画。
    pub fn landed(&mut self, landed: impl Fn(Key) -> bool) {
        let mut fresh = std::mem::take(&mut self.fresh);
        fresh.retain(|&k| {
            if !landed(k) {
                return true;
            }
            if k.0 == 0 {
                if self.near.insert((k.1, k.2)) {
                    self.mark(k, true);
                    self.near_dirty = true;
                }
            } else if let Some(t) = self.tiles[k.0 as usize].get_mut(&(k.1, k.2))
                && !t.shown
            {
                t.shown = true;
                if t.round == self.round[k.0 as usize] {
                    self.missing[k.0 as usize] -= 1;
                }
                self.mark(k, true);
            }
            self.held_dirty = true;
            false
        });
        fresh.append(&mut self.fresh);
        self.fresh = fresh;
    }

    /// 一列完整方块的网格全交给渲染端了。
    pub fn near_ready(&mut self, x: i32, z: i32) {
        self.fresh.push((0, x, z));
    }

    /// 卸载了的列现在可以从画面里拿掉了吗：要等别的级顶上。
    pub fn near_leave(&mut self, x: i32, z: i32) -> bool {
        let k = (0, x, z);
        if self.levels > 0 && self.near.contains(&(x, z)) && !self.coarser(k) && !self.out_of_reach(k) {
            return false;
        }
        self.fresh.retain(|f| *f != k);
        if self.near.remove(&(x, z)) {
            self.mark(k, false);
            self.near_dirty = true;
            self.held_dirty = true;
        }
        true
    }

    /// (x, z) 附近最高能有多高（留了余量）：比这还高的地方一定是空的。不知道 = None。
    pub fn ceiling(&self, x: i32, z: i32) -> Option<i32> {
        (1..=self.levels).find_map(|l| {
            let s = tile_log2(l);
            let t = self.tiles[l as usize].get(&(x >> s, z >> s)).filter(|t| t.shown)?;
            Some(t.high + 24 + (3 << horizontal_log2(l)))
        })
    }

    // ---------- 加载 ----------

    /// speed = 相机的水平速度（格/秒）：往前多加载一点。
    pub fn update(&mut self, cam: (f64, f64), speed: (f64, f64)) {
        profile::zone!("lod_update");
        self.cam = cam;
        while let Ok(r) = self.rx.try_recv() {
            if r.fast { self.fast_inflight -= 1 } else { self.inflight -= 1 }
            let key = r.key;
            let Some(t) = self.tiles[key.0 as usize].get_mut(&(key.1, key.2)) else { continue };
            if t.generation != r.generation {
                continue;
            }
            let Some((meshes, high)) = r.made else {
                t.scheduled = false;
                let at = Instant::now() + RETRY;
                t.retry = Some(at);
                self.waiting.push_back((at, key));
                continue;
            };
            for &y in &t.sections {
                if !meshes.iter().any(|m| m.mesh.pos[1] == y) {
                    self.events.push(LodEvent::Remove([key.0 as i32, key.1, y, key.2]));
                }
            }
            t.sections = meshes.iter().map(|m| m.mesh.pos[1]).collect();
            t.high = high;
            if !t.shown {
                self.fresh.push(key);
            }
            self.events.extend(meshes.into_iter().map(LodEvent::Mesh));
        }

        let v = speed.0.hypot(speed.1);
        let mut most: Option<(f64, u32, [f64; 4])> = None;
        for level in 1..LEVELS as u32 {
            let l = level as usize;
            if level > self.levels {
                if !self.tiles[l].is_empty() {
                    self.drop_level(level);
                }
                continue;
            }
            // 预计一秒后到的地方；越远的级越不用急
            let reach = if v > 20.0 { v.min(radius(self.base, level) as f64 * 0.5) / v } else { 0.0 };
            let at = [cam.0, cam.1, cam.0 + speed.0 * reach, cam.1 + speed.1 * reach];
            let step = (4i32 << horizontal_log2(level)).max(8) as f64;
            // 欠了几步没算；从没算过的马上算，别的一帧只算最急的一级
            let late = self.last[l].map_or(f64::MAX, |o| {
                let d = |i: usize| (o[i] - at[i]).abs();
                (d(0).max(d(1)) / step).max(d(2).max(d(3)) / step / 2.0)
            });
            if late == f64::MAX {
                self.recompute(level, at);
            } else if late > 1.0 && most.is_none_or(|m| late > m.0) {
                most = Some((late, level, at));
            }
        }
        if let Some((_, level, at)) = most {
            self.recompute(level, at);
        }
        if std::mem::take(&mut self.held_dirty) {
            self.let_go();
        }
        if std::mem::take(&mut self.near_dirty) {
            self.near_full = self.near_is_full();
        }

        let now = Instant::now();
        while self.waiting.front().is_some_and(|w| w.0 <= now) {
            let key = self.waiting.pop_front().unwrap().1;
            self.redo.push(key);
        }
        let fast_limit = self.pools.fast_threads * 2;
        loop {
            // 排得多的时候大核也来帮忙
            let fast = self.fast_inflight < fast_limit && self.queue.iter().map(|q| q.len()).sum::<usize>() > 64;
            if !fast && self.inflight >= self.limit {
                break;
            }
            let key = match self.redo.pop() {
                Some(k) => k,
                None => {
                    let Some(l) = (1..LEVELS).filter(|&l| !self.queue[l].is_empty()).min_by(|&a, &b| self.queue[a].last().unwrap().0.total_cmp(&self.queue[b].last().unwrap().0)) else { break };
                    let (_, (x, z)) = self.queue[l].pop().unwrap();
                    (l as u32, x, z)
                }
            };
            let Some(t) = self.tiles[key.0 as usize].get_mut(&(key.1, key.2)) else { continue };
            if t.scheduled {
                continue;
            }
            (t.scheduled, t.retry) = (true, None);
            let generation = t.generation;
            let (tx, terrain, ov) = (self.tx.clone(), self.terrain.clone(), self.overrides.clone());
            let job = move || {
                let _ = tx.send(Reply { key, generation, fast, made: mesh_tile(&terrain, key.0, key.1, key.2, &ov) });
            };
            if fast {
                self.fast_inflight += 1;
                self.pools.fast.spawn(job);
            } else {
                self.inflight += 1;
                self.pools.background.spawn(job);
            }
        }
    }

    /// at = (相机, 预计要到的地方)。
    fn recompute(&mut self, level: u32, at: [f64; 4]) {
        let l = level as usize;
        self.last[l] = Some(at);
        self.held_dirty = true;
        self.round[l] += 1;
        let round = self.round[l];
        let t = (1i64 << tile_log2(level)) as f64;
        let r = radius(self.base, level) as f64;
        let inner = (radius(self.base, level - 1) as f64 - t).max(0.0);
        let outer = r + if level == self.levels { 0.0 } else { t };
        let (ax, bx, az, bz) = (at[0].min(at[2]), at[0].max(at[2]), at[1].min(at[3]), at[1].max(at[3]));
        let spots = [(at[0], at[1]), ((at[0] + at[2]) / 2.0, (at[1] + at[3]) / 2.0), (at[2], at[3])];
        let spots = if ax == bx && az == bz { &spots[..1] } else { &spots[..] };
        let cell = |v: f64| (v / t).floor() as i32;
        let hurry = spots.len() > 1;
        let span = radius(self.base, self.levels) as f64;
        let mut queue = Vec::new();
        let mut missing = 0;
        for z in cell(az - outer)..=cell(bz + outer) {
            for x in cell(ax - outer)..=cell(bx + outer) {
                let (x0, z0) = (x as f64 * t, z as f64 * t);
                // 到这块最近、最远的距离（平方）
                let (mut near, mut far) = (f64::MAX, 0f64);
                for &(cx, cz) in spots {
                    let (dx, dz) = (cx.clamp(x0, x0 + t) - cx, cz.clamp(z0, z0 + t) - cz);
                    near = near.min(dx * dx + dz * dz);
                    let (fx, fz) = ((cx - x0).abs().max((cx - x0 - t).abs()), (cz - z0).abs().max((cz - z0 - t).abs()));
                    far = far.max(fx * fx + fz * fz);
                }
                if near > outer * outer || far < inner * inner {
                    continue;
                }
                let tile = self.tiles[l].entry((x, z)).or_default();
                tile.round = round;
                missing += !tile.shown as usize;
                if tile.scheduled || tile.retry.is_some() {
                    continue;
                }
                // 什么都没有的地方先来。飞得快时各级轮流，慢的时候由近到远（轮流的话地形数据的缓存会来回换，大视距下慢好几倍）
                let k = (level, x, z);
                let covered = self.coarser(k) || (0..4).any(|i| self.shown(if level == 1 { (0, x, z) } else { (level - 1, x * 2 + (i & 1), z * 2 + (i >> 1)) }));
                let far = near.sqrt() / if hurry { r } else { span };
                queue.push((far as f32 + covered as u8 as f32, (x, z)));
            }
        }
        // 从末尾取，所以分数大的在前。
        queue.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.queue[l] = queue;
        self.missing[l] = missing;
        // 现在不要的：画着的先留着，别的直接扔
        let mut gone = Vec::new();
        for (&(x, z), t) in self.tiles[l].iter_mut().filter(|(_, t)| t.round != round) {
            if !t.shown {
                gone.push((x, z));
            } else if !t.held {
                t.held = true;
                self.held.push((level, x, z));
            }
        }
        for (x, z) in gone {
            self.remove((level, x, z));
        }
    }

    fn remove(&mut self, k: Key) {
        let Some(t) = self.tiles[k.0 as usize].remove(&(k.1, k.2)) else { return };
        if t.shown {
            self.mark(k, false);
        }
        for y in t.sections {
            self.events.push(LodEvent::Remove([k.0 as i32, k.1, y, k.2]));
        }
    }

    /// 留着顶空的：别的顶上了就放手。
    fn let_go(&mut self) {
        let mut i = 0;
        while i < self.held.len() {
            let k = self.held[i];
            let round = self.round[k.0 as usize];
            let wanted = match self.tiles[k.0 as usize].get_mut(&(k.1, k.2)) {
                Some(t) if t.round == round => {
                    t.held = false;
                    true
                }
                _ => false,
            };
            if !wanted {
                if !self.out_of_reach(k) && !self.coarser(k) && !self.finer(k) {
                    i += 1;
                    continue;
                }
                self.remove(k);
            }
            self.held.swap_remove(i);
        }
    }

    fn drop_level(&mut self, level: u32) {
        let keys: Vec<_> = self.tiles[level as usize].keys().copied().collect();
        for (x, z) in keys {
            self.remove((level, x, z));
        }
        self.held.retain(|k| k.0 != level);
        self.fresh.retain(|k| k.0 != level);
        self.queue[level as usize].clear();
        self.missing[level as usize] = 0;
    }

    /// 第 0 级那一圈里的列全在显卡上了吗。
    fn near_is_full(&self) -> bool {
        let r = self.base as f64;
        let c = |v: f64| (v.floor() as i32) >> 4;
        let (cx, cz) = self.cam;
        (c(cz - r)..=c(cz + r)).all(|z| {
            (c(cx - r)..=c(cx + r)).all(|x| {
                let (x0, z0) = (x as f64 * 16.0, z as f64 * 16.0);
                let (dx, dz) = (cx.clamp(x0, x0 + 16.0) - cx, cz.clamp(z0, z0 + 16.0) - cz);
                dx.hypot(dz) > r || self.near.contains(&(x, z))
            })
        })
    }

    /// 相机换了一列：第 0 级那一圈要重新数。
    pub fn moved_column(&mut self) {
        self.near_dirty = true;
    }

    /// 所有需要的瓦片都已生成完。
    pub fn settled(&self) -> bool {
        self.inflight + self.fast_inflight == 0
            && self.redo.is_empty()
            && self.waiting.is_empty()
            && (1..LEVELS).all(|l| self.queue[l].iter().all(|(_, k)| self.tiles[l].get(k).is_none_or(|t| t.scheduled)))
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.iter().map(|t| t.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 飞的时候任何一刻、圈里任何一处都至少有一级能画（一开始加载好之后）。
    #[test]
    fn no_holes_in_flight() {
        let pools = Arc::new(jobs::build_pools(&jobs::Topology { performance: vec![0; 4], efficiency: vec![], detected: false }));
        let mut lod = LodStreamer::new(Arc::new(Terrain::flat()), 64.0, 4, pools);
        let mut gpu: crate::fast::Set<[i32; 4]> = Default::default();
        let mut step = |lod: &mut LodStreamer, x: f64, v: f64| {
            lod.update((x, 0.0), (v, 0.0));
            for e in lod.events.drain(..) {
                match e {
                    LodEvent::Mesh(m) => drop(gpu.insert([m.level as i32, m.mesh.pos[0], m.mesh.pos[1], m.mesh.pos[2]])),
                    LodEvent::Remove(k) => drop(gpu.remove(&k)),
                }
            }
            lod.landed(|_| true);
        };
        while lod.tile_count() == 0 || !lod.settled() || lod.missing.iter().any(|&m| m > 0) {
            step(&mut lod, 0.0, 0.0);
        }
        // 完整方块只有出发时那一圈，后面一直没跟上
        let mut cols: Vec<(i32, i32)> = (-6..6).flat_map(|z| (-6..6).map(move |x| (x, z))).collect();
        cols.iter().for_each(|c| lod.near_ready(c.0, c.1));
        let mut x = 0.0;
        for _ in 0..300 {
            x += 10.0;
            // 真实里这一步有 16 毫秒
            std::thread::sleep(std::time::Duration::from_millis(2));
            cols.retain(|c| ((c.0 * 16) as f64 - x).hypot(c.1 as f64 * 16.0) < 100.0 || !lod.near_leave(c.0, c.1));
            step(&mut lod, x, 600.0);
            for a in 0..64 {
                for r in [0.0, 30.0, 80.0, 120.0, 200.0, 400.0, 700.0] {
                    let (s, c) = (a as f64 * 0.1).sin_cos();
                    let (px, pz) = ((x + c * r).floor() as i32, (s * r).floor() as i32);
                    let ok = (0..=4u32).any(|l| lod.shown((l, px >> tile_log2(l), pz >> tile_log2(l))));
                    assert!(ok || r > 600.0, "x {x} 半径 {r} 角 {a} 空着");
                }
            }
        }
        while !lod.settled() || lod.gaps() && lod.missing.iter().any(|&m| m > 0) {
            step(&mut lod, x, 0.0);
        }
        step(&mut lod, x, 0.0);
        assert!(lod.missing.iter().all(|&m| m == 0));
        // 显卡上的和账上的一致
        let booked: usize = lod.tiles.iter().flat_map(|t| t.values()).map(|t| t.sections.len()).sum();
        assert_eq!(gpu.len(), booked);
        let bits: u32 = lod.cover.iter().map(|w| w.count_ones()).sum();
        assert_eq!(bits as usize, lod.tiles.iter().flat_map(|t| t.values()).filter(|t| t.shown).count() + lod.near.len());
    }
}
