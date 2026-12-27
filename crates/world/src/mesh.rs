//! 区段网格化：面剔除 + 贪心合并，每个面打包成 8 字节，按 6 个朝向分桶（第 7 桶放斜的、伸出格子的、镂空的，一直画；
//! 第 8 桶是只有近处才画的细节：花草、树叶片、圆枝；第 9 桶是远处代替圆枝的方枝）。
//!
//! 整格方块的面（两个 u32，低位在前）：
//!   word0: x(0..4) y(4..8) z(8..12) w-1(12..16) h-1(16..20) dir(20..23) 0(23) 泡在多深的水里(24..28)
//!   word1: 材质编号（visual.rs 的 materials）
//!   给光影包用的网格里 w、h 都是 1，bit 28 = 画叠加层，见 set_split
//! 其他形状的四边形：
//!   word0: x(0..4) y(4..8) z(8..12) 随机偏移 x(12..16) z(16..20) 桶(20..23) 1(23) 偏移 y(24..28)
//!          有偏移(28) 水平最多 0.125(29) 竖直最多 0.1(30)
//!   word1: 四边形编号（visual.rs 的 quads）
//! 流体的面（当半透明画，fluid_faces）：
//!   word0: x y z(0..12) 岩浆(12) 背面(13) 隔着玻璃的(14) 底边抬一点(15) 朝向(20..23) 1(23) 1(31)
//!          模组流体的编号 − 2(16..20 低 4 位、25..29 高 4 位，水和岩浆是 0，见 fluid_kind)
//!   word1: 西北、西南、东南、东北四角的高度（各 6 位，63 = 整格） 流向(24..32，0 = 静止，其余 = 角度 × 255 / 2π + 1)
//!   连成片的静止水面合成一张（bit 24）：word1 = x 方向几格 − 1（0..4） z 方向几格 − 1（4..8）
//! 朝向和切向轴（u × v = 法线，着色器里用同一张表）：
//!   0 +X: u=Y v=Z   1 -X: u=Z v=Y   2 +Y: u=Z v=X
//!   3 -Y: u=X v=Z   4 +Z: u=X v=Y   5 -Z: u=Y v=X

use crate::blocks::{flag, pos_seed, reg};
use crate::visual::{CARD, DETAIL, Look, NONE, PLAIN, mflag, visuals};
use crate::*;
use std::sync::Arc;

/// (法线轴, u 轴, v 轴, 法线方向)
pub const DIRS: [(usize, usize, usize, i32); 6] = [(0, 1, 2, 1), (0, 2, 1, -1), (1, 2, 0, 1), (1, 0, 2, -1), (2, 0, 1, 1), (2, 1, 0, -1)];

/// 分桶数：6 个朝向 + 一直画的 + 近处细节 + 远处替身。
pub const BUCKETS: usize = 9;
pub const MODEL_BIT: u32 = 1 << 23;
pub const FLUID_BIT: u32 = 1 << 31;
pub const WIDE_BIT: u32 = 1 << 24;
/// 静止水面一个角的高度：8/9 格。
const STILL: u32 = 56;

/// 流体面的 word0 里记编号的几位。
fn kind_bits(kind: u8) -> u32 {
    let k = kind.saturating_sub(blocks::FIRST_MOD - 1) as u32;
    (k & 15) << 16 | (k >> 4) << 25
}

/// 流体面（word0 带 [`FLUID_BIT`]）是哪种流体（`State::liquid` 的编号）。
pub fn fluid_kind(w0: u32) -> u8 {
    match w0 >> 16 & 15 | (w0 >> 25 & 15) << 4 {
        0 if w0 & 1 << 12 != 0 => blocks::LAVA,
        0 => blocks::WATER,
        k => k as u8 + blocks::FIRST_MOD - 1,
    }
}

