//! 碰撞检测：一个物体对地形，产出接触点。
//!
//! 1. 船的每个 16³ 区段、每个 4³ 小块先算世界包围盒，地形缓存里这一片没有碰撞就整块跳过；
//! 2. 挨着地形的小块，临时生成船的表面采样点（不常驻内存），逐个查地形 → 船的点陷进地形 / 快碰到地形；
//! 3. 这一片里地形的"凸棱"采样点，换到船的局部坐标查船 → 地形的尖角戳进船底（船压在山脊、台阶边上）；
//! 4. 按法线方向分组，每组最多留 4 个点（最深的、离它最远的、三角形面积最大的、再补一个最分散的），总数不超过 16。
//!
//! 和 Sable 的区别：Sable 每对方块一个接触流形（一对物体最多 256 个），这里一对物体最后最多 16 个点。

use crate::body::{Cold, Hot};
use crate::grid::{Chunk, Grid};
use crate::props;
use crate::shape::{self, DIRS, Shape};
use crate::terrain::{TSection, TerrainCache};
use crate::voxel::{Probe, RawProbe, Voxels, finish_probes, idx, point_query};
use glam::{DMat3, DQuat, DVec3, IVec3};
use std::cell::Cell;
use world::{AIR, BlockId};

/// 基础摩擦系数（再乘两边方块的摩擦乘数，和 Sable 一样是乘数）。
pub const BASE_FRICTION: f64 = 0.6;
/// 一对物体最多留几个接触点。
const MAX_POINTS: usize = 32;

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    /// 配对编号：同一个采样点每步一样，用来继承上一步的冲量（暖启动）。
    pub key: u64,
    /// 接触点在物体上的位置（物体局部坐标，相对重心）。
    pub r: DVec3,
    /// 船对船时：同一个接触点在另一个物体上的位置（那个物体的局部坐标，相对它的重心）。对地形时不用。
    pub rb: DVec3,
    /// 检测时接触点的世界位置。
    pub anchor0: DVec3,
    /// 把物体推开的方向（世界坐标）。
    pub normal: DVec3,
    /// 检测时的间距（负 = 穿进去）。
    pub sep0: f64,
    pub friction: f64,
    pub restitution: f64,
    /// 检测时的法向相对速度（弹性用）。
    pub vn0: f64,
    /// 累积冲量（法向、两个切向）。
    pub jn: f64,
    pub jt: [f64; 2],
    pub max_jn: f64,
}

/// 一个物体的接触缓存：上次检测的结果，以及检测之后物体最多走了多远。
/// 走得不远（drift + 这一步要走的 < 检测时的余量）就直接沿用，不重新检测：每个点的间距按它跟着物体移动了多少来更新。
#[derive(Default)]
pub struct Touch {
    pub list: Vec<Contact>,
    pub margin: f64,
    pub drift: f64,
}

impl Touch {
    /// 下一步必须重新检测（方块变了、地形变了）。
    pub fn invalidate(&mut self) {
        self.margin = 0.0;
    }
}

/// 地形缓存的查询游标：记住上一次查到的区段，连续查同一个区段时不用再查哈希表。
struct Cursor<'a> {
    cache: &'a TerrainCache,
    last: Cell<Option<(IVec3, &'a TSection)>>,
}

impl<'a> Cursor<'a> {
    #[inline]
    fn section(&self, s: IVec3) -> Option<&'a TSection> {
        if let Some((k, t)) = self.last.get()
            && k == s
        {
            return Some(t);
        }
        let t = self.cache.get(s)?.as_deref()?;
        self.last.set(Some((s, t)));
        Some(t)
    }
}

