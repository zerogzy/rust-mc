//! 水和空气：浮力、水阻力、空气阻力，以及"船舱不进水"要用的溢出高度和干格子（设计稿第五节、第十二之二节）。
//!
//! **浮力 = 排开的水**：实心方块（按方块的浮力体积，台阶 0.5、栅栏 0.25……）+ 水面以下的干格子（船舱里的空气）。
//! 水的密度和 Sable 一样：一格水的浮力 10.5（重力 11），所以一格质量 1 的方块单独放会慢慢沉，木头（0.5）浮一半。
//! Sable 只算方块本身，空心船吃水偏深；这里船舱里的空气也算，空心的铁船也能浮起来。
//!
//! **水阻力**照 Sable 的系数：每格排开的水受 −1.7 × 体积 × 那一点的速度。Sable 只算实心方块；这里船舱里的干格子
//! 也算（推开水的是整个船体），空心船的阻尼才够：只算实心时 12³ 的敞口石船一放下水就冲过船舷灌水沉掉。
//! 逐格加起来正好能写成
//! "体积的零阶、一阶、二阶矩"：力 = −k(V·v + ω × Σ V·r)，力矩 = −k(Σ V·r × v + J·ω)，J = Σ V(|r|²I − rrᵀ)。
//! 所以不用逐格算，按 4³ 小块预先把矩加好，整块在水下就直接用。
//!
//! **溢出高度 S**：外面的水至少涨到多高（沿"上"方向的高度）才能流进这一格。三维优先级洪水填充：
//! 从包围盒外面一圈开始，按高度从低往高扩，S = 从外面到这里的路径上最高点的最小值；整格方块挡水。
//! 封死的船舱 S = ∞；敞口的船，船舱里 S = 船舷高度。一格空气是干的 = 水面（换到船的"上"方向）低于它的 S。
//! 船倾斜超过 10° 就按新的"上"方向重算一次。
//!
//! 每步：先看船的包围盒附近有没有水（地形缓存按 4³ 小块记了水），没有就只算空气阻力。
//! 有水时每个 4³ 小块查它中心那一列的水面：整块在水面以下 → 直接加预先算好的矩；整块在上面 → 跳过；
//! 跨过水面 → 逐格算，每格按"中心离水面多远 / 这一格竖直方向的厚度"平滑地取浸没比例（不会一格一格地跳）。

use crate::body::{Cold, Hot};
use crate::grid::Grid;
use crate::mass::MassSums;
use crate::props;
use crate::terrain::TerrainCache;
use glam::{DMat3, DVec3, IVec3};
use world::fast::Map;

/// 水的密度（质量单位 / 格³）：一格水的浮力 = 这个 × |g| = 10.5（Sable）。
pub const WATER_DENSITY: f64 = 10.5 / 11.0;
/// 水阻力系数（Sable 的 1.7）：每格泡在水里的方块受 −k × 体积 × 速度。
pub const WATER_DRAG: f64 = 1.7;
/// 空气密度：现实里是水的 1/830。
pub const AIR_DENSITY: f64 = WATER_DENSITY / 830.0;
/// 空气阻力系数（平板迎风约 1）。
pub const AIR_CD: f64 = 1.0;
/// 船倾斜超过这个角度（和上次算溢出高度时的"上"比）就重算：cos 10°。
const RETILT_COS: f64 = 0.984_807_753;
/// 包围盒（含外面一圈）超过这么多格就不算溢出高度（所有空气都当作和外面相通）。
const MAX_FLOOD_CELLS: usize = 2 << 20;

/// 一个 4³ 小块里参与浮力的格子和它们预先加好的体积矩（局部坐标）。格子用小块内下标 (y<<4 | z<<2 | x)。
struct Brick {
    corner: IVec3,
    /// 实心方块（体积 = 方块的浮力体积）。
    solid: MassSums,
    /// 封死的空气（永远是干的）。
    sealed: MassSums,
    /// 有溢出高度的空气（水面低于 S 时是干的）。
    open: MassSums,
    open_min: f32,
    open_max: f32,
    solid_cells: Vec<(u8, f32)>,
    sealed_cells: Vec<u8>,
    open_cells: Vec<(u8, f32)>,
}