#[derive(Default)]
pub struct SectionMesh {
    /// 区段坐标（x, y, z），单位 16 格。
    pub pos: [i32; 3],
    /// 按桶 0..7 依次排好的面。
    pub faces: Vec<u64>,
    pub counts: [u32; BUCKETS],
    /// 半透明的面和它们的中心（区段内坐标），画之前要按远近排序。
    pub translucent: Vec<(u64, [f32; 3])>,
}

/// 中心列和周围 8 列，下标 [z][x]，各 0..3。
pub struct Neighborhood(pub [[Arc<Column>; 3]; 3]);

impl Neighborhood {
    pub fn center(&self) -> &Column {
        &self.0[1][1]
    }

    /// 以中心列为原点的坐标取方块，x/z 允许 -16..32。
    #[inline]
    fn get(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0[((z >> 4) + 1) as usize][((x >> 4) + 1) as usize].get((x & 15) as usize, y, (z & 15) as usize)
    }
}

/// 按别的方块画的格子（穿墙接线器的中间那格画被穿过的方块）：世界坐标 → 当成哪个状态网格化。
static SKINS: std::sync::RwLock<Option<std::collections::HashMap<[i32; 3], BlockId>>> = std::sync::RwLock::new(None);
static SKIN_N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn set_skin(p: [i32; 3], id: Option<BlockId>) {
    let mut g = SKINS.write().unwrap();
    let m = g.get_or_insert_with(Default::default);
    match id {
        Some(id) => m.insert(p, id),
        None => m.remove(&p),
    };
    SKIN_N.store(m.len(), std::sync::atomic::Ordering::Relaxed);
}

/// 换存档时清掉。
pub fn clear_skins() {
    *SKINS.write().unwrap() = None;
    SKIN_N.store(0, std::sync::atomic::Ordering::Relaxed);
}

fn apply_skins(padded: &mut [BlockId], origin: [i32; 3]) {
    if SKIN_N.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        return;
    }
    let g = SKINS.read().unwrap();
    for (p, &id) in g.iter().flatten() {
        let l = [p[0] - origin[0] + 1, p[1] - origin[1] + 1, p[2] - origin[2] + 1];
        if l.iter().all(|&v| (0..P as i32).contains(&v)) {
            padded[pidx(l[0] as usize, l[1] as usize, l[2] as usize)] = id;
        }
    }
}

/// 给光影包用的网格：近处的面一格一个，叠加层另出一个面（[`OVERLAY_BIT`]），树叶当镂空的画、不出树叶片。
static SPLIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// 整格方块的面画的是材质的叠加层，只在光影包的网格里有。
pub const OVERLAY_BIT: u32 = 1 << 28;

/// 现在是不是不合并面。
pub fn split() -> bool {
    SPLIT.load(std::sync::atomic::Ordering::Relaxed)
}

