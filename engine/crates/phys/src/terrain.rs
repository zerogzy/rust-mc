//! 世界地形：物理线程怎么读方块，以及按区段缓存的碰撞数据。
//!
//! - `Terrain`：外面（客户端 / 服务器）实现，按区段给方块。区段没加载返回 None，压在上面的物体原地等着不动。
//! - `TerrainCache`：物体靠近时才建的碰撞缓存，每个 16³ 区段一份：
//!   碰撞位图、整格位图、每格哪些面露在外面，以及"凸出的棱"上的采样点（悬崖边、柱子角、台阶角）。
//!   平地没有凸出的棱，所以船压在平地上时地形这边一个采样点也没有，只有船的采样点去查地形。
//! - 每个区段还记哪些格子有水（含水方块也算），浮力用：`surface` 查一列的水面高度。
//! - 地形改了要调 `invalidate`，下次用到再重建。

use crate::shape::{self, DIRS, Shape};
use crate::voxel::{Occ, Probe, Voxels, brick_of, cell_probes, finish_probes, idx};
use glam::IVec3;
use rayon::prelude::*;
use std::sync::Arc;
use world::fast::Map;
use world::section::Section;
use world::{AIR, BlockId};

pub trait Terrain: Sync {
    /// 区段 s（区段坐标）的方块。没加载返回 None；全空气或超出世界高度时返回 Some(全空气)。
    fn section(&self, s: IVec3) -> Option<Arc<Section>>;
}

/// 什么都没有的地形（测试、太空）。
pub struct Empty;

impl Terrain for Empty {
    fn section(&self, _s: IVec3) -> Option<Arc<Section>> {
        Some(air())
    }
}

pub fn air() -> Arc<Section> {
    static AIR_SECTION: std::sync::LazyLock<Arc<Section>> = std::sync::LazyLock::new(|| Arc::new(Section::filled(AIR)));
    AIR_SECTION.clone()
}

pub struct TSection {
    pub blocks: Arc<Section>,
    pub occ: Occ,
    /// 膨胀一格的碰撞位图：第 i 位 = 这一格周围 3×3×3 里有碰撞格子（跨区段也算）。
    /// 船格子中心落在这一格、离船格子最远的角不超过 1 格时，只查这一位就知道附近有没有地形。
    pub near: [u64; 64],
    /// 膨胀 2 格：周围 5×5×5 里有碰撞格子。船上 2³ 子块的中心落在这一格时查它（子块中心到角 1.73 格）。
    pub near2: [u64; 64],
    /// 膨胀 4 格：周围 9×9×9 里有碰撞格子。船上 4³ 小块的中心落在这一格时查它（小块中心到角 3.46 格，加余量不超过 4 格）。
    pub near4: [u64; 64],
    /// 第 b 位 = 第 b 个 4³ 小块里有凸棱采样点。
    pub probe_bricks: u64,
    /// 凸出的棱上的采样点（世界坐标），按 4³ 小块分组：小块 b 的点在 probes[start[b]..start[b+1]]。
    pub probes: Vec<Probe>,
    pub start: [u32; 65],
    /// 有水的格子（下标同 `idx`）。
    pub water: [u64; 64],
    /// 第 b 位 = 第 b 个 4³ 小块里有水。
    pub water_bricks: u64,
}

#[derive(Default)]
pub struct TerrainCache {
    pub sections: Map<IVec3, Option<Arc<TSection>>>,
    /// 每个区段最后一次被哪一步用到（`stamp`），和按时间排的队列：清缓存时只弹出过期的，不用扫整张表。
    stamps: Map<IVec3, u64>,
    queue: std::collections::VecDeque<(u64, IVec3)>,
}

impl TerrainCache {
    /// 记下区段 s 在第 now 步还有人要用。
    #[inline]
    pub fn stamp(&mut self, s: IVec3, now: u64) {
        if self.stamps.insert(s, now) != Some(now) {
            self.queue.push_back((now, s));
        }
    }

    /// 扔掉超过 age 步没人用的区段。每个区段只看一次，不扫整张表。
    pub fn evict(&mut self, now: u64, age: u64) {
        while let Some(&(t, s)) = self.queue.front() {
            if t + age > now {
                break;
            }
            self.queue.pop_front();
            if self.stamps.get(&s) == Some(&t) {
                self.stamps.remove(&s);
                self.sections.remove(&s);
            }
        }
    }