fn brick_at(map: &mut Map<IVec3, Brick>, c: IVec3) -> &mut Brick {
    let b = c >> 2i32;
    map.entry(b).or_insert_with(|| Brick {
        corner: b * 4,
        solid: MassSums::default(),
        sealed: MassSums::default(),
        open: MassSums::default(),
        open_min: f32::INFINITY,
        open_max: f32::NEG_INFINITY,
        solid_cells: Vec::new(),
        sealed_cells: Vec::new(),
        open_cells: Vec::new(),
    })
}

#[inline]
fn cell_of(corner: IVec3, k: u8) -> IVec3 {
    corner + IVec3::new((k & 3) as i32, (k >> 4) as i32, (k >> 2 & 3) as i32)
}

/// 一个物体的水和空气数据。方块变了（`invalidate`）或者倾斜超过 10°，下次泡到水里时重算。
#[derive(Default)]
pub struct Hydro {
    built: bool,
    faces_built: bool,
    /// 算溢出高度时的"上"方向（局部坐标）。
    up0: DVec3,
    bricks: Vec<Brick>,
    /// 小块坐标（corner >> 2）→ bricks 里的下标，查干格子用。
    index: Map<IVec3, u32>,
    /// 六个方向（DIRS 顺序）露在外面的面的面积，空气阻力用。
    faces: [f64; 6],
}

/// 渲染用的干格子表（设计稿第十二之二节第 3 条）：船的包围盒里每格一个字节。
/// 0 = 不会是干的（方块、和外面相通的空气），255 = 封死的（永远干），其余 = 溢出高度 S = base + code × scale（沿算的时候的"上"）。
/// 着色器画世界的水时：水面（换到船的局部高度）低于 S 的格子里不画水。
#[derive(Clone)]
pub struct DryMask {
    pub lo: IVec3,
    pub dim: glam::UVec3,
    pub base: f32,
    pub scale: f32,
    pub codes: Vec<u8>,
}

/// 这一步泡在水里的部分：排开的水（实心 + 干空气）的体积矩。浮力和水阻力都按它算。
#[derive(Default, Clone, Copy)]
pub struct Wet {
    pub displaced: MassSums,
}

impl Hydro {
    pub fn invalidate(&mut self) {
        self.built = false;
        self.faces_built = false;
    }