impl Cursor<'_> {
    /// 格子 c 周围 (2r+1)³ 有没有碰撞格子（r = 1、2、4）。没缓存的区段当作有。
    #[inline]
    fn near(&self, c: IVec3, r: u32) -> bool {
        match self.section(c >> 4i32) {
            Some(t) => {
                let bits = match r {
                    1 => &t.near,
                    2 => &t.near2,
                    _ => &t.near4,
                };
                let i = idx(c & 15);
                bits[i >> 6] >> (i & 63) & 1 != 0
            }
            None => true,
        }
    }

    /// 世界小块 b 里的地形凸棱采样点。
    #[inline]
    fn brick_probes(&self, b: IVec3) -> &[Probe] {
        match self.section(b >> 2i32) {
            Some(t) => {
                let l = b & 3;
                let i = ((l.y << 4) | (l.z << 2) | l.x) as usize;
                if t.probe_bricks >> i & 1 == 0 { &[] } else { &t.probes[t.start[i] as usize..t.start[i + 1] as usize] }
            }
            None => &[],
        }
    }

    /// 世界小块 b 里有没有地形凸棱采样点。
    #[inline]
    fn has_probes(&self, b: IVec3) -> bool {
        self.section(b >> 2i32).is_some_and(|t| {
            let l = b & 3;
            t.probe_bricks >> ((l.y << 4) | (l.z << 2) | l.x) & 1 != 0
        })
    }

    /// 这片格子范围（含）里有没有碰撞（按 4³ 小块粗查），和 `TerrainCache::any_in` 一样，只是区段查找有缓存。
    fn any_in(&self, lo: IVec3, hi: IVec3) -> bool {
        let (blo, bhi) = (lo >> 2i32, hi >> 2i32);
        for sx in (lo.x >> 4)..=(hi.x >> 4) {
            for sy in (lo.y >> 4)..=(hi.y >> 4) {
                for sz in (lo.z >> 4)..=(hi.z >> 4) {
                    let s = IVec3::new(sx, sy, sz);
                    let Some(t) = self.section(s) else { return true };
                    if t.occ.bricks == 0 {
                        continue;
                    }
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
}

impl Voxels for Cursor<'_> {
    #[inline]
    fn cell(&self, c: IVec3) -> (Shape, BlockId) {
        match self.section(c >> 4) {
            Some(t) => {
                let i = idx(c & 15);
                if t.occ.collides(i) {
                    let b = t.blocks[i];
                    (shape::of(b), b)
                } else {
                    (Shape::None, AIR)
                }
            }
            None => (Shape::None, AIR),
        }
    }

    #[inline]
    fn is_full(&self, c: IVec3) -> bool {
        self.section(c >> 4).is_some_and(|t| t.occ.is_full(idx(c & 15)))
    }
}

/// 一个局部盒子 [lo, hi]（格子坐标）旋转平移后的世界包围盒，再往外扩 pad，取整成格子范围（含）。
#[inline]
pub fn world_cells(origin: DVec3, rot: DMat3, lo: DVec3, hi: DVec3, pad: f64) -> (IVec3, IVec3) {
    let c = (lo + hi) * 0.5;
    let e = (hi - lo) * 0.5;
    let wc = origin + rot * c;
    // 旋转后的半径：|R|·e。
    let abs = DMat3::from_cols(rot.x_axis.abs(), rot.y_axis.abs(), rot.z_axis.abs());
    let we = abs * e + pad;
    ((wc - we).floor().as_ivec3(), (wc + we).floor().as_ivec3())
}

/// 一个 4³ 小块里的采样点去重表：整格方块的面角点都在整数格点上，小块里一共 5³ = 125 个，用一个 u128 记哪些已经有了。
pub(crate) struct Verts {
    pub bits: u128,
    pub block: [BlockId; 125],
    /// 这个角在哪几个露在外面的面上。
    pub dirs: [u8; 125],
}

impl Verts {
    #[inline]
    fn put(&mut self, v: IVec3, block: BlockId, dir: usize) {
        let i = (v.y * 25 + v.z * 5 + v.x) as u32;
        if self.bits >> i & 1 == 0 {
            self.bits |= 1 << i;
            self.block[i as usize] = block;
            self.dirs[i as usize] = 0;
        }
        self.dirs[i as usize] |= 1 << dir;
    }
}

/// 船上一格的表面采样点：整格方块每个露在外面的面取 4 个角（面中心不取：地形的尖角戳到面中间由地形那边的凸棱采样点负责），
/// 记进小块的顶点表（v 是相对小块最小角的格子坐标）；小盒子方块取盒子的 8 个角，放进 raw（很少，排序去重）。
/// 同区段内的邻居直接查位图，区段边上才查哈希表。
#[inline]
pub(crate) fn ship_cell_probes(grid: &Grid, s: IVec3, ch: &Chunk, l: IVec3, v: IVec3, verts: &mut Verts, raw: &mut Vec<RawProbe>) {
    let i = idx(l);
    let c = s * 16 + l;
    if !ch.occ.is_full(i) {
        crate::voxel::cell_probes(grid, c, raw);
        return;
    }
    let block = ch.blocks[i];
    for (d, dir) in DIRS.iter().enumerate() {
        let n = l + *dir;
        let covered = if n.cmpge(IVec3::ZERO).all() && n.cmplt(IVec3::splat(16)).all() { ch.occ.is_full(idx(n)) } else { grid.is_full(c + *dir) };
        if covered {
            continue;
        }
        // 这个面所在的平面（沿轴 d/2，坐标 v 或 v+1）上的 4 个角。
        let axis = d / 2;
        let off = if d % 2 == 0 { 1 } else { 0 };
        let (u, w) = match axis {
            0 => (IVec3::Y, IVec3::Z),
            1 => (IVec3::X, IVec3::Z),
            _ => (IVec3::X, IVec3::Y),
        };
        let mut base = v;
        base[axis] += off;
        for (a, bb) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            verts.put(base + u * a + w * bb, block, d);
        }
    }
}

#[inline]
pub(crate) fn mix(a: BlockId, b: BlockId) -> (f64, f64) {
    let (pa, pb) = (props::of(a), props::of(b));
    (BASE_FRICTION * pa.friction as f64 * pb.friction as f64, pa.restitution.max(pb.restitution) as f64)
}

/// 船的格子查询游标：记住上一次查到的区段。
pub(crate) struct GridCursor<'a> {
    pub grid: &'a Grid,
    pub last: Cell<Option<(IVec3, &'a Chunk)>>,
    pub last_near: Cell<Option<(IVec3, Option<&'a [[u64; 64]; 3]>)>>,
}

impl<'a> GridCursor<'a> {
    pub fn new(grid: &'a Grid) -> Self {
        Self { grid, last: Cell::new(None), last_near: Cell::new(None) }
    }
}

impl<'a> GridCursor<'a> {
    #[inline]
    pub fn chunk(&self, s: IVec3) -> Option<&'a Chunk> {
        if let Some((k, c)) = self.last.get()
            && k == s
        {
            return Some(c);
        }
        let c = self.grid.chunks.get(&s)?;
        self.last.set(Some((s, c)));
        Some(c)
    }

    /// 格子 c 周围 ±r 格（r = 1、2、4）有没有碰撞格子（查膨胀位图，要先 `Grid::refresh_near`）。
    #[inline]
    pub fn near(&self, c: IVec3, r: u32) -> bool {
        let s = c >> 4i32;
        let bits = match self.last_near.get() {
            Some((k, b)) if k == s => b,
            _ => {
                let b = self.grid.near.get(&s).map(|b| &**b);
                self.last_near.set(Some((s, b)));
                b
            }
        };
        let Some(b) = bits else { return false };
        let w = &b[match r {
            1 => 0,
            2 => 1,
            _ => 2,
        }];
        let i = idx(c & 15);
        w[i >> 6] >> (i & 63) & 1 != 0
    }
}

impl Voxels for GridCursor<'_> {
    #[inline]
    fn cell(&self, c: IVec3) -> (Shape, BlockId) {
        match self.chunk(c >> 4) {
            Some(ch) => {
                let i = idx(c & 15);
                if ch.occ.collides(i) {
                    let b = ch.blocks[i];
                    (shape::of(b), b)
                } else {
                    (Shape::None, AIR)
                }
            }
            None => (Shape::None, AIR),
        }
    }

    #[inline]
    fn is_full(&self, c: IVec3) -> bool {
        self.chunk(c >> 4).is_some_and(|ch| ch.occ.is_full(idx(c & 15)))
    }
}