    /// 地形在区段 s 变了（方块被改）：连同六个邻居一起作废（露在外面的面会变）。
    pub fn invalidate(&mut self, s: IVec3) {
        self.sections.remove(&s);
        for d in DIRS {
            self.sections.remove(&(s + d));
        }
    }

    /// 扔掉"没加载"的记录（地形加载进来以后重查）。
    pub fn forget_unloaded(&mut self) {
        self.sections.retain(|_, t| t.is_some());
    }

    pub fn clear(&mut self) {
        self.sections.clear();
        self.stamps.clear();
        self.queue.clear();
    }

    /// 建（或重建）这些区段的缓存，并行。
    /// 先把这些区段和它们四周的区段各读一次、转成按行的位图（每个区段只转一次，不是每建一个邻居转一次），再并行建。
    pub fn ensure(&mut self, terrain: &dyn Terrain, list: &[IVec3]) {
        if list.is_empty() {
            return;
        }
        // 快路：自己和四周全是没有碰撞的整段（高空、海里）→ 空气共用一个空区段，整段水另建一个只有水位图的。
        let quick: Vec<(IVec3, Option<Arc<TSection>>)> = list
            .par_iter()
            .map(|&s| {
                let clear = (0..27).all(|k| terrain.section(s + around_offset(k)).is_some_and(|sec| sec.uniform().is_some_and(|b| !shape::of(b).collides())));
                if !clear {
                    return (s, None);
                }
                let sec = terrain.section(s).unwrap();
                let b = sec.uniform().unwrap();
                if crate::props::water(b) == 0 {
                    (s, Some(empty_section()))
                } else {
                    (s, Some(Arc::new(TSection { blocks: sec, water: [!0; 64], water_bricks: !0, ..empty_fields() })))
                }
            })
            .collect();
        let mut rest = Vec::new();
        for (s, t) in quick {
            match t {
                Some(t) => {
                    self.sections.insert(s, Some(t));
                }
                None => rest.push(s),
            }
        }
        let list = &rest[..];
        if list.is_empty() {
            return;
        }
        let mut all: Vec<IVec3> = list.iter().flat_map(|&s| (0..27).map(move |k| s + around_offset(k))).collect();
        all.sort_unstable_by_key(|s| crate::voxel::pack(*s));
        all.dedup();
        let fetched: Map<IVec3, (Option<Arc<Section>>, Rows)> = all
            .par_iter()
            .map(|&s| {
                let sec = terrain.section(s);
                let rows = sec.as_deref().map_or(Rows::UNLOADED, Rows::of);
                (s, (sec, rows))
            })
            .collect::<Vec<_>>()
            .into_iter()
            .collect();
        let built: Vec<(IVec3, Option<Arc<TSection>>)> = list.par_iter().map(|&s| (s, build(&fetched, s).map(Arc::new))).collect();
        self.sections.extend(built);
    }

    /// 格子 c 里的水面高出格子底多少（0～1）：没有水是 None；上面一格也有水算满格 1。
    #[inline]
    pub fn water_level(&self, c: IVec3) -> Option<f64> {
        let t = self.get(c >> 4i32)?.as_deref()?;
        let i = idx(c & 15);
        if t.water[i >> 6] >> (i & 63) & 1 == 0 {
            return None;
        }
        let up = c + IVec3::Y;
        let above = self.get(up >> 4i32).and_then(|t| t.as_deref()).is_some_and(|t| {
            let j = idx(up & 15);
            t.water[j >> 6] >> (j & 63) & 1 != 0
        });
        if above {
            return Some(1.0);
        }
        Some(crate::props::water(t.blocks[i]) as f64 / 9.0)
    }