    /// 露在外面的面（空气阻力用）。方块变了才重算。
    fn count_faces(&mut self, grid: &Grid) {
        self.faces_built = true;
        self.faces = [0.0; 6];
        for (&s, ch) in &grid.chunks {
            for w in 0..64 {
                let mut bits = ch.occ.coll[w];
                while bits != 0 {
                    let i = w * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let c = s * 16 + IVec3::new((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32);
                    for (d, dir) in crate::shape::DIRS.iter().enumerate() {
                        if !crate::voxel::Voxels::is_full(grid, c + *dir) {
                            self.faces[d] += 1.0;
                        }
                    }
                }
            }
        }
    }

    /// 按"上"方向 up（局部坐标、单位向量）重建溢出高度和按小块的体积矩。
    pub fn rebuild(&mut self, grid: &Grid, up: DVec3) {
        self.built = true;
        self.up0 = up;
        self.bricks.clear();
        self.index.clear();
        if !self.faces_built {
            self.count_faces(grid);
        }
        if grid.solid == 0 {
            return;
        }
        let (lo, hi) = (grid.min - 1, grid.max + 1);
        let dim = (hi - lo + 1).as_uvec3();
        let (nx, nz) = (dim.x as usize, dim.z as usize);
        let n = nx * nz * dim.y as usize;
        let flood = n <= MAX_FLOOD_CELLS;
        let at = |c: IVec3| {
            let l = (c - lo).as_uvec3();
            (l.y as usize * nz + l.z as usize) * nx + l.x as usize
        };
        let mut by_brick: Map<IVec3, Brick> = Map::default();
        let local = |c: IVec3| {
            let l = c & 3;
            ((l.y << 4) | (l.z << 2) | l.x) as u8
        };
        // 格子分类：0 空气，1 不挡水的实心（台阶、栅栏……），2 整格方块（挡水）。实心的顺便记进小块。
        let mut kind = vec![0u8; if flood { n } else { 0 }];
        for (&s, ch) in &grid.chunks {
            if ch.solid == 0 && ch.occ.bricks == 0 {
                continue;
            }
            for w in 0..64 {
                let mut bits = ch.bits[w] | ch.occ.full[w];
                while bits != 0 {
                    let i = w * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let c = s * 16 + IVec3::new((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32);
                    let full = ch.occ.full[w] >> (i & 63) & 1 != 0;
                    if flood {
                        kind[at(c)] = if full { 2 } else { 1 };
                    }
                    let v = props::of(ch.blocks[i]).volume;
                    if v > 0.0 {
                        let b = brick_at(&mut by_brick, c);
                        b.solid.add(c, v as f64);
                        b.solid_cells.push((local(c), v));
                    }
                }
            }
        }
        if flood {
            // 优先级洪水填充：S = 从外面到这一格的路径上最高点（沿 up 的高度）的最小值。
            // 一格的高度取它的底（水面高过一格的底，水就能流过这一格）。
            // 高度按 1/16 格分桶（桶队列，比堆快得多）；同一个桶里先后不分，值更小时允许再处理一次，结果还是精确的。
            let h0 = up.dot(lo.as_dvec3() + 0.5) - 0.5;
            let hx = up * 1.0;
            let span = (up.x.abs() * dim.x as f64 + up.y.abs() * dim.y as f64 + up.z.abs() * dim.z as f64) * 2.0 + 4.0;
            let hmin = h0 - span;
            let hgt = |x: usize, y: usize, z: usize| (h0 + hx.x * x as f64 + hx.y * y as f64 + hx.z * z as f64) as f32;
            let bucket = |v: f32| ((v as f64 - hmin) * 16.0) as usize;
            let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); bucket((hmin + 2.0 * span) as f32) + 2];
            let mut spill = vec![f32::INFINITY; n];
            for y in 0..dim.y as usize {
                for z in 0..nz {
                    for x in 0..nx {
                        if x == 0 || x == nx - 1 || y == 0 || y == dim.y as usize - 1 || z == 0 || z == nz - 1 {
                            let i = (y * nz + z) * nx + x;
                            spill[i] = hgt(x, y, z);
                            buckets[bucket(spill[i])].push(i as u32);
                        }
                    }
                }
            }
            let (dz, dy) = (nx, nx * nz);
            let mut list = Vec::new();
            for b in 0..buckets.len() {
                while !buckets[b].is_empty() {
                    std::mem::swap(&mut list, &mut buckets[b]);
                    for &i in &list {
                        let i = i as usize;
                        let s = spill[i];
                        if bucket(s) != b {
                            continue;
                        }
                        let (x, rest) = (i % nx, i / nx);
                        let (z, y) = (rest % nz, rest / nz);
                        let mut go = |j: usize, x: usize, y: usize, z: usize| {
                            if kind[j] == 2 {
                                return;
                            }
                            let v = s.max(hgt(x, y, z));
                            if v < spill[j] {
                                spill[j] = v;
                                // 不会比当前桶小（v ≥ s）。
                                buckets[bucket(v)].push(j as u32);
                            }
                        };
                        if x > 0 {
                            go(i - 1, x - 1, y, z);
                        }
                        if x + 1 < nx {
                            go(i + 1, x + 1, y, z);
                        }
                        if z > 0 {
                            go(i - dz, x, y, z - 1);
                        }
                        if z + 1 < nz {
                            go(i + dz, x, y, z + 1);
                        }
                        if y > 0 {
                            go(i - dy, x, y - 1, z);
                        }
                        if y + 1 < dim.y as usize {
                            go(i + dy, x, y + 1, z);
                        }
                    }
                    list.clear();
                }
            }
            // 空气格：封死的（S = ∞）和有溢出高度的（S 比自己的底高）收进小块；和外面相通、S 就是自己的底的不收。
            for y in 1..dim.y as usize - 1 {
                for z in 1..nz - 1 {
                    for x in 1..nx - 1 {
                        let i = (y * nz + z) * nx + x;
                        if kind[i] != 0 {
                            continue;
                        }
                        let s = spill[i];
                        let c = lo + IVec3::new(x as i32, y as i32, z as i32);
                        if s.is_infinite() {
                            let b = brick_at(&mut by_brick, c);
                            b.sealed.add(c, 1.0);
                            b.sealed_cells.push(local(c));
                        } else if s > hgt(x, y, z) + 1e-3 {
                            let b = brick_at(&mut by_brick, c);
                            b.open.add(c, 1.0);
                            b.open_min = b.open_min.min(s);
                            b.open_max = b.open_max.max(s);
                            b.open_cells.push((local(c), s));
                        }
                    }
                }
            }
        }
        for (k, b) in by_brick {
            self.index.insert(k, self.bricks.len() as u32);
            self.bricks.push(b);
        }
    }