/// 船上局部点附近（±margin）有没有船的方块（按 4³ 小块粗查）。
#[inline]
pub(crate) fn grid_near(g: &GridCursor, p: DVec3, margin: f64) -> bool {
    grid_any(g, (p - margin).floor().as_ivec3(), (p + margin).floor().as_ivec3())
}

/// 船上这片格子范围（含）里有没有方块（按 4³ 小块粗查）。
#[inline]
pub(crate) fn grid_any(g: &GridCursor, lo: IVec3, hi: IVec3) -> bool {
    let (lo, hi) = (lo >> 2i32, hi >> 2i32);
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                let b = IVec3::new(x, y, z);
                if let Some(ch) = g.chunk(b >> 2i32) {
                    let l = b & 3;
                    if ch.occ.bricks >> ((l.y << 4) | (l.z << 2) | l.x) & 1 != 0 {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// 船上一个边长 size（1、2、4）的立方块（局部最小角 lo）附近 margin 以内可能有地形吗。
/// 中心到角 = size·√3/2；加上余量不超过 1、2、4 格时查一位对应的膨胀位图（中心所在格子周围 ±r 格覆盖了中心 ±r 的范围），
/// 都超过时按世界包围盒粗查。
#[inline]
fn near_box(cur: &Cursor, origin: DVec3, rot: DMat3, lo: DVec3, size: f64, margin: f64) -> bool {
    let reach = size * 0.8661 + margin;
    if reach <= 4.0 {
        let r = if reach <= 1.0 { 1 } else if reach <= 2.0 { 2 } else { 4 };
        cur.near((origin + rot * (lo + size * 0.5)).floor().as_ivec3(), r)
    } else {
        let (wlo, whi) = world_cells(origin, rot, lo, lo + size, margin);
        cur.any_in(wlo, whi)
    }
}

/// 允许的推出方向表：采样点在自己那边的哪几个面上（掩码 m，采样点所在物体的坐标系）→
/// 被查的那边可以往哪几个方向推它（被查那边的坐标系）。r 把采样点那边的方向转到被查那边。
/// 被查那边的面法线 · 采样点那边的面法线 < -0.3（两个面互相对着）才允许。
pub(crate) fn facing_table(r: DMat3) -> [u8; 64] {
    let dirs: [DVec3; 6] = std::array::from_fn(|d| r * DIRS[d].as_dvec3());
    std::array::from_fn(|m| {
        if m == 0 {
            return 0x3F;
        }
        let mut ok = 0u8;
        for (t, td) in DIRS.iter().enumerate() {
            if (0..6).any(|sd| m >> sd & 1 != 0 && td.as_dvec3().dot(dirs[sd]) < -0.3) {
                ok |= 1 << t;
            }
        }
        ok
    })
}

/// 附近没有地形时多查这么远：之后物体走出这段距离之前都不用再检测。
pub(crate) const CLEARANCE: f64 = 4.0;

/// 检测一个物体和地形的接触。`margin` = 提前多远开始算接触（预测接触，防止高速穿过去）。
/// 结果写进 out（会先清空），并从 prev 里按编号继承冲量。
/// 返回结果在多远以内是完整的（一般就是 margin；附近根本没有地形时是 margin + CLEARANCE）。
pub fn collide_terrain(h: &Hot, cold: &Cold, cache: &TerrainCache, margin: f64, prev: &[Contact], out: &mut Vec<Contact>) -> f64 {
    out.clear();
    let grid = &cold.grid;
    let rot = DMat3::from_quat(h.rot);
    let inv_rot: DQuat = h.rot.inverse();
    let origin = h.pos - h.rot * cold.com;
    // 整个物体附近都没有地形：直接没有接触（飞在天上的船走这里）。
    let (blo, bhi) = world_cells(origin, rot, grid.min.as_dvec3(), (grid.max + 1).as_dvec3(), margin + CLEARANCE);
    let cur = Cursor { cache, last: Cell::new(None) };
    // 允许的推出方向表（按采样点所在的面查）：
    // 船的角陷进地形：地形只能沿和那几个船面相反的方向推（地形面的法线 · 船面法线 < 0）；
    // 地形的棱陷进船：船的面只能是和那几个地形面相对的（船面法线 · 地形面法线 < 0）。
    let ship_faces_to_terrain = facing_table(rot);
    let terrain_faces_to_ship = facing_table(rot.transpose());
    if !cur.any_in(blo, bhi) {
        return margin + CLEARANCE;
    }
    let mut cands: Vec<Contact> = Vec::new();
    let mut raw = Vec::new();
    let mut probes: Vec<Probe> = Vec::new();
    // 挨着船上近地小块的地形小块（世界小块坐标）。
    let mut tbricks: Vec<IVec3> = Vec::new();

    let push = |cands: &mut Vec<Contact>, key: u64, local: DVec3, world_p: DVec3, sep: f64, normal: DVec3, ship_block: BlockId, terrain_block: BlockId| {
        let (friction, restitution) = mix(ship_block, terrain_block);
        let r = local - cold.com;
        let v = h.velocity_at(world_p);
        cands.push(Contact { key, r, rb: DVec3::ZERO, anchor0: world_p, normal, sep0: sep, friction, restitution, vn0: normal.dot(v), jn: 0.0, jt: [0.0; 2], max_jn: 0.0 });
    };

    for (&s, ch) in &grid.chunks {
        if ch.occ.bricks == 0 {
            continue;
        }
        let lo = (s * 16).as_dvec3();
        let (clo, chi) = world_cells(origin, rot, lo, lo + 16.0, margin);
        if !cur.any_in(clo, chi) {
            continue;
        }
        let mut bits = ch.occ.bricks;
        while bits != 0 {
            let b = bits.trailing_zeros();
            bits &= bits - 1;
            let bl = IVec3::new((b & 3) as i32 * 4, (b >> 4) as i32 * 4, (b >> 2 & 3) as i32 * 4);
            let blo = lo + bl.as_dvec3();
            // 三级筛：4³ 小块 → 2³ 子块 → 单格，每级查一位膨胀位图（中心到角的距离 + 余量不超过膨胀格数时）；
            // 余量太大（高速）时退回按包围盒粗查。
            if !near_box(&cur, origin, rot, blo, 4.0, margin) {
                continue;
            }
            let mut verts = Verts { bits: 0, block: [0; 125], dirs: [0; 125] };
            for sb in 0..8 {
                let so = bl + IVec3::new(sb & 1, sb >> 2, sb >> 1 & 1) * 2;
                let sub = so.as_dvec3() + lo;
                if !near_box(&cur, origin, rot, sub, 2.0, margin) {
                    continue;
                }
                let (wlo, whi) = world_cells(origin, rot, sub, sub + 2.0, margin);
                let (tlo, thi) = (wlo >> 2i32, whi >> 2i32);
                for y in tlo.y..=thi.y {
                    for z in tlo.z..=thi.z {
                        for x in tlo.x..=thi.x {
                            let tb = IVec3::new(x, y, z);
                            if tbricks.last() != Some(&tb) && cur.has_probes(tb) {
                                tbricks.push(tb);
                            }
                        }
                    }
                }
                for k in 0..8 {
                    let l = so + IVec3::new(k & 1, k >> 2, k >> 1 & 1);
                    if !ch.occ.collides(idx(l)) {
                        continue;
                    }
                    if !near_box(&cur, origin, rot, lo + l.as_dvec3(), 1.0, margin) {
                        continue;
                    }
                    ship_cell_probes(grid, s, ch, l, l - bl, &mut verts, &mut raw);
                }
            }
            finish_probes(&mut raw, &mut probes, 0);
            // 顶点表里的点：编号和 finish_probes 一样用 ×2 坐标打包。
            let corner = s * 16 + bl;
            let mut bits = verts.bits;
            while bits != 0 {
                let i = bits.trailing_zeros() as i32;
                bits &= bits - 1;
                let p = corner + IVec3::new(i % 5, i / 25, i / 5 % 5);
                probes.push(Probe { p: p.as_dvec3(), key: crate::voxel::pack(p * 2), block: verts.block[i as usize], dirs: verts.dirs[i as usize] });
            }
            for p in probes.drain(..) {
                let w = origin + rot * p.p;
                // 点周围 ±1 格都没有地形（比如空心船壳朝里那一面的角）：不用细查。
                if margin <= 1.0 && !cur.near(w.floor().as_ivec3(), 1) {
                    continue;
                }
                if let Some(hit) = point_query(&cur, w, margin, ship_faces_to_terrain[p.dirs as usize]) {
                    push(&mut cands, p.key, p.p, w, hit.sep, hit.normal, p.block, hit.block);
                }
            }
        }
    }

    // 地形的凸棱戳进船。
    if !tbricks.is_empty() {
        tbricks.sort_unstable_by_key(|b| crate::voxel::pack(*b));
        tbricks.dedup();
        let gc = GridCursor::new(grid);
        for &tb in &tbricks {
            for tp in cur.brick_probes(tb) {
                let local = inv_rot * (tp.p - origin);
                if !grid_near(&gc, local, margin) {
                    continue;
                }
                if let Some(hit) = point_query(&gc, local, margin, terrain_faces_to_ship[tp.dirs as usize]) {
                    // 接触点取地形的这个尖角（它在船里面或贴着船），把船往远离它的方向推。
                    push(&mut cands, tp.key, local, tp.p, hit.sep, -(h.rot * hit.normal), hit.block, tp.block);
                }
            }
        }
    }

    reduce(&mut cands, out);
    // 暖启动：同一个编号继承上一步的冲量。
    for c in out.iter_mut() {
        if let Some(p) = prev.iter().find(|p| p.key == c.key) {
            c.jn = p.jn;
            c.jt = p.jt;
        }
    }
    margin
}

/// 合并接触点：同一个编号只留最深的；按法线分 6 组，每组先按几何挑 4 个撑开面积的点
/// （最深的、离它最远的、三角形面积最大的、离前三个最远的）；剩下的名额按间距从小到大补（穿得最深的优先），总数最多 MAX_POINTS。
/// 只按面积挑会漏掉弧形船底压在台阶上时真正卡进去的点，所以要补最深的。
pub(crate) fn reduce(cands: &mut Vec<Contact>, out: &mut Vec<Contact>) {
    if cands.is_empty() {
        return;
    }
    cands.sort_unstable_by(|a, b| a.key.cmp(&b.key).then(a.sep0.total_cmp(&b.sep0)));
    cands.dedup_by_key(|c| c.key);
    if cands.len() <= MAX_POINTS {
        out.extend_from_slice(cands);
        return;
    }
    let bucket = |n: DVec3| -> usize {
        let a = n.abs();
        if a.x >= a.y && a.x >= a.z {
            if n.x > 0.0 { 0 } else { 1 }
        } else if a.y >= a.z {
            if n.y > 0.0 { 2 } else { 3 }
        } else if n.z > 0.0 {
            4
        } else {
            5
        }
    };
    let mut picked = vec![false; cands.len()];
    for gi in 0..6 {
        let g: Vec<usize> = (0..cands.len()).filter(|&k| bucket(cands[k].normal) == gi).collect();
        if g.is_empty() {
            continue;
        }
        if g.len() <= 4 {
            for k in g {
                picked[k] = true;
            }
            continue;
        }
        let p = |k: usize| cands[k].anchor0;
        let i0 = *g.iter().min_by(|&&a, &&b| cands[a].sep0.total_cmp(&cands[b].sep0)).unwrap();
        let i1 = *g.iter().max_by(|&&a, &&b| p(a).distance_squared(p(i0)).total_cmp(&p(b).distance_squared(p(i0)))).unwrap();
        let e = p(i1) - p(i0);
        let i2 = *g.iter().max_by(|&&a, &&b| e.cross(p(a) - p(i0)).length_squared().total_cmp(&e.cross(p(b) - p(i0)).length_squared())).unwrap();
        let spread = |k: usize| p(k).distance(p(i0)) + p(k).distance(p(i1)) + p(k).distance(p(i2));
        let i3 = g.iter().copied().filter(|&k| k != i0 && k != i1 && k != i2).max_by(|&a, &b| spread(a).total_cmp(&spread(b))).unwrap();
        for k in [i0, i1, i2, i3] {
            picked[k] = true;
        }
    }
    let mut rest: Vec<usize> = (0..cands.len()).filter(|&k| !picked[k]).collect();
    rest.sort_unstable_by(|&a, &b| cands[a].sep0.total_cmp(&cands[b].sep0));
    let room = MAX_POINTS.saturating_sub(picked.iter().filter(|&&p| p).count());
    for k in rest.into_iter().take(room) {
        picked[k] = true;
    }
    out.extend(cands.iter().zip(&picked).filter(|(_, p)| **p).map(|(c, _)| *c));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{Terrain, TerrainCache};
    use std::sync::Arc;
    use world::section::Section;

    struct Flat(i32);
    impl Terrain for Flat {
        fn section(&self, s: IVec3) -> Option<Arc<Section>> {
            let stone = world::id_of("stone").unwrap();
            let top = self.0;
            Some(Arc::new(Section::from_fn(|i| if s.y * 16 + (i >> 8) as i32 <= top { stone } else { AIR })))
        }
    }

    #[test]
    fn plank_on_floor_gives_bottom_points() {
        let mut w = crate::World::new();
        let planks = world::id_of("oak_planks").unwrap();
        let blocks: Vec<_> = (0..3).flat_map(|x| (0..2).map(move |z| (IVec3::new(x, 0, z), planks))).collect();
        // 地面顶在 y = 64（y ≤ 63 是石头），船底放在 64.05。
        let id = w.add(blocks, DVec3::new(0.0, 64.05, 0.0), DQuat::IDENTITY).unwrap();
        let mut cache = TerrainCache::default();
        let need: Vec<IVec3> = (-1..=1).flat_map(|x| (2..=5).flat_map(move |y| (-1..=1).map(move |z| IVec3::new(x, y, z)))).collect();
        cache.ensure(&Flat(63), &need);
        let i = id.index as usize;
        let mut out = Vec::new();
        collide_terrain(&w.hot[i], w.cold(id).unwrap(), &cache, 0.1, &[], &mut out);
        assert!(!out.is_empty() && out.len() <= MAX_POINTS, "{}", out.len());
        for c in &out {
            assert_eq!(c.normal, DVec3::Y);
            assert!((c.sep0 - 0.05).abs() < 1e-9, "{}", c.sep0);
        }
    }
}