    /// 世界列 (x, z) 在 [ylo, yhi] 这一段的水面高度（世界 y）：从 yhi + 1 往下找第一格水。
    /// yhi + 1 就有水（这一段整个泡在水里）返回 yhi + 2；一直到 ylo − 1 都没有水返回 −∞。
    pub fn surface(&self, x: i32, z: i32, ylo: i32, yhi: i32) -> f64 {
        // 一个区段只查一次表，区段里按水位图往下扫；整段没水的区段直接跳过。
        let col = ((z & 15) << 4 | (x & 15)) as usize;
        let mut y = yhi + 1;
        while y >= ylo - 1 {
            let s = IVec3::new(x >> 4, y >> 4, z >> 4);
            let bottom = (y & !15).max(ylo - 1);
            if let Some(Some(t)) = self.sections.get(&s)
                && t.water_bricks != 0
            {
                for yy in (bottom..=y).rev() {
                    let i = ((yy & 15) as usize) << 8 | col;
                    if t.water[i >> 6] >> (i & 63) & 1 != 0 {
                        if yy == yhi + 1 {
                            return (yhi + 2) as f64;
                        }
                        // 上面一格查过了，没水：水面 = 量/9。
                        return yy as f64 + crate::props::water(t.blocks[i]) as f64 / 9.0;
                    }
                }
            }
            y = bottom - 1;
        }
        f64::NEG_INFINITY
    }