    /// 局部格子 c 在"外面的水面高度 = level（沿 up0、局部坐标）"时是不是干的空气。
    /// 封死的空气永远干；敞口的空气水面低于 S 时干；实心方块、和外面相通的空气不算。
    pub fn dry_cell(&self, c: IVec3, level: f64) -> bool {
        let Some(&k) = self.index.get(&(c >> 2i32)) else { return false };
        let b = &self.bricks[k as usize];
        let l = c & 3;
        let me = ((l.y << 4) | (l.z << 2) | l.x) as u8;
        if b.sealed_cells.contains(&me) {
            return true;
        }
        b.open_cells.iter().any(|&(k, s)| k == me && level < s as f64)
    }

    /// 渲染用的干格子表。没有可能是干的格子时返回 None。
    pub fn dry_mask(&self, grid: &Grid) -> Option<DryMask> {
        let (mut smin, mut smax, mut any) = (f32::INFINITY, f32::NEG_INFINITY, false);
        for b in &self.bricks {
            any |= !b.sealed_cells.is_empty() || !b.open_cells.is_empty();
            if !b.open_cells.is_empty() {
                smin = smin.min(b.open_min);
                smax = smax.max(b.open_max);
            }
        }
        if !any {
            return None;
        }
        let lo = grid.min;
        let dim = (grid.max - grid.min + 1).as_uvec3();
        let mut codes = vec![0u8; dim.x as usize * dim.y as usize * dim.z as usize];
        let base = if smin.is_finite() { smin } else { 0.0 };
        let scale = if smax > smin { ((smax - smin) / 253.0).max(1.0 / 64.0) } else { 1.0 };
        let at = |c: IVec3| {
            let l = (c - lo).as_uvec3();
            (l.y as usize * dim.z as usize + l.z as usize) * dim.x as usize + l.x as usize
        };
        for b in &self.bricks {
            for &k in &b.sealed_cells {
                codes[at(cell_of(b.corner, k))] = 255;
            }
            for &(k, sp) in &b.open_cells {
                // 往下取整：宁可少遮一点水，也不在该进水的地方挖洞。
                codes[at(cell_of(b.corner, k))] = (((sp - base) / scale).floor() as i32 + 1).clamp(1, 254) as u8;
            }
        }
        Some(DryMask { lo, dim, base: base - scale, scale, codes })
    }

    pub fn is_built(&self) -> bool {
        self.built
    }