/// 换了以后，近处已经出过的网格要调用方自己重做。
pub fn set_split(on: bool) {
    SPLIT.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub const P: usize = 18;

#[inline]
pub fn pidx(x: usize, y: usize, z: usize) -> usize {
    (y * P + z) * P + x
}

/// 网格化一整列；返回非空的区段。fine = 要不要近处细节（花草、树叶片、圆枝），见 visual::DETAIL。
pub fn mesh_column(n: &Neighborhood, cx: i32, cz: i32, fine: bool) -> Vec<SectionMesh> {
    profile::zone!("mesh_column");
    let mut padded = vec![AIR; P * P * P];
    (0..n.center().height.sections()).filter_map(|i| mesh_one(n, cx, i, cz, fine, &mut padded)).collect()
}

/// 网格化一列里的一个区段（改方块时只重建受影响的区段用）。`sy` 是世界的区段 y，超出世界高度的没有网格。
pub fn mesh_section_of(n: &Neighborhood, cx: i32, sy: i32, cz: i32, fine: bool) -> Option<SectionMesh> {
    let mut padded = vec![AIR; P * P * P];
    mesh_one(n, cx, n.center().height.index(sy)?, cz, fine, &mut padded)
}

/// `i` 是列里的下标。
fn mesh_one(n: &Neighborhood, cx: i32, i: usize, cz: i32, fine: bool, padded: &mut [BlockId]) -> Option<SectionMesh> {
    let here = &n.center().sections;
    here[i].as_ref()?;
    // 四面八方都是实心地底：没有面。最底下的区段下面是虚空，总有朝下的面
    let deep = crate::terrain_gen::buried;
    if i > 0
        && deep(&here[i])
        && here.get(i + 1).is_some_and(deep)
        && deep(&here[i - 1])
        && [(0, 1), (2, 1), (1, 0), (1, 2)].iter().all(|&(z, x)| deep(&n.0[z][x].sections[i]))
    {
        return None;
    }
    let sy = n.center().height.section_y(i);
    let y0 = sy * SECTION;
    // 拷一份带 1 格边框的 18³ 数组，边界查询就不用分支了。
    for py in 0..P {
        for pz in 0..P {
            for px in 0..P {
                padded[pidx(px, py, pz)] = n.get(px as i32 - 1, y0 + py as i32 - 1, pz as i32 - 1);
            }
        }
    }
    apply_skins(padded, [cx * 16, y0, cz * 16]);
    mesh_section(padded, [cx, sy, cz], false, fine)
}

const STEP: [isize; 6] = [1, -1, (P * P) as isize, -((P * P) as isize), P as isize, -(P as isize)];

/// 一格流体的面（原版 FluidRenderer）。
/// 平的静止水面不直接出，记在 calm 里（1 只有正面，2 两面都要），回头合并。
fn fluid_faces(padded: &[BlockId], pi: usize, at: [usize; 3], out: &mut Vec<(u64, [f32; 3])>, calm: &mut Vec<u8>) {
    use crate::blocks::{LAVA, WATER};
    let r = reg();
    let id = padded[pi];
    let me = r.states[id as usize].fluid;
    let kind = r.states[id as usize].liquid;
    let cell = |dx: i32, dy: i32, dz: i32| padded[(pi as isize + dx as isize + dy as isize * (P * P) as isize + dz as isize * P as isize) as usize];
    let same = |b: BlockId| r.states[b as usize].liquid == kind;
    // 流体高度：上面还是它 = 整格；不是它 = 0，实心 = −1。上面一行越界时当空气。
    let top_edge = pi >= P * P * (P - 1);
    let height = |dx: i32, dz: i32| -> f32 {
        let b = cell(dx, 0, dz);
        let s = &r.states[b as usize];
        if s.liquid == kind {
            if !top_edge && same(cell(dx, 1, dz)) { 1.0 } else { (s.fluid & 15) as f32 / 9.0 }
        } else if s.flag(flag::BLOCKS_MOTION) {
            -1.0
        } else {
            0.0
        }
    };
    let nb = blocks::DIR_VEC.map(|v| cell(v[0], v[1], v[2]));
    // 邻居（或自己）朝这边的形状盖住了水面以下的部分没有。
    let hidden = |b: BlockId, side: usize, h: f32| match r.states[b as usize].occ[side] {
        0 => false,
        1 => side != 3 || h >= 1.0,
        _ => side / 2 != 1 && r.outline(b).iter().any(|q| {
            let (a, w) = (side / 2, 2 - side / 2);
            let touch = if side % 2 == 0 { q[a + 3] > 0.999 } else { q[a] < 0.001 };
            touch && q[1] < 0.001 && q[4] >= h - 0.001 && q[w] < 0.001 && q[w + 3] > 0.999
        }),
    };
    let shown = |d: usize| !same(nb[d]) && r.states[id as usize].occ[d] != 1;
    let own = height(0, 0);
    let mut h = [1.0f32; 4];
    if own < 1.0 {
        let corner = |dx: i32, dz: i32| {
            let (a, b) = (height(dx, 0), height(0, dz));
            if a >= 1.0 || b >= 1.0 {
                return 1.0;
            }
            let (mut sum, mut n) = (0.0, 0.0);
            let mut add = |v: f32| {
                if v >= 0.8 {
                    (sum, n) = (sum + v * 10.0, n + 10.0);
                } else if v >= 0.0 {
                    (sum, n) = (sum + v, n + 1.0);
                }
            };
            if a > 0.0 || b > 0.0 {
                let c = height(dx, dz);
                if c >= 1.0 {
                    return 1.0;
                }
                add(c);
            }
            add(own);
            add(a);
            add(b);
            sum / n
        };
        h = [corner(-1, -1), corner(-1, 1), corner(1, 1), corner(1, -1)];
    }
    let down = shown(3) && !hidden(nb[3], 2, 8.0 / 9.0);
    let bits = h.map(|v| (v * 63.0).round() as u32);
    let w1 = bits[0] | bits[1] << 6 | bits[2] << 12 | bits[3] << 18;
    let [x, y, z] = at;
    let base = x as u32 | (y as u32) << 4 | (z as u32) << 8 | if kind == LAVA { 1 << 12 } else { 0 } | if down { 1 << 15 } else { 0 } | MODEL_BIT | FLUID_BIT | kind_bits(kind);
    let mut push = |d: usize, extra: u32, w1: u32, c: [f32; 3]| {
        let w0 = base | extra | (d as u32) << 20;
        out.push((w0 as u64 | (w1 as u64) << 32, [x as f32 + c[0], y as f32 + c[1], z as f32 + c[2]]));
    };
    if !same(nb[2]) && !hidden(nb[2], 3, h.iter().copied().fold(1.0, f32::min)) {
        // 流向（FlowingFluid.getFlow，只要水平方向）
        let mut f = [0.0f32; 2];
        let mine = (me & 15) as f32 / 9.0;
        for (k, d) in [(0, 0usize), (0, 1), (1, 4), (1, 5)] {
            let b = nb[d];
            let s = &r.states[b as usize];
            if s.fluid != 0 && s.liquid != kind {
                continue;
            }
            let sign = if d % 2 == 0 { 1.0 } else { -1.0 };
            let n = (s.fluid & 15) as f32 / 9.0;
            if n > 0.0 {
                f[k] += sign * (mine - n);
            } else if !s.flag(flag::BLOCKS_MOTION) && pi >= P * P {
                let v = blocks::DIR_VEC[d];
                let u = &r.states[cell(v[0], -1, v[2]) as usize];
                if u.liquid == kind {
                    f[k] += sign * (mine - ((u.fluid & 15) as f32 / 9.0 - 8.0 / 9.0));
                }
            }
        }
        let flow = if f[0].abs() < 1e-5 && f[1].abs() < 1e-5 { 0 } else { (f[1].atan2(f[0]).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * 254.0).round() as u32 + 1 };
        let mid = (h[0] + h[1] + h[2] + h[3]) / 4.0;
        // 水面从下面也看得到（除非上面整片盖着实心方块）
        let open = top_edge || (-1..=1).any(|dx| (-1..=1).any(|dz| {
            let b = cell(dx, 1, dz);
            !same(b) && !r.states[b as usize].flag(flag::SOLID_RENDER)
        }));
        if kind == WATER && flow == 0 && bits == [STILL; 4] {
            calm.resize(4096, 0);
            calm[y << 8 | z << 4 | x] = 1 + open as u8;
        } else {
            push(2, 0, w1 | flow << 24, [0.5, mid, 0.5]);
            if open {
                push(2, 1 << 13, w1 | flow << 24, [0.5, mid, 0.5]);
            }
        }
    }
    if down {
        push(3, 0, w1, [0.5, 0.0, 0.5]);
    }
    let has_overlay = kind == WATER || kind >= blocks::FIRST_MOD && visuals().fluids[(kind - blocks::FIRST_MOD) as usize].overlay.is_some();
    for (d, a, b) in [(5usize, 0, 3), (4, 2, 1), (1, 1, 0), (0, 3, 2)] {
        if !shown(d) || hidden(nb[d], d ^ 1, h[a].max(h[b])) {
            continue;
        }
        let v = blocks::DIR_VEC[d];
        let c = [0.5 + v[0] as f32 * 0.5, h[a].max(h[b]) * 0.5, 0.5 + v[2] as f32 * 0.5];
        let k = r.block(nb[d]);
        let overlay = has_overlay && (k.is("HalfTransparentBlock") || k.is("LeavesBlock"));
        push(d, if overlay { 1 << 14 } else { 0 }, w1, c);
        if !overlay {
            push(d, 1 << 13, w1, c);
        }
    }
}

/// 把平静的水面出成面。`merge`：能不能合成大片（同一区段里还有别的半透明方块时不合，不然前后顺序会排错）。
fn calm_faces(calm: &mut [u8], merge: bool, out: &mut Vec<(u64, [f32; 3])>) {
    for (y, layer) in calm.chunks_exact_mut(256).enumerate() {
        for k in 0..256 {
            let v = layer[k];
            if v == 0 {
                continue;
            }
            let (x, z) = (k & 15, k >> 4);
            let (mut w, mut h) = (1, 1);
            if merge {
                while x + w < 16 && layer[k + w] == v {
                    w += 1;
                }
                while z + h < 16 && layer[k + h * 16..][..w].iter().all(|&q| q == v) {
                    h += 1;
                }
            }
            (0..h).for_each(|d| layer[k + d * 16..][..w].fill(0));
            let w0 = x as u32 | (y as u32) << 4 | (z as u32) << 8 | 2 << 20 | MODEL_BIT | FLUID_BIT | WIDE_BIT;
            let w1 = (w as u32 - 1) | (h as u32 - 1) << 4;
            let c = [x as f32 + w as f32 / 2.0, y as f32 + 8.0 / 9.0, z as f32 + h as f32 / 2.0];
            out.push((w0 as u64 | (w1 as u64) << 32, c));
            if v == 2 {
                out.push(((w0 | 1 << 13) as u64 | (w1 as u64) << 32, c));
            }
        }
    }
}

/// 远一点的树冠：埋在里面的枝干、只剩一个小口的空腔换成树叶，里面那些看不见的面就都没了。
fn fill_crowns(padded: &[BlockId]) -> Option<Vec<BlockId>> {
    let vis = visuals();
    let leaf = |id: BlockId| vis.skip[id as usize] == 4;
    if !padded.iter().any(|&b| leaf(b)) {
        return None;
    }
    let mut out: Option<Vec<BlockId>> = None;
    for y in 1..P - 1 {
        for z in 1..P - 1 {
            for x in 1..P - 1 {
                let i = pidx(x, y, z);
                let wood = matches!(vis.look(padded[i]), Look::Branch);
                if padded[i] != AIR && !wood {
                    continue;
                }
                let nb = STEP.map(|s| padded[(i as isize + s) as usize]);
                let near = nb.iter().filter(|&&n| leaf(n)).count();
                let closed = if wood { near > 1 && nb.iter().all(|&n| leaf(n) || matches!(vis.look(n), Look::Branch)) } else { near >= 5 };
                if closed {
                    let id = nb.into_iter().find(|&n| leaf(n)).unwrap();
                    out.get_or_insert_with(|| padded.to_vec())[i] = id;
                }
            }
        }
    }
    out
}

/// 网格化一个带 1 格边框的 18³ 区段。`far`：远景（只画整格方块，随机变体固定用第一个；水、半砖、楼梯、玻璃当不透明的整块）。
/// `fine`：带近处细节（树叶片）。
pub fn mesh_section(padded: &[BlockId], pos: [i32; 3], far: bool, fine: bool) -> Option<SectionMesh> {
    mesh_with(padded, pos, far, fine, SPLIT.load(std::sync::atomic::Ordering::Relaxed) && !far)
}

fn mesh_with(padded: &[BlockId], pos: [i32; 3], far: bool, fine: bool, split: bool) -> Option<SectionMesh> {
    let r = reg();
    let vis = visuals();
    let mut m = SectionMesh { pos, ..Default::default() };
    let mut buckets: [Vec<u64>; BUCKETS] = Default::default();
    let filled = (!far && !fine && !split && vis.shell).then(|| fill_crowns(padded)).flatten();
    let padded = filled.as_deref().unwrap_or(padded);
    // 每一格的六面材质（只有整格方块有）。
    let far_grass = match vis.look(GRASS) {
        Look::Cube(c) if far => Some([c.list[0].1[2]; 6]),
        _ => None,
    };
    let mut cubes: Vec<Option<&[u16; 6]>> = vec![None; 4096];
    // 有蓬松壳时、在远景里，树叶也当实心的：贴着它的面、埋在它里面的枝干都不画
    let leaf_solid = far || vis.shell && !split;
    // 远景里半砖、楼梯、玻璃用的整格材质
    let roof = |id: BlockId| if far && crate::is_roof(id) { vis.roofs.get(&id) } else { None };
    let solid: Vec<bool> = padded.iter().map(|&b| r.states[b as usize].flag(flag::SOLID_RENDER) || leaf_solid && vis.skip[b as usize] == 4 || far && r.states[b as usize].fluid != 0 || roof(b).is_some()).collect();
    // 远景里每种流体的六面材质，下标是编号
    let far_fluids: Vec<[u16; 6]> = if far { (0..r.fluids.len()).map(|k| [vis.far_fluid(k as u8); 6]).collect() } else { Vec::new() };
    let mut calm = Vec::new();
    let mut plain_water = true;
    let mut any_cube = false;
    for y in 0..16usize {
        for z in 0..16usize {
            for x in 0..16usize {
                let pi = pidx(x + 1, y + 1, z + 1);
                let id = padded[pi];
                if id == AIR {
                    continue;
                }
                let at = |d: usize| (pi as isize + STEP[d]) as usize;
                if (0..6).all(|d| solid[at(d)]) {
                    continue; // 四面八方都被实心方块包住
                }
                if r.states[id as usize].fluid != 0 {
                    if far {
                        cubes[y << 8 | z << 4 | x] = Some(&far_fluids[r.states[id as usize].liquid as usize]);
                        any_cube = true;
                        continue;
                    }
                    // 水里面：四面八方都是一样的水
                    if (0..6).all(|d| padded[at(d)] == id) && matches!(vis.look(id), Look::None) {
                        continue;
                    }
                }
                if let Some(mats) = roof(id) {
                    cubes[y << 8 | z << 4 | x] = Some(mats);
                    any_cube = true;
                    continue;
                }
                let wp = [pos[0] * 16 + x as i32, pos[1] * 16 + y as i32, pos[2] * 16 + z as i32];
                if r.states[id as usize].fluid != 0 {
                    fluid_faces(padded, pi, [x, y, z], &mut m.translucent, &mut calm);
                }
                let look = vis.look(id);
                match look {
                    Look::None => {}
                    Look::Cube(c) => {
                        let mats = if c.list.len() == 1 || far { &c.list[0].1 } else { c.pick(&mut blocks::Lcg::new(pos_seed(wp[0], wp[1], wp[2]))) };
                        if vis.materials[mats[0] as usize].flags & mflag::TRANSLUCENT != 0 {
                            for d in 0..6 {
                                if !vis.face_visible(id, padded[at(d)], d) {
                                    continue;
                                }
                                let w0 = x as u32 | (y as u32) << 4 | (z as u32) << 8 | (d as u32) << 20;
                                let n = blocks::DIR_VEC[d].map(|v| v as f32 * 0.5 + 0.5);
                                plain_water = false;
                                m.translucent.push((w0 as u64 | (mats[d] as u64) << 32, [x as f32 + n[0], y as f32 + n[1], z as f32 + n[2]]));
                            }
                        } else {
                            // 远处的草坡整块用草皮，不然一级级台阶露出泥土，山看着发褐
                            let mats = if id == GRASS { far_grass.as_ref().unwrap_or(mats) } else { mats };
                            let mats = vis.far_cubes[r.states[id as usize].block as usize].as_ref().filter(|_| far).unwrap_or(mats);
                            cubes[y << 8 | z << 4 | x] = Some(mats);
                            any_cube = true;
                            let cards = vis.cards[r.states[id as usize].block as usize];
                            if cards != u32::MAX && fine && !split {
                                let open = |d: &usize| !solid[at(*d)] && vis.skip[padded[at(*d)] as usize] != 4;
                                let k = pos_seed(wp[0], wp[1], wp[2]) as u32 >> 3;
                                let w0 = x as u32 | (y as u32) << 4 | (z as u32) << 8 | MODEL_BIT | (DETAIL as u32) << 20;
                                for d in (0..6).filter(open) {
                                    let first = cards + (d as u32 * 4 + (k >> d & 3)) * CARD;
                                    buckets[DETAIL as usize].extend((first..first + CARD).map(|q| w0 as u64 | (q as u64) << 32));
                                }
                            }
                        }
                    }
                    Look::Branch if far => {}
                    Look::Branch => {
                        let b = crate::branch::of(id).unwrap();
                        let nb: [BlockId; 6] = std::array::from_fn(|d| padded[at(d)]);
                        let w0 = (x as u32 | (y as u32) << 4 | (z as u32) << 8 | MODEL_BIT | 6 << 20) as u64;
                        let [.., near, plain] = &mut buckets;
                        let leafy = std::array::from_fn(|d| vis.skip[nb[d] as usize] == 4);
                        crate::branch::mesh(b, nb, leafy, vis.branches, |q| near.push(w0 | (q as u64) << 32), |q| plain.push(w0 | (q as u64) << 32));
                    }
                    Look::Parts { .. } if far => {}
                    Look::Parts { .. } => {
                        let mut base = x as u32 | (y as u32) << 4 | (z as u32) << 8 | MODEL_BIT;
                        let b = r.block(id);
                        if b.offset != 0 {
                            let s = pos_seed(wp[0], 0, wp[2]);
                            let lim = |v: i64| if b.max_h < 0.2 { (v & 15).clamp(4, 11) } else { v & 15 } as u32;
                            base |= lim(s) << 12 | lim(s >> 8) << 16 | 1 << 28;
                            if b.offset == 2 {
                                base |= ((s >> 4 & 15) as u32) << 24 | if b.max_v < 0.15 { 1 << 30 } else { 0 };
                            } else {
                                base |= 15 << 24;
                            }
                        }
                        let mut seen = [2u8; 6];
                        vis.pick_models(id, wp[0], wp[1], wp[2], |model| {
                            for e in &vis.models[model as usize] {
                                if e.cull != NONE {
                                    let d = e.cull as usize;
                                    if seen[d] == 2 {
                                        seen[d] = vis.face_visible(id, padded[at(d)], d) as u8;
                                    }
                                    if seen[d] == 0 {
                                        continue;
                                    }
                                }
                                let f = (base | (e.bucket as u32) << 20) as u64 | (e.quad as u64) << 32;
                                if e.translucent {
                                    plain_water = false;
                                    let q = &vis.quads[e.quad as usize];
                                    let c = |a: usize| q.pos.iter().map(|p| p[a]).sum::<f32>() / 4.0;
                                    m.translucent.push((f, [x as f32 + c(0), y as f32 + c(1), z as f32 + c(2)]));
                                } else {
                                    buckets[e.bucket as usize].push(f);
                                }
                            }
                        });
                    }
                }
            }
        }
    }

    calm_faces(&mut calm, plain_water && !split, &mut m.translucent);
    if !fine {
        buckets[DETAIL as usize].clear();
    }
    let mut mask = [0u32; 256];
    for (d, &(na, ua, va, _)) in DIRS.iter().enumerate() {
        let before = m.faces.len();
        for s in 0..if any_cube { 16usize } else { 0 } {
            // 当前切片上每个格子的可见面（材质编号 + 1，0 = 没有面）。
            let mut any = false;
            for v in 0..16usize {
                for u in 0..16usize {
                    let mut p = [0usize; 3];
                    (p[na], p[ua], p[va]) = (s, u, v);
                    let mut f = 0;
                    if let Some(mats) = cubes[p[1] << 8 | p[2] << 4 | p[0]] {
                        let pi = pidx(p[0] + 1, p[1] + 1, p[2] + 1);
                        let q = (pi as isize + STEP[d]) as usize;
                        if !solid[q] && (padded[q] == AIR || vis.face_visible(padded[pi], padded[q], d)) {
                            f = mats[d] as u32 + 1;
                            let wet = |i: usize| r.states[padded[i] as usize].fluid & blocks::fluid::WATER != 0;
                            if !far && wet(q) {
                                let depth = (q..P * P * P).step_by(P * P).take_while(|&i| wet(i)).count();
                                // 一直到区段顶上都是水：上面还有多深不知道，当很深
                                let open = q + depth * P * P < P * P * P;
                                f |= (if open { depth.min(15) } else { 15 } as u32) << 20;
                            }
                            any = true;
                        }
                    }
                    mask[v * 16 + u] = f;
                }
            }
            if !any {
                continue;
            }
            // 贪心合并：先沿 u 扩宽，再沿 v 扩高。
            for v in 0..16usize {
                let mut u = 0usize;
                while u < 16 {
                    let key = mask[v * 16 + u];
                    let (mat, sunk) = (key & 0xfffff, key >> 20);
                    if mat == 0 {
                        u += 1;
                        continue;
                    }
                    let mut w = 1;
                    while !split && u + w < 16 && mask[v * 16 + u + w] == key {
                        w += 1;
                    }
                    let mut h = 1;
                    while !split && v + h < 16 && mask[(v + h) * 16 + u..][..w].iter().all(|&x| x == key) {
                        h += 1;
                    }
                    for dv in 0..h {
                        mask[(v + dv) * 16 + u..][..w].fill(0);
                    }
                    let mut p = [0u32; 3];
                    (p[na], p[ua], p[va]) = (s as u32, u as u32, v as u32);
                    let w0 = p[0] | p[1] << 4 | p[2] << 8 | ((w - 1) as u32) << 12 | ((h - 1) as u32) << 16 | (d as u32) << 20 | sunk << 24;
                    let f = w0 as u64 | ((mat - 1) as u64) << 32;
                    // 镂空的单独放：只有这一桶要查贴图挖洞。
                    let look = &vis.materials[mat as usize - 1];
                    let cut = if split { mflag::CUTOUT | mflag::LEAF } else { mflag::CUTOUT };
                    if look.flags & cut != 0 { buckets[6].push(f) } else { m.faces.push(f) }
                    if split && look.overlay != u32::MAX {
                        buckets[6].push(f | OVERLAY_BIT as u64);
                    }
                    u += w;
                }
            }
        }
        m.faces.extend_from_slice(&buckets[d]);
        m.counts[d] = (m.faces.len() - before) as u32;
    }
    for d in [NONE, DETAIL, PLAIN] {
        m.faces.extend_from_slice(&buckets[d as usize]);
        m.counts[d as usize] = buckets[d as usize].len() as u32;
    }
    if m.faces.is_empty() && m.translucent.is_empty() { None } else { Some(m) }
}