    /// 这片格子范围（含）里有没有水（按 4³ 小块粗查）。没缓存的区段当作没有。
    pub fn water_in(&self, lo: IVec3, hi: IVec3) -> bool {
        let (blo, bhi) = (lo >> 2i32, hi >> 2i32);
        for sx in (lo.x >> 4)..=(hi.x >> 4) {
            for sy in (lo.y >> 4)..=(hi.y >> 4) {
                for sz in (lo.z >> 4)..=(hi.z >> 4) {
                    let s = IVec3::new(sx, sy, sz);
                    let Some(Some(t)) = self.sections.get(&s) else { continue };
                    if t.water_bricks == 0 {
                        continue;
                    }
                    let b0: IVec3 = (blo - s * 4).clamp(IVec3::ZERO, IVec3::splat(3));
                    let b1: IVec3 = (bhi - s * 4).clamp(IVec3::ZERO, IVec3::splat(3));
                    for by in b0.y..=b1.y {
                        for bz in b0.z..=b1.z {
                            for bx in b0.x..=b1.x {
                                if t.water_bricks >> ((by << 4) | (bz << 2) | bx) & 1 != 0 {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
        }
        false
    }

    /// 区段 s 要不要（重）建：不在缓存里，或者上次没加载。
    #[inline]
    pub fn missing(&self, s: IVec3) -> bool {
        !matches!(self.sections.get(&s), Some(Some(_)))
    }

    /// 世界小块 b（4³ 小块坐标）里的地形采样点。
    #[inline]
    pub fn brick_probes(&self, b: IVec3) -> &[Probe] {
        match self.sections.get(&(b >> 2i32)) {
            Some(Some(t)) if !t.probes.is_empty() => {
                let l = b & 3;
                let i = ((l.y << 4) | (l.z << 2) | l.x) as usize;
                &t.probes[t.start[i] as usize..t.start[i + 1] as usize]
            }
            _ => &[],
        }
    }

    /// 区段在不在缓存里、有没有加载。None = 不在缓存；Some(None) = 没加载。
    #[inline]
    pub fn get(&self, s: IVec3) -> Option<&Option<Arc<TSection>>> {
        self.sections.get(&s)
    }

    /// 这片格子范围（含）里有没有碰撞（按 4³ 小块粗查）。没缓存或没加载的区段当作"有"（保守）。
    pub fn any_in(&self, lo: IVec3, hi: IVec3) -> bool {
        let (blo, bhi) = (lo >> 2i32, hi >> 2i32);
        for sx in (lo.x >> 4)..=(hi.x >> 4) {
            for sy in (lo.y >> 4)..=(hi.y >> 4) {
                for sz in (lo.z >> 4)..=(hi.z >> 4) {
                    let s = IVec3::new(sx, sy, sz);
                    let Some(Some(t)) = self.sections.get(&s) else { return true };
                    if t.occ.bricks == 0 {
                        continue;
                    }
                    // 这个区段里落在范围内的小块。
                    let b0: IVec3 = (blo - s * 4).clamp(IVec3::ZERO, IVec3::splat(3));
                    let b1: IVec3 = (bhi - s * 4).clamp(IVec3::ZERO, IVec3::splat(3));
                    for by in b0.y..=b1.y {
                        for bz in b0.z..=b1.z {
                            for bx in b0.x..=b1.x {
                                if t.occ.bricks >> ((by << 4) | (bz << 2) | bx) & 1 != 0 {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
        }
        false
    }

    /// 范围内（含）所有地形采样点。
    pub fn probes_in(&self, lo: IVec3, hi: IVec3, mut f: impl FnMut(&Probe)) {
        let (blo, bhi) = (lo >> 2i32, hi >> 2i32);
        for sx in (lo.x >> 4)..=(hi.x >> 4) {
            for sy in (lo.y >> 4)..=(hi.y >> 4) {
                for sz in (lo.z >> 4)..=(hi.z >> 4) {
                    let s = IVec3::new(sx, sy, sz);
                    let Some(Some(t)) = self.sections.get(&s) else { continue };
                    if t.probes.is_empty() {
                        continue;
                    }
                    let b0: IVec3 = (blo - s * 4).clamp(IVec3::ZERO, IVec3::splat(3));
                    let b1: IVec3 = (bhi - s * 4).clamp(IVec3::ZERO, IVec3::splat(3));
                    for by in b0.y..=b1.y {
                        for bz in b0.z..=b1.z {
                            for bx in b0.x..=b1.x {
                                let b = ((by << 4) | (bz << 2) | bx) as usize;
                                for p in &t.probes[t.start[b] as usize..t.start[b + 1] as usize] {
                                    f(p);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

impl Voxels for TerrainCache {
    #[inline]
    fn cell(&self, c: IVec3) -> (Shape, BlockId) {
        match self.sections.get(&(c >> 4)) {
            Some(Some(t)) => {
                let i = idx(c & 15);
                if t.occ.collides(i) {
                    let b = t.blocks[i];
                    (shape::of(b), b)
                } else {
                    (Shape::None, AIR)
                }
            }
            _ => (Shape::None, AIR),
        }
    }

    #[inline]
    fn is_full(&self, c: IVec3) -> bool {
        match self.sections.get(&(c >> 4)) {
            Some(Some(t)) => t.occ.is_full(idx(c & 15)),
            _ => false,
        }
    }
}

/// 共用的空区段（自己和四周都没有碰撞）。
fn empty_fields() -> TSection {
    TSection { blocks: air(), occ: Occ::default(), near: [0; 64], near2: [0; 64], near4: [0; 64], probe_bricks: 0, probes: Vec::new(), start: [0; 65], water: [0; 64], water_bricks: 0 }
}

fn empty_section() -> Arc<TSection> {
    static EMPTY: std::sync::LazyLock<Arc<TSection>> = std::sync::LazyLock::new(|| {
        Arc::new(empty_fields())
    });
    EMPTY.clone()
}

/// 周围 27 个区段的第 k 个（k = (dx+1)*9 + (dy+1)*3 + (dz+1)）。
#[inline]
pub(crate) fn around_offset(k: i32) -> IVec3 {
    IVec3::new(k / 9 - 1, k / 3 % 3 - 1, k % 3 - 1)
}

/// 一个区段按行的位图：第 y*16+z 行的第 x 位。
pub(crate) struct Rows {
    pub coll: [u16; 256],
    pub full: [u16; 256],
    pub water: [u16; 256],
}

impl Rows {
    pub const EMPTY: Self = Self { coll: [0; 256], full: [0; 256], water: [0; 256] };

    /// 从碰撞位图转（下标 y<<8 | z<<4 | x，一行 16 位正好是 u64 的四分之一）。
    pub fn of_occ(o: &Occ) -> Self {
        let mut r = Self::EMPTY;
        for row in 0..256 {
            let sh = (row & 3) * 16;
            r.coll[row] = (o.coll[row >> 2] >> sh) as u16;
            r.full[row] = (o.full[row >> 2] >> sh) as u16;
        }
        r
    }

    /// 没加载的区段：当作整格（不在边上造采样点，"附近有没有地形"保守地答有）。
    const UNLOADED: Self = Self { coll: [0xFFFF; 256], full: [0xFFFF; 256], water: [0; 256] };

    fn of(sec: &Section) -> Self {
        if let Some(u) = sec.uniform() {
            let sh = shape::of(u);
            let c = if sh.collides() { 0xFFFF } else { 0 };
            let f = if sh == Shape::Full { 0xFFFF } else { 0 };
            let w = if crate::props::water(u) > 0 { 0xFFFF } else { 0 };
            return Self { coll: [c; 256], full: [f; 256], water: [w; 256] };
        }
        // 调色板每项先算好，再逐行拷出来。
        let pal: Vec<(bool, bool, bool)> = sec.palette().iter().map(|&b| (shape::of(b).collides(), shape::of(b) == Shape::Full, crate::props::water(b) > 0)).collect();
        let lookup: Map<BlockId, (bool, bool, bool)> = sec.palette().iter().copied().zip(pal).collect();
        let mut r = Self::EMPTY;
        let mut buf = [AIR; 16];
        for row in 0..256 {
            sec.copy_to(row * 16, &mut buf);
            let (mut c, mut f, mut w) = (0u16, 0u16, 0u16);
            for (x, b) in buf.iter().enumerate() {
                let (cc, ff, ww) = lookup[b];
                c |= (cc as u16) << x;
                f |= (ff as u16) << x;
                w |= (ww as u16) << x;
            }
            r.coll[row] = c;
            r.full[row] = f;
            r.water[row] = w;
        }
        r
    }
}

/// 以区段 s 为中心、往外 pad 格的一行（y、z 是相对区段的格子坐标，可以出界到邻居），bits 从 x = −pad 开始。
#[inline]
fn padded_row(around: &[&Rows; 27], y: i32, z: i32, pad: i32, full: bool) -> u32 {
    let (sy, sz) = (y.div_euclid(16), z.div_euclid(16));
    let row = ((y.rem_euclid(16)) * 16 + z.rem_euclid(16)) as usize;
    let get = |dx: i32| {
        let r = around[((dx + 1) * 9 + (sy + 1) * 3 + (sz + 1)) as usize];
        (if full { r.full[row] } else { r.coll[row] }) as u32
    };
    let mask = (1u32 << pad) - 1;
    (get(-1) >> (16 - pad) & mask) | (get(0) << pad) | ((get(1) & mask) << (16 + pad))
}

/// 膨胀位图（膨胀 1、2、4 格）：按行做，x 方向移位，y、z 方向按行 OR。
pub(crate) fn dilate(around: &[&Rows; 27]) -> [[u64; 64]; 3] {
    let mut out = [[0u64; 64]; 3];
    if around.iter().all(|r| r.coll.iter().all(|&c| c == 0)) {
        return out;
    }
    const R: i32 = 4;
    const P: usize = 16 + 2 * R as usize;
    // pad[y][z]：24 位一行，第 k 位 = x = k − 4。
    let mut pad = [[0u32; P]; P];
    for (y, line) in pad.iter_mut().enumerate() {
        for (z, v) in line.iter_mut().enumerate() {
            *v = padded_row(around, y as i32 - R, z as i32 - R, R, false);
        }
    }
    for (r, bits) in [1usize, 2, R as usize].into_iter().zip(out.iter_mut()) {
        // x 方向。
        let mut a = pad;
        for line in a.iter_mut() {
            for v in line.iter_mut() {
                let o = *v;
                for k in 1..=r {
                    *v |= o << k | o >> k;
                }
            }
        }
        // z 方向（只算中间 16 行需要的）。
        let mut b = [[0u32; P]; P];
        for y in 0..P {
            for z in r..P - r {
                b[y][z] = (z - r..=z + r).fold(0, |acc, k| acc | a[y][k]);
            }
        }
        // y 方向，取中间 16³。
        for y in 0..16 {
            for z in 0..16 {
                let (py, pz) = (y + R as usize, z + R as usize);
                let v = (py - r..=py + r).fold(0, |acc, k| acc | b[k][pz]);
                let row = (v >> R) as u64 & 0xFFFF;
                bits[y * 4 + z / 4] |= row << ((z % 4) * 16);
            }
        }
    }
    out
}

/// 建一个区段的缓存（要用周围 26 个区段：边上的面露不露在外面、膨胀位图）。
fn build(fetched: &Map<IVec3, (Option<Arc<Section>>, Rows)>, s: IVec3) -> Option<TSection> {
    let blocks = fetched[&s].0.clone()?;
    let around: [&Rows; 27] = std::array::from_fn(|k| &fetched[&(s + around_offset(k as i32))].1);
    let [near, near2, near4] = dilate(&around);
    let center = around[13];
    let mut water = [0u64; 64];
    let mut water_bricks = 0u64;
    for y in 0..16 {
        for z in 0..16 {
            let w = center.water[y * 16 + z] as u64;
            water[y * 4 + z / 4] |= w << ((z % 4) * 16);
            for bx in 0..4 {
                if w >> (bx * 4) & 0xF != 0 {
                    water_bricks |= 1 << (((y >> 2) << 4) | ((z >> 2) << 2) | bx);
                }
            }
        }
    }
    let mut occ = Occ::default();
    if center.coll.iter().all(|&c| c == 0) {
        return Some(TSection { blocks, occ, near, near2, near4, probe_bricks: 0, probes: Vec::new(), start: [0; 65], water, water_bricks });
    }
    // 碰撞位图直接从行拼。
    for y in 0..16 {
        for z in 0..16 {
            let (c, f) = (center.coll[y * 16 + z] as u64, center.full[y * 16 + z] as u64);
            occ.coll[y * 4 + z / 4] |= c << ((z % 4) * 16);
            occ.full[y * 4 + z / 4] |= f << ((z % 4) * 16);
            for bx in 0..4 {
                if c >> (bx * 4) & 0xF != 0 {
                    occ.bricks |= 1 << (((y >> 2) << 4) | ((z >> 2) << 2) | bx);
                }
            }
        }
    }
    // 凸出的棱：一格整格方块，两个相邻的面都露在外面，它们的公共棱就是凸的。
    // 先按行算出每个方向露在外面的面（邻居不是整格）；整格方块至少两个不同轴的面露在外面才可能有凸棱。
    let full = |y: i32, z: i32| padded_row(&around, y, z, 1, true);
    let origin = s * 16;
    let mut per_brick: Vec<Vec<Probe>> = vec![Vec::new(); 64];
    let mut raw = Vec::new();
    for y in 0..16i32 {
        for z in 0..16i32 {
            let row = (y * 16 + z) as usize;
            let coll = center.coll[row];
            if coll == 0 {
                continue;
            }
            let f = full(y, z);
            let me = center.full[row] as u32;
            let open: [u32; 6] = [
                me & !(f >> 2),
                me & !f,
                me & !(full(y + 1, z) >> 1),
                me & !(full(y - 1, z) >> 1),
                me & !(full(y, z + 1) >> 1),
                me & !(full(y, z - 1) >> 1),
            ];
            let ox = (open[0] | open[1]) & 0xFFFF;
            let oy = (open[2] | open[3]) & 0xFFFF;
            let oz = (open[4] | open[5]) & 0xFFFF;
            let edgy = (ox & oy) | (ox & oz) | (oy & oz);
            // 要看的格子：有凸棱的整格，加上所有不是整格的碰撞格子（小盒子取角点）。
            let mut todo = edgy | (coll as u32 & !me);
            while todo != 0 {
                let x = todo.trailing_zeros() as i32;
                todo &= todo - 1;
                let l = IVec3::new(x, y, z);
                let block = blocks[idx(l)];
                if me >> x & 1 != 0 {
                    for a in 0..6 {
                        for bb in (a + 1)..6 {
                            // 同一根轴上的两个面没有公共棱。
                            if a / 2 == bb / 2 || open[a] >> x & 1 == 0 || open[bb] >> x & 1 == 0 {
                                continue;
                            }
                            // 棱的两端 + 中点（×2 坐标）。
                            let c2 = (origin + l) * 2 + IVec3::ONE + DIRS[a] + DIRS[bb];
                            let axis = DIRS[(3 - a / 2 - bb / 2) * 2];
                            for k in [-1, 0, 1] {
                                raw.push((c2 + axis * k, block, (1 << a) | (1 << bb)));
                            }
                        }
                    }
                } else {
                    cell_probes(&OneCell(origin + l, block), origin + l, &mut raw);
                }
                if !raw.is_empty() {
                    finish_probes(&mut raw, &mut per_brick[brick_of(l) as usize], 0x5A5A_0000_0000_0000);
                }
            }
        }
    }
    let mut probes = Vec::new();
    let mut start = [0u32; 65];
    let mut probe_bricks = 0u64;
    for (b, list) in per_brick.into_iter().enumerate() {
        start[b] = probes.len() as u32;
        if !list.is_empty() {
            probe_bricks |= 1 << b;
        }
        probes.extend(list);
    }
    start[64] = probes.len() as u32;
    Some(TSection { blocks, occ, near, near2, near4, probe_bricks, probes, start, water, water_bricks })
}

/// 只有一格的"格子"，用来给小盒子方块生成角点。
struct OneCell(IVec3, BlockId);

impl Voxels for OneCell {
    fn cell(&self, c: IVec3) -> (Shape, BlockId) {
        if c == self.0 { (shape::of(self.1), self.1) } else { (Shape::None, AIR) }
    }
    fn is_full(&self, _c: IVec3) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// y < 64 石头，(0..2, 64, 0..2) 上放一个 2×2 的台子。
    pub struct Step;
    impl Terrain for Step {
        fn section(&self, s: IVec3) -> Option<Arc<Section>> {
            let stone = world::id_of("stone").unwrap();
            Some(Arc::new(Section::from_fn(|i| {
                let l = IVec3::new((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32);
                let p = s * 16 + l;
                if p.y < 64 || (p.y == 64 && (0..2).contains(&p.x) && (0..2).contains(&p.z)) { stone } else { AIR }
            })))
        }
    }

    #[test]
    fn convex_edges_only_on_the_step() {
        let mut c = TerrainCache::default();
        c.ensure(&Step, &[IVec3::new(0, 4, 0), IVec3::new(0, 3, 0), IVec3::new(-1, 4, 0), IVec3::new(0, 4, -1)]);
        assert_eq!(c.brick_probes(IVec3::new(0, 16, 0)).len(), {
            let mut n = 0;
            c.probes_in(IVec3::new(0, 64, 0), IVec3::new(3, 67, 3), |_| n += 1);
            n
        });
        let mut n = 0;
        c.probes_in(IVec3::new(-8, 50, -8), IVec3::new(15, 70, 15), |p| {
            assert!(p.p.y >= 64.0 && p.p.x >= 0.0 && p.p.x <= 2.0 && p.p.z >= 0.0 && p.p.z <= 2.0, "{:?}", p.p);
            n += 1;
        });
        // 台子：顶面 4 条棱 + 4 条竖棱（底下贴着地面的棱是凹的，不算），每条按格子 2 段。
        assert!(n > 0);
        assert!(c.any_in(IVec3::new(0, 64, 0), IVec3::new(0, 64, 0)));
        assert!(!c.any_in(IVec3::new(5, 65, 5), IVec3::new(9, 70, 9)));
        // 膨胀位图：台子正上方一格算"附近有"，两格以外不算；地面上方一格也算。
        let t = c.get(IVec3::new(0, 4, 0)).unwrap().as_ref().unwrap();
        let near = |p: IVec3| t.near[idx(p & 15) >> 6] >> (idx(p & 15) & 63) & 1 != 0;
        assert!(near(IVec3::new(2, 65, 2)));
        assert!(!near(IVec3::new(3, 66, 3)));
        assert!(near(IVec3::new(9, 64, 9)));
        assert!(!near(IVec3::new(9, 65, 9)));
        let near4 = |p: IVec3| t.near4[idx(p & 15) >> 6] >> (idx(p & 15) & 63) & 1 != 0;
        assert!(near4(IVec3::new(9, 67, 9)));
        assert!(!near4(IVec3::new(9, 68, 9)));
        assert!(near4(IVec3::new(5, 68, 5)));
        assert!(!near4(IVec3::new(6, 68, 6)));
        let near2 = |p: IVec3| t.near2[idx(p & 15) >> 6] >> (idx(p & 15) & 63) & 1 != 0;
        assert!(near2(IVec3::new(9, 65, 9)));
        assert!(!near2(IVec3::new(9, 66, 9)));
    }
}