    /// 算溢出高度时用的"上"方向（局部坐标）。
    pub fn up(&self) -> DVec3 {
        self.up0
    }

    /// 这一步泡在水里的部分。origin、rot 是物体的位姿（局部 → 世界）。
    pub fn wet(&self, origin: DVec3, rot: DMat3, cache: &TerrainCache) -> Wet {
        let mut out = Wet::default();
        // 局部点 p 的世界高度 = origin.y + ry·p。
        let ry = DVec3::new(rot.x_axis.y, rot.y_axis.y, rot.z_axis.y);
        // 一格在竖直方向的厚度（转了以后 1～√3）。
        let e = ry.x.abs() + ry.y.abs() + ry.z.abs();
        for b in &self.bricks {
            let center = b.corner.as_dvec3() + 2.0;
            let wc = origin + rot * center;
            let yc = wc.y;
            let surface = cache.surface(wc.x.floor() as i32, wc.z.floor() as i32, (yc - 2.0 * e).floor() as i32, (yc + 2.0 * e).floor() as i32);
            if surface <= yc - 2.0 * e {
                continue;
            }
            // 外面的水面换到 up0 的高度（船没怎么斜时 ry ≈ up0）。surface 查到范围顶就封顶了（只说明"至少这么高"），
            // 有敞口空气的小块要知道真的水面是不是过了船舷，再往上查到最高的溢出高度。
            let mut level = surface - origin.y;
            let ytop = (yc + 2.0 * e).floor() + 2.0;
            if surface >= ytop && !b.open_cells.is_empty() && level < b.open_max as f64 {
                let s2 = cache.surface(wc.x.floor() as i32, wc.z.floor() as i32, ytop as i32 - 1, (origin.y + b.open_max as f64).floor() as i32 + 1);
                level = s2 - origin.y;
            }
            if surface >= yc + 2.0 * e {
                out.displaced.merge(&b.solid);
                out.displaced.merge(&b.sealed);
                if level < b.open_min as f64 {
                    out.displaced.merge(&b.open);
                } else if level < b.open_max as f64 {
                    for &(k, s) in &b.open_cells {
                        if level < s as f64 {
                            out.displaced.add(cell_of(b.corner, k), 1.0);
                        }
                    }
                }
                continue;
            }
            // 跨过水面：逐格，浸没比例 = clamp((水面 − 格子中心高度) / 厚度 + 0.5)。
            let frac = |c: IVec3| ((surface - (origin.y + ry.dot(c.as_dvec3() + 0.5))) / e + 0.5).clamp(0.0, 1.0);
            for &(k, v) in &b.solid_cells {
                let c = cell_of(b.corner, k);
                let f = frac(c);
                if f > 0.0 {
                    out.displaced.add(c, v as f64 * f);
                }
            }
            for &k in &b.sealed_cells {
                let c = cell_of(b.corner, k);
                let f = frac(c);
                if f > 0.0 {
                    out.displaced.add(c, f);
                }
            }
            if level < b.open_max as f64 {
                for &(k, s) in &b.open_cells {
                    if level < s as f64 {
                        let c = cell_of(b.corner, k);
                        let f = frac(c);
                        if f > 0.0 {
                            out.displaced.add(c, f);
                        }
                    }
                }
            }
        }
        out
    }
}

/// 体积矩绕局部点 q 的一阶矩 Σ V·(c − q) 和 J = Σ V(|r|²I − rrᵀ)（每格当作一个点，和 Sable 逐格取中心一样）。
fn moments_about(m: &MassSums, q: DVec3) -> (DVec3, DMat3) {
    let s = &m.second;
    let sec = DMat3::from_cols(DVec3::new(s[0], s[3], s[4]), DVec3::new(s[3], s[1], s[5]), DVec3::new(s[4], s[5], s[2]));
    let outer = |a: DVec3, b: DVec3| DMat3::from_cols(a * b.x, a * b.y, a * b.z);
    // Σ V (c−q)(c−q)ᵀ = S − F qᵀ − q Fᵀ + V q qᵀ
    let sq = sec - outer(m.first, q) - outer(q, m.first) + outer(q, q) * m.m;
    let tr = sq.x_axis.x + sq.y_axis.y + sq.z_axis.z;
    (m.first - q * m.m, DMat3::from_diagonal(DVec3::splat(tr)) - sq)
}

/// 浮力 + 水阻力 + 空气阻力，加到 h.force、h.torque 上。
pub fn apply(h: &mut Hot, cold: &Cold, wet: &Wet, gravity: DVec3, dt: f64) {
    let rot = DMat3::from_quat(h.rot);
    let origin = h.pos - h.rot * cold.com;
    let gl = gravity.length();
    // 浮力：作用在排开的水的体积中心，方向和重力相反。
    if gl > 0.0 && wet.displaced.m > 1e-9 {
        let f = -gravity * (WATER_DENSITY * wet.displaced.m);
        let at = origin + rot * (wet.displaced.first / wet.displaced.m);
        h.force += f;
        h.torque += (at - h.pos).cross(f);
    }
    // 水阻力：逐格 −k·V·v(p) 加起来。
    let v_wet = wet.displaced.m;
    if v_wet > 1e-9 {
        let (first, j) = moments_about(&wet.displaced, cold.com);
        let rv = rot * first;
        let jw = rot * j * rot.transpose();
        // 显式积分不能让阻力一步就把速度反过来：系数按质量封顶。
        let k = WATER_DRAG.min(0.5 / (v_wet * h.inv_mass * dt).max(1e-12));
        h.force += -(h.vel * v_wet + h.ang.cross(rv)) * k;
        h.torque += -(rv.cross(h.vel) + jw * h.ang) * k;
    }
    air(h, cold, rot);
}

/// 空气阻力：½ρv²·Cd·迎风面积，迎风面积 = 各个方向露在外面的面里对着速度方向的那部分。
pub fn air(h: &mut Hot, cold: &Cold, rot: DMat3) {
    let speed = h.vel.length();
    if speed < 1e-6 {
        return;
    }
    let vl = rot.transpose() * (h.vel / speed);
    let f = &cold.hydro.faces;
    let area = vl.x.max(0.0) * f[0] + (-vl.x).max(0.0) * f[1] + vl.y.max(0.0) * f[2] + (-vl.y).max(0.0) * f[3] + vl.z.max(0.0) * f[4] + (-vl.z).max(0.0) * f[5];
    h.force += -h.vel * (0.5 * AIR_DENSITY * AIR_CD * area * speed);
}

/// 物体 i 这一步的水和空气受力。附近没水只算空气阻力；泡在水里时，溢出高度没建（或者斜得太多）先重建。
pub fn step_forces(h: &mut Hot, cold: &mut Cold, cache: &TerrainCache, gravity: DVec3, dt: f64, near_water: bool) {
    let rot = DMat3::from_quat(h.rot);
    if !near_water || gravity.length_squared() == 0.0 {
        cold.water_level = f64::NEG_INFINITY;
        if !cold.hydro.faces_built {
            cold.hydro.count_faces(&cold.grid);
        }
        air(h, cold, rot);
        return;
    }
    let up = (rot.transpose() * -gravity).normalize();
    if !cold.hydro.built || cold.hydro.up0.dot(up) < RETILT_COS {
        cold.hydro.rebuild(&cold.grid, up);
        cold.dry_version = cold.dry_version.wrapping_add(1);
    }
    let origin = h.pos - h.rot * cold.com;
    let wet = cold.hydro.wet(origin, rot, cache);
    // 渲染用：船中心那一列的水面（换到船的局部高度）。
    let top = (h.pos.y + crate::solver::radius(cold)).floor() as i32 + 1;
    let s = cache.surface(h.pos.x.floor() as i32, h.pos.z.floor() as i32, (h.pos.y - crate::solver::radius(cold)).floor() as i32 - 1, top);
    cold.water_level = if s.is_finite() { s - origin.y } else { f64::NEG_INFINITY };
    apply(h, cold, &wet, gravity, dt);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::World;
    use crate::terrain::Terrain;
    use glam::DQuat;
    use std::sync::Arc;
    use world::section::Section;

    fn grid(cells: impl IntoIterator<Item = IVec3>, block: &str) -> Grid {
        let b = world::id_of(block).unwrap();
        let mut g = Grid::default();
        for c in cells {
            g.set(c, b);
        }
        g.tighten();
        g
    }

    /// n³ 的空心盒子，open = 没有顶。
    fn shell(n: i32, open: bool) -> Vec<IVec3> {
        let mut v = Vec::new();
        for x in 0..n {
            for y in 0..n {
                for z in 0..n {
                    let side = x == 0 || x == n - 1 || y == 0 || z == 0 || z == n - 1;
                    if side || (y == n - 1 && !open) {
                        v.push(IVec3::new(x, y, z));
                    }
                }
            }
        }
        v
    }

    #[test]
    fn sealed_box_inside_is_sealed() {
        let g = grid(shell(5, false), "stone");
        let mut h = Hydro::default();
        h.rebuild(&g, DVec3::Y);
        assert!(h.dry_cell(IVec3::new(2, 2, 2), 1e9));
        assert!(!h.dry_cell(IVec3::new(0, 0, 0), -1e9), "石头格子不是空气");
    }

    #[test]
    fn open_box_spills_at_rim() {
        let g = grid(shell(5, true), "stone");
        let mut h = Hydro::default();
        h.rebuild(&g, DVec3::Y);
        // 船舷顶在 y = 5：水面没过 5 才进来。
        assert!(h.dry_cell(IVec3::new(2, 1, 2), 4.9));
        assert!(!h.dry_cell(IVec3::new(2, 1, 2), 5.1));
        // 侧面 y = 2 开个洞：水面过了洞底（y = 2）就进来。
        let mut cells = shell(5, true);
        cells.retain(|c| *c != IVec3::new(0, 2, 2));
        let g = grid(cells, "stone");
        h.rebuild(&g, DVec3::Y);
        assert!(h.dry_cell(IVec3::new(2, 1, 2), 1.9));
        assert!(!h.dry_cell(IVec3::new(2, 1, 2), 2.1));
    }

    /// 海：y ≤ 40 是石头，41..=62 是水（最上面一格水源高 8/9，水面 y = 62.89）。
    struct Sea;
    impl Terrain for Sea {
        fn section(&self, s: IVec3) -> Option<Arc<Section>> {
            let (stone, water) = (world::id_of("stone").unwrap(), world::id_of("water").unwrap());
            Some(Arc::new(Section::from_fn(|i| {
                let y = s.y * 16 + (i >> 8) as i32;
                if y <= 40 {
                    stone
                } else if y <= 62 {
                    water
                } else {
                    world::AIR
                }
            })))
        }
    }

    /// 放下去漂 secs 秒，返回最后船底（局部 y = 0 的底面）在水面下多深、最后的竖直速度、有没有碰到海床。
    fn float(cells: Vec<IVec3>, block: &str, secs: f64) -> (f64, f64, bool) {
        let b = world::id_of(block).unwrap();
        let mut w = World::new();
        let id = w.add(cells.into_iter().map(|c| (c, b)), DVec3::new(0.0, 62.0, 0.0), DQuat::IDENTITY).unwrap();
        for _ in 0..(secs * crate::HZ as f64) as usize {
            w.step_with(&Sea);
        }
        let ground = !w.contacts(id).is_empty();
        let pose = w.pose(id).unwrap();
        (62.0 + 8.0 / 9.0 - pose.origin.y, w.hot(id).unwrap().vel.y, ground)
    }

    fn slab(n: i32) -> Vec<IVec3> {
        (0..n).flat_map(|x| (0..n).map(move |z| IVec3::new(x, 0, z))).collect()
    }

    #[test]
    fn plank_raft_floats_at_half() {
        let (draft, vy, ground) = float(slab(6), "oak_planks", 20.0);
        assert!(!ground);
        assert!((draft - 0.5 / WATER_DENSITY).abs() < 0.03 && vy.abs() < 0.05, "吃水 {draft}，速度 {vy}");
    }

    #[test]
    fn stone_sinks() {
        let cells: Vec<IVec3> = (0..8).map(|i| IVec3::new(i & 1, i >> 2, i >> 1 & 1)).collect();
        let (draft, _, ground) = float(cells, "stone", 15.0);
        assert!(ground && draft > 20.0, "吃水 {draft}");
    }

    #[test]
    fn hollow_hulls() {
        // 封死的石头盒子：实心 728 格、质量 1456，排水 1456/ρ ≈ 1525 → 吃水 ≈ 10.6。
        let (d, vy, g) = float(shell(12, false), "stone", 30.0);
        assert!(!g && (d - 1456.0 / WATER_DENSITY / 144.0).abs() < 0.15 && vy.abs() < 0.05, "封死：吃水 {d}，速度 {vy}");
        // 没顶：实心 628 格 → 吃水 ≈ 9.14，船舷顶 12，不进水。
        let (d, vy, g) = float(shell(12, true), "stone", 30.0);
        assert!(!g && (d - 1256.0 / WATER_DENSITY / 144.0).abs() < 0.15 && vy.abs() < 0.05, "没顶：吃水 {d}，速度 {vy}");
        // 侧面底下开个洞：进水，沉。
        let mut cells = shell(12, true);
        cells.retain(|c| *c != IVec3::new(0, 1, 5));
        let (d, _, g) = float(cells, "stone", 30.0);
        assert!(g, "开洞：吃水 {d}");
        // 5³ 木板空心盒子：实心 98 格、质量 49 → 排水 51.3 → 吃水 ≈ 2.05。
        let (d, vy, g) = float(shell(5, false), "oak_planks", 20.0);
        assert!(!g && (d - 49.0 / WATER_DENSITY / 25.0).abs() < 0.08 && vy.abs() < 0.05, "木盒：吃水 {d}，速度 {vy}");
    }

    #[test]
    fn water_drag_slows() {
        let b = world::id_of("oak_planks").unwrap();
        let mut w = World::new();
        let id = w.add(slab(4).into_iter().map(|c| (c, b)), DVec3::new(0.0, 62.5, 0.0), DQuat::IDENTITY).unwrap();
        for _ in 0..120 {
            w.step_with(&Sea);
        }
        w.hot_mut(id).unwrap().vel = DVec3::new(5.0, 0.0, 0.0);
        for _ in 0..60 {
            w.step_with(&Sea);
        }
        let v = w.hot(id).unwrap().vel.x;
        assert!(v > 0.0 && v < 2.5, "{v}");
    }

    #[test]
    fn provider_lifts() {
        let b = world::id_of("oak_planks").unwrap();
        let engine = world::id_of("iron_block").unwrap();
        let mut w = World::new();
        w.register_provider(engine, Arc::new(|i: &crate::world::ForceInput| Some((DVec3::Y * 300.0, i.pos))));
        let mut cells: Vec<(IVec3, world::BlockId)> = slab(4).into_iter().map(|c| (c, b)).collect();
        cells.push((IVec3::new(1, 1, 1), engine));
        let id = w.add(cells, DVec3::new(0.0, 70.0, 0.0), DQuat::IDENTITY).unwrap();
        let y0 = w.pose(id).unwrap().origin.y;
        for _ in 0..60 {
            w.step_with(&Sea);
        }
        assert!(w.pose(id).unwrap().origin.y > y0 + 1.0);
    }
}
