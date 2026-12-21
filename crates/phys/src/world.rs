//! 物理世界：所有物体 + 一步怎么算。
//!
//! 一步（P1）：
//! 1. 醒着的物体：线速度 += (重力 + 外力/质量)·dt，阻尼；
//!    角速度用隐式陀螺项积分（Catto 2015 的一步牛顿法），自由翻滚时能量不会越转越大；
//! 2. 位置、朝向按新速度推进（半隐式欧拉），朝向每步归一化；
//! 3. 线速度、角速度连续 1 秒都很小 → 睡下。
//!
//! P2 起一步还要和地形碰撞（`step_with`）：
//! 1. 醒着的物体按世界包围盒（加上这一步可能走的距离）收集要用的地形区段，缺的并行建缓存；
//!    压到没加载的区段上的物体这一步原地不动；
//! 2. 每个物体各自检测、求解（`solver::step_body`），按物体并行。
//!
//! P3 起一步最前面先做船对船：
//! 0. 宽相（`broad`）找出包围盒重叠的物体对（至少一个醒着）→ 窄相（`pair`）检测接触（能沿用就沿用），按对并行；
//!    醒着的物体碰到睡着的物体，把它叫醒；
//! 1. 有接触的物体用并查集连成岛：只有一个物体的照旧走 `step_body`，多个物体的岛走 `island::step_island`，
//!    两类同时跑，岛和岛之间也并行。

use crate::body::{BodyId, Cold, Hot, Pose, State};
use crate::broad::{Aabb, Broad};
use crate::contact::{Contact, Touch, world_cells};
use crate::grid::Grid;
use crate::island::{Island, step_island};
use crate::pair::{PairTouch, collide_bodies, relative_velocity};
use crate::solver::{self, BASE_MARGIN, REUSE_SLACK};
use crate::terrain::{Empty, Terrain, TerrainCache};
use crate::{DT, GRAVITY, UNIVERSAL_DRAG};
use glam::{DMat3, DQuat, DVec3, IVec3};
use rayon::prelude::*;
use std::sync::Arc;
use world::BlockId;
use world::fast::Map;

/// 力提供者看到的东西：这一格是什么、在哪、那一点的速度。
pub struct ForceInput {
    pub block: BlockId,
    /// 局部格子坐标。
    pub cell: IVec3,
    /// 格子中心的世界位置。
    pub pos: DVec3,
    /// 局部 → 世界的旋转。
    pub rot: DQuat,
    /// 格子中心的世界速度。
    pub vel: DVec3,
    /// 这一格是不是干的（不在水里，或者在船舱的干格子里）。
    pub dry: bool,
}

/// 力提供者：按方块注册（推进器、气球、螺旋桨……），返回（世界坐标的力，作用点）。返回 None 或零力就是不出力。
pub type Provider = Arc<dyn Fn(&ForceInput) -> Option<(DVec3, DVec3)> + Send + Sync>;

/// 低于这个速度算"安静"（格/秒、弧度/秒）。
pub const SLEEP_LINEAR: f64 = 0.05;
pub const SLEEP_ANGULAR: f64 = 0.05;
/// 安静多少步睡下（1 秒）。
pub const SLEEP_STEPS: u16 = 60;
/// 醒着的物体多于这个数才并行（带碰撞的一步要几微秒到几十微秒；全睡着时开线程反而慢）。
const PAR_CUTOFF: usize = 64;
/// 物体要用的地形范围出界时一次多扩几格。
const REACH_SLACK: f64 = 4.0;
/// 醒着的物体多久重新登记一次自己用到的地形区段（步）。
const STAMP_EVERY: u64 = 64;

pub struct World {
    pub hot: Vec<Hot>,
    cold: Vec<Option<Box<Cold>>>,
    generation: Vec<u32>,
    free: Vec<u32>,
    /// 每个物体的接触缓存，和 hot 同下标。
    touch: Vec<Touch>,
    pub gravity: DVec3,
    /// 已经走了多少步。
    pub steps: u64,
    /// 地形碰撞缓存。
    pub cache: TerrainCache,
    /// 每个物体要用的地形区段范围（含），醒着的物体才有。范围没变就不用再查缓存缺不缺。
    reach: Vec<Option<(IVec3, IVec3)>>,
    /// 物体压到了没加载的区段（这一步不动，下一步再查）。
    pinned: Vec<bool>,
    /// 物体附近整片都是空的（高空）：这一步不用碰撞检测。
    clear: Vec<bool>,
    /// 空区域表：64³ 格（4×4×4 区段）一块，这块连同外面一圈区段都没有碰撞方块 → true。
    regions: world::fast::Map<IVec3, bool>,
    /// 下一步所有物体都重新查一遍要用的区段（地形缓存被作废过）。
    recheck: bool,
    /// 上一步一共做了几次碰撞检测（其余醒着的物体沿用了接触）。
    pub detections: u32,
    /// 上一步各段耗时（毫秒）：收集要用的地形区段、建/清地形缓存、各物体检测求解、船对船（宽相 + 窄相）、
    /// 水和空气（浮力、阻力、力提供者）。
    pub timings: [f32; 5],
    /// 力提供者，按方块。
    providers: Map<BlockId, Provider>,
    /// 宽相。
    broad: Broad,
    /// 上一步的物体对（按 (a, b) 排好序），接触留着下一步沿用、暖启动。
    pairs: Vec<PairTouch>,
    /// 上一步：物体对个数、有接触的对数、多物体岛个数、岛里物体总数、船对船检测次数、其中没查到接触的次数。
    pub pair_stats: [u32; 6],
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    pub fn new() -> Self {
        Self {
            hot: Vec::new(),
            cold: Vec::new(),
            generation: Vec::new(),
            free: Vec::new(),
            touch: Vec::new(),
            gravity: DVec3::new(0.0, GRAVITY, 0.0),
            steps: 0,
            cache: TerrainCache::default(),
            reach: Vec::new(),
            pinned: Vec::new(),
            clear: Vec::new(),
            regions: Default::default(),
            recheck: false,
            detections: 0,
            timings: [0.0; 5],
            providers: Map::default(),
            broad: Broad::default(),
            pairs: Vec::new(),
            pair_stats: [0; 6],
        }
    }

    /// 物体个数（活着的）。
    pub fn len(&self) -> usize {
        self.hot.len() - self.free.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn ids(&self) -> impl Iterator<Item = BodyId> + '_ {
        self.hot.iter().enumerate().filter(|(_, h)| h.alive).map(|(i, _)| BodyId { index: i as u32, generation: self.generation[i] })
    }

    #[inline]
    fn slot(&self, id: BodyId) -> Option<usize> {
        let i = id.index as usize;
        (i < self.hot.len() && self.hot[i].alive && self.generation[i] == id.generation).then_some(i)
    }

    pub fn exists(&self, id: BodyId) -> bool {
        self.slot(id).is_some()
    }

    pub fn hot(&self, id: BodyId) -> Option<&Hot> {
        self.slot(id).map(|i| &self.hot[i])
    }

    pub fn hot_mut(&mut self, id: BodyId) -> Option<&mut Hot> {
        self.slot(id).map(|i| &mut self.hot[i])
    }

    pub fn cold(&self, id: BodyId) -> Option<&Cold> {
        self.slot(id).and_then(|i| self.cold[i].as_deref())
    }

    /// 物体上一步的接触点。
    pub fn contacts(&self, id: BodyId) -> &[Contact] {
        self.slot(id).map_or(&[], |i| &self.touch[i].list)
    }

    /// 上一步所有物体对的接触（船对船）。
    pub fn pairs(&self) -> &[PairTouch] {
        &self.pairs
    }

    pub fn grid(&self, id: BodyId) -> Option<&Grid> {
        self.slot(id).and_then(|i| self.cold[i].as_deref()).map(|c| &c.grid)
    }

    /// 局部 → 世界的变换。
    pub fn pose(&self, id: BodyId) -> Option<Pose> {
        let i = self.slot(id)?;
        let (h, c) = (&self.hot[i], self.cold[i].as_deref()?);
        Some(Pose { origin: h.pos - h.rot * c.com, rot: h.rot })
    }

    /// 新建一个物体。`origin` 是局部 (0,0,0) 放在世界的哪里。没有任何有质量的方块时返回 None。
    pub fn add(&mut self, blocks: impl IntoIterator<Item = (IVec3, BlockId)>, origin: DVec3, rot: DQuat) -> Option<BodyId> {
        let mut grid = Grid::default();
        for (p, b) in blocks {
            grid.set(p, b);
        }
        let com = grid.mass().center()?;
        let active = self.active_cells(&grid);
        let index = match self.free.pop() {
            Some(i) => i as usize,
            None => {
                self.hot.push(Hot::DEAD);
                self.cold.push(None);
                self.generation.push(0);
                self.touch.push(Touch::default());
                self.reach.push(None);
                self.pinned.push(false);
                self.clear.push(false);
                self.hot.len() - 1
            }
        };
        self.cold[index] = Some(Box::new(Cold { grid, com, hydro: Default::default(), active, blocks_version: 0, dry_version: 0, water_level: f64::NEG_INFINITY }));
        self.hot[index] = Hot { pos: origin + rot * com, rot, state: State::Awake, alive: true, ..Hot::DEAD };
        self.refresh_mass(index);
        Some(BodyId { index: index as u32, generation: self.generation[index] })
    }

    pub fn remove(&mut self, id: BodyId) -> bool {
        let Some(i) = self.slot(id) else { return false };
        self.hot[i] = Hot::DEAD;
        self.cold[i] = None;
        self.touch[i] = Touch::default();
        self.reach[i] = None;
        self.pinned[i] = false;
        self.clear[i] = false;
        self.broad.remove(i as u32);
        self.pairs.retain(|p| p.a != i as u32 && p.b != i as u32);
        self.generation[i] = self.generation[i].wrapping_add(1);
        self.free.push(i as u32);
        true
    }

    /// 改物体上的一格（局部坐标）。重心会跟着变，但方块在世界里的位置不动。
    /// 物体上一个有质量的方块都不剩时，物体被删掉，返回 false。
    pub fn set_block(&mut self, id: BodyId, p: IVec3, block: BlockId) -> bool {
        let Some(i) = self.slot(id) else { return false };
        let cold = self.cold[i].as_mut().unwrap();
        if cold.grid.get(p) == block {
            return true;
        }
        cold.grid.set(p, block);
        cold.hydro.invalidate();
        cold.blocks_version = cold.blocks_version.wrapping_add(1);
        cold.active.retain(|&(c, _)| c != p);
        if self.providers.contains_key(&block) {
            cold.active.push((p, block));
        }
        if cold.grid.solid == 0 {
            self.remove(id);
            return false;
        }
        self.refresh_mass(i);
        self.touch[i].invalidate();
        for p in &mut self.pairs {
            if p.a == i as u32 || p.b == i as u32 {
                p.invalidate();
            }
        }
        self.wake_slot(i);
        true
    }

    /// 方块变了以后：重算重心、惯性张量；平移位置，让方块在世界里不动。
    fn refresh_mass(&mut self, i: usize) {
        let cold = self.cold[i].as_mut().unwrap();
        let sums = cold.grid.mass();
        let Some(com) = sums.center() else { return };
        let h = &mut self.hot[i];
        h.pos += h.rot * (com - cold.com);
        cold.com = com;
        h.inv_mass = 1.0 / sums.m;
        h.inertia = sums.inertia();
        h.inv_inertia = safe_inverse(h.inertia);
    }

    pub fn wake(&mut self, id: BodyId) {
        if let Some(i) = self.slot(id) {
            self.wake_slot(i);
        }
    }

    fn wake_slot(&mut self, i: usize) {
        let h = &mut self.hot[i];
        if h.state == State::Asleep {
            h.state = State::Awake;
        }
        h.quiet = 0;
    }

    /// 冻住 / 解冻（第十一节：没人看得到就冻住）。
    pub fn set_frozen(&mut self, id: BodyId, frozen: bool) {
        if let Some(i) = self.slot(id) {
            let h = &mut self.hot[i];
            h.state = if frozen { State::Frozen } else { State::Awake };
            h.quiet = 0;
        }
    }

    /// 在世界点 at 施加一个力（这一步有效）。
    pub fn apply_force(&mut self, id: BodyId, force: DVec3, at: DVec3) {
        let Some(i) = self.slot(id) else { return };
        let h = &mut self.hot[i];
        h.force += force;
        h.torque += (at - h.pos).cross(force);
        if h.state == State::Asleep && force.length_squared() > 1e-12 {
            self.wake_slot(i);
        }
    }

    /// 在世界点 at 施加一个冲量（马上改速度）。
    pub fn apply_impulse(&mut self, id: BodyId, impulse: DVec3, at: DVec3) {
        let Some(i) = self.slot(id) else { return };
        let h = &mut self.hot[i];
        h.vel += impulse * h.inv_mass;
        h.ang += h.inv_inertia_world() * (at - h.pos).cross(impulse);
        self.wake_slot(i);
    }

    /// 注册方块 block 的力提供者（替换旧的）。已有的物体重新登记它们身上的这种方块。
    pub fn register_provider(&mut self, block: BlockId, f: Provider) {
        self.providers.insert(block, f);
        for i in 0..self.cold.len() {
            if let Some(c) = self.cold[i].as_deref() {
                let a = self.active_cells(&c.grid);
                self.cold[i].as_mut().unwrap().active = a;
            }
        }
    }

    fn active_cells(&self, grid: &Grid) -> Vec<(IVec3, BlockId)> {
        if self.providers.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (&s, ch) in &grid.chunks {
            if ch.blocks.palette().iter().all(|b| !self.providers.contains_key(b)) {
                continue;
            }
            for i in 0..4096 {
                let b = ch.blocks[i];
                if self.providers.contains_key(&b) {
                    out.push((s * 16 + IVec3::new((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32), b));
                }
            }
        }
        out
    }

    /// 物体的方块，按 16³ 区段（局部区段坐标），给渲染出网格、算光照用。
    pub fn sections(&self, id: BodyId) -> Vec<(IVec3, world::section::Section)> {
        self.cold(id).map_or(Vec::new(), |c| c.grid.chunks.iter().filter(|(_, ch)| ch.blocks.uniform() != Some(world::AIR)).map(|(s, ch)| (*s, ch.blocks.clone())).collect())
    }

    /// 渲染用的干格子表。溢出高度还没算过就先按现在的"上"算一次。
    pub fn dry_mask(&mut self, id: BodyId) -> Option<crate::hydro::DryMask> {
        let i = self.slot(id)?;
        let up = (self.hot[i].rot.inverse() * -self.gravity.normalize_or(DVec3::NEG_Y)).normalize();
        let c = self.cold[i].as_mut()?;
        if !c.hydro.is_built() {
            c.grid.tighten();
            c.hydro.rebuild(&c.grid, up);
        }
        c.hydro.dry_mask(&c.grid)
    }

    /// 世界点 p 是不是在某个物体的干格子里（船舱里的空气，外面的水进不来）。给世界的水渲染、实体游泳用。
    pub fn is_dry(&self, p: DVec3) -> bool {
        for i in 0..self.hot.len() {
            let h = &self.hot[i];
            if !h.alive {
                continue;
            }
            let Some(c) = self.cold[i].as_deref() else { continue };
            if !c.hydro.is_built() {
                continue;
            }
            let origin = h.pos - h.rot * c.com;
            let l = h.rot.inverse() * (p - origin);
            let cell = l.floor().as_ivec3();
            if cell.cmplt(c.grid.min).any() || cell.cmpgt(c.grid.max).any() {
                continue;
            }
            // 外面的水面：这一列的水面换到船的"上"方向。
            let s = self.cache.surface(p.x.floor() as i32, p.z.floor() as i32, p.y.floor() as i32 - 64, p.y.floor() as i32 + 64);
            let level = if s.is_finite() { s - origin.y } else { f64::NEG_INFINITY };
            if c.hydro.dry_cell(cell, level) {
                return true;
            }
        }
        false
    }

    /// 走一步（没有地形）。
    pub fn step(&mut self) {
        self.step_with(&Empty);
    }

    /// 有新的地形加载进来了：扔掉缓存里"没加载"的记录，下一步所有物体重查一遍（压在上面等着的物体就能接着动）。
    pub fn terrain_loaded(&mut self) {
        self.cache.forget_unloaded();
        self.recheck = true;
    }

    /// 地形在区段 s 里变了：作废缓存，叫醒挨着它的物体。
    pub fn terrain_changed(&mut self, s: IVec3) {
        self.cache.invalidate(s);
        self.recheck = true;
        // 空区域表里含这个区段（包括外面那一圈）的块都作废。
        let (lo, hi) = ((s - 1) >> 2i32, (s + 1) >> 2i32);
        self.regions.retain(|r, _| !(r.cmpge(lo).all() && r.cmple(hi).all()));
        for c in &mut self.clear {
            *c = false;
        }
        for i in 0..self.hot.len() {
            if !self.hot[i].alive {
                continue;
            }
            // 睡着的物体没有 reach：按它现在的包围盒算。
            let r = self.reach[i].or_else(|| Some(self.reach_of(i, 0.0)));
            if let Some((lo, hi)) = r
                && s.cmpge(lo - 1).all()
                && s.cmple(hi + 1).all()
            {
                self.touch[i].invalidate();
                self.wake_slot(i);
            }
        }
    }

    /// 物体 i 这一步可能碰到的地形区段范围（含）。
    fn reach_of(&self, i: usize, speed_pad: f64) -> (IVec3, IVec3) {
        let h = &self.hot[i];
        let cold = self.cold[i].as_deref().unwrap();
        let origin = h.pos - h.rot * cold.com;
        let (lo, hi) = world_cells(origin, DMat3::from_quat(h.rot), cold.grid.min.as_dvec3(), (cold.grid.max + 1).as_dvec3(), 1.5 + speed_pad);
        (lo >> 4i32, hi >> 4i32)
    }

    /// 走一步，和地形碰撞。
    pub fn step_with(&mut self, terrain: &dyn Terrain) {
        profile::zone!("phys::step");
        let g = self.gravity;
        let tp = std::time::Instant::now();
        self.wake_providers();
        self.collide_pairs();
        let pair_ms = tp.elapsed().as_secs_f32() * 1e3;
        // 1. 每个醒着的物体要用哪些地形区段；范围变了（或者上次压到没加载的区段）才去查缓存缺不缺。
        //    范围没变的物体每 STAMP_EVERY 步（按下标错开）也重新登记一次"还在用"，清缓存靠这个。
        let t0 = std::time::Instant::now();
        let now = self.steps;
        let mut missing: Vec<IVec3> = Vec::new();
        let mut changed: Vec<usize> = Vec::new();
        let mut awake = 0;
        for i in 0..self.hot.len() {
            let h = &self.hot[i];
            if !h.alive || h.state != State::Awake {
                self.reach[i] = None;
                continue;
            }
            awake += 1;
            let cold = self.cold[i].as_mut().unwrap();
            cold.grid.tighten();
            let pad = (h.vel.length() + h.ang.length() * solver::radius(cold)) * DT + g.length() * DT * DT;
            // 范围带滞回：算出的范围还在旧范围里就不动；出界了一次多扩 REACH_SLACK 格，免得转动的船每步都换范围。
            let tight = self.reach_of(i, pad);
            // 整个范围都在空区域里：不用地形缓存，也不用检测。
            let (rlo, rhi) = (tight.0 >> 2i32, tight.1 >> 2i32);
            let mut clear = true;
            'regions: for x in rlo.x..=rhi.x {
                for y in rlo.y..=rhi.y {
                    for z in rlo.z..=rhi.z {
                        let r = IVec3::new(x, y, z);
                        let empty = match self.regions.get(&r) {
                            Some(&e) => e,
                            None => {
                                let e = region_empty(terrain, r);
                                self.regions.insert(r, e);
                                e
                            }
                        };
                        if !empty {
                            clear = false;
                            break 'regions;
                        }
                    }
                }
            }
            self.clear[i] = clear;
            if clear {
                self.reach[i] = None;
                self.pinned[i] = false;
                continue;
            }
            let inside = self.reach[i].is_some_and(|(lo, hi)| tight.0.cmpge(lo).all() && tight.1.cmple(hi).all());
            // 压在没加载地形上的物体不动，不每步重取：等 terrain_loaded 再查。
            let moved = !inside || self.recheck;
            if !moved && (now + i as u64) % STAMP_EVERY != 0 {
                continue;
            }
            let r = if inside { self.reach[i].unwrap() } else { self.reach_of(i, pad + REACH_SLACK) };
            self.reach[i] = Some(r);
            if moved {
                changed.push(i);
            }
            for x in r.0.x..=r.1.x {
                for y in r.0.y..=r.1.y {
                    for z in r.0.z..=r.1.z {
                        let s = IVec3::new(x, y, z);
                        self.cache.stamp(s, now);
                        if moved && self.cache.missing(s) {
                            missing.push(s);
                        }
                    }
                }
            }
        }
        self.recheck = false;
        let t1 = std::time::Instant::now();
        if !missing.is_empty() {
            profile::zone!("phys::terrain_cache");
            missing.sort_unstable_by_key(|s| (s.x, s.y, s.z));
            missing.dedup();
            self.cache.ensure(terrain, &missing);
        }
        for &i in &changed {
            let (lo, hi) = self.reach[i].unwrap();
            let mut p = false;
            'scan: for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        if matches!(self.cache.get(IVec3::new(x, y, z)), Some(None)) {
                            p = true;
                            break 'scan;
                        }
                    }
                }
            }
            self.pinned[i] = p;
        }
        // 清掉很久没人用的区段（醒着的物体至少每 STAMP_EVERY 步登记一次，所以不会清掉还在用的）。
        self.cache.evict(now, 4 * STAMP_EVERY);
        // 水和空气：浮力、水阻力、空气阻力、力提供者，加到 force / torque 上，下面积分时一起用。
        let th = std::time::Instant::now();
        self.fluid_forces(awake);
        let hydro_ms = th.elapsed().as_secs_f32() * 1e3;
        // 2. 各自检测、求解：单个物体走 step_body，多物体岛走 step_island，两类同时跑。
        let t2 = std::time::Instant::now();
        let (island_of, mut islands, taken) = build_islands(&mut self.pairs, &mut self.touch, &self.hot, &self.cold, &self.clear, &self.pinned, &mut self.pair_stats);
        let cache = &self.cache;
        let one = |((h, c), (t, (p, (clear, isl)))): ((&mut Hot, &Option<Box<Cold>>), (&mut Touch, (&bool, (&bool, &u32))))| -> u32 {
            if *isl != u32::MAX || *p {
                0
            } else if *clear {
                solver::step_free(h, g, DT, t);
                0
            } else {
                solver::step_body(h, c.as_deref().unwrap(), cache, g, DT, t)
            }
        };
        let (hot, cold, touch, pinned, clear) = (&mut self.hot, &self.cold, &mut self.touch, &self.pinned, &self.clear);
        let mut singles = || -> u32 {
            if awake >= PAR_CUTOFF {
                hot.par_iter_mut()
                    .zip(cold.par_iter())
                    .zip(touch.par_iter_mut().zip(pinned.par_iter().zip(clear.par_iter().zip(island_of.par_iter()))))
                    .with_min_len(8)
                    .map(one)
                    .sum()
            } else {
                hot.iter_mut().zip(cold.iter()).zip(touch.iter_mut().zip(pinned.iter().zip(clear.iter().zip(island_of.iter())))).map(one).sum()
            }
        };
        let groups = |islands: &mut Vec<Island>| -> u32 {
            if islands.len() > 1 {
                islands.par_iter_mut().map(|isl| step_island(isl, cache, g, DT)).sum()
            } else {
                islands.iter_mut().map(|isl| step_island(isl, cache, g, DT)).sum()
            }
        };
        let (a, b) = if islands.is_empty() { (singles(), 0) } else { rayon::join(singles, || groups(&mut islands)) };
        self.detections = a + b;
        // 岛的结果写回。
        let mut back: Vec<PairTouch> = Vec::with_capacity(taken);
        for isl in islands {
            let Island { slots, hot, touch, pairs, .. } = isl;
            for (k, &i) in slots.iter().enumerate() {
                self.hot[i] = hot[k];
            }
            for (k, t) in touch.into_iter().enumerate() {
                self.touch[slots[k]] = t;
            }
            back.extend(pairs.into_iter().map(|(_, _, p)| p));
        }
        if !back.is_empty() {
            // 岛里的物体对取出来时在原位留了空位（a = b = u32::MAX），按 (a, b) 放回去。
            self.pairs.retain(|p| p.a != u32::MAX);
            self.pairs.extend(back);
            self.pairs.sort_unstable_by_key(|p| (p.a, p.b));
        }
        // 空区域表太大了就清掉重来（它只是加速用的，丢了会按需重建）。
        if self.regions.len() > 1 << 16 {
            self.regions.clear();
        }
        let t3 = std::time::Instant::now();
        self.timings = [(t1 - t0).as_secs_f32() * 1e3, (t2 - t1).as_secs_f32() * 1e3 - hydro_ms, (t3 - t2).as_secs_f32() * 1e3, pair_ms, hydro_ms];
        self.steps += 1;
    }

    /// 有力提供者的睡着的物体：提供者出力就叫醒（在一步最前面做，这一步就按醒着的物体完整地算）。
    fn wake_providers(&mut self) {
        if self.providers.is_empty() {
            return;
        }
        for i in 0..self.hot.len() {
            let h = &self.hot[i];
            if !h.alive || h.state != State::Asleep {
                continue;
            }
            let Some(c) = self.cold[i].as_deref() else { continue };
            if c.active.is_empty() {
                continue;
            }
            let (h, c) = (&mut self.hot[i], self.cold[i].as_deref_mut().unwrap());
            if provider_forces(h, c, &self.cache, &self.providers, false) {
                self.wake_slot(i);
            }
        }
    }

    /// 醒着的物体：浮力、水阻力、空气阻力、力提供者的力。
    fn fluid_forces(&mut self, awake: usize) {
        profile::zone!("phys::hydro");
        let g = self.gravity;
        let (cache, providers, pinned, clear) = (&self.cache, &self.providers, &self.pinned, &self.clear);
        let one = |((h, c), (p, cl)): ((&mut Hot, &mut Option<Box<Cold>>), (&bool, &bool))| {
            if !h.alive || h.state == State::Frozen || *p {
                return;
            }
            let Some(cold) = c.as_deref_mut() else { return };
            let rot = DMat3::from_quat(h.rot);
            let origin = h.pos - h.rot * cold.com;
            if h.state != State::Awake {
                return;
            }
            {
                let near = !*cl && {
                    let (lo, hi) = world_cells(origin, rot, cold.grid.min.as_dvec3(), (cold.grid.max + 1).as_dvec3(), 1.0);
                    cache.water_in(lo, hi)
                };
                crate::hydro::step_forces(h, cold, cache, g, DT, near);
            }
            provider_forces(h, cold, cache, providers, true);
        };
        if awake >= PAR_CUTOFF {
            self.hot.par_iter_mut().zip(self.cold.par_iter_mut()).zip(pinned.par_iter().zip(clear.par_iter())).with_min_len(8).for_each(one);
        } else {
            self.hot.iter_mut().zip(self.cold.iter_mut()).zip(pinned.iter().zip(clear.iter())).for_each(one);
        }
    }

    /// 宽相 + 窄相：找出物体对、检测接触（能沿用就沿用），叫醒被碰到的睡着的物体。
    fn collide_pairs(&mut self) {
        profile::zone!("phys::pairs");
        let gl = self.gravity.length();
        // 醒着的物体更新包围盒（按这一步要走的距离和检测余量扩开）。
        let mut awake = Vec::new();
        for i in 0..self.hot.len() {
            let h = &self.hot[i];
            if !h.alive || h.state != State::Awake {
                continue;
            }
            let cold = self.cold[i].as_mut().unwrap();
            cold.grid.tighten();
            let sw = solver::sweep(h, solver::radius(cold), gl, DT);
            let origin = h.pos - h.rot * cold.com;
            let b = aabb(origin, DMat3::from_quat(h.rot), cold.grid.min.as_dvec3(), (cold.grid.max + 1).as_dvec3(), BASE_MARGIN + 2.0 * sw);
            self.broad.update(i as u32, b);
            awake.push(i as u32);
        }
        // 候选对：至少一个醒着；冻住的不算。
        let hot = &self.hot;
        let broad = &self.broad;
        let pick = |j: u32| hot[j as usize].alive && hot[j as usize].state != State::Frozen;
        let mut cand: Vec<(u32, u32)> = if awake.len() >= PAR_CUTOFF {
            awake
                .par_iter()
                .fold(Vec::new, |mut v, &i| {
                    broad.query(i, pick, &mut v);
                    v
                })
                .reduce(Vec::new, |mut a, mut b| {
                    a.append(&mut b);
                    a
                })
        } else {
            let mut v = Vec::new();
            for &i in &awake {
                broad.query(i, pick, &mut v);
            }
            v
        };
        cand.sort_unstable();
        cand.dedup();
        // 和上一步的对按 (a, b) 归并：还在的接着用（沿用接触、暖启动），新的建空的。
        let old = std::mem::take(&mut self.pairs);
        let mut old = old.into_iter().peekable();
        let mut pairs = Vec::with_capacity(cand.len());
        for (a, b) in cand {
            while old.peek().is_some_and(|p| (p.a, p.b) < (a, b)) {
                old.next();
            }
            match old.peek() {
                Some(p) if (p.a, p.b) == (a, b) => pairs.push(old.next().unwrap()),
                _ => pairs.push(PairTouch::new(a, b)),
            }
        }
        // 窄相要用两边的膨胀位图：改过方块的物体先重算。
        let mut stale: Vec<u32> = pairs.iter().flat_map(|p| [p.a, p.b]).filter(|&i| self.cold[i as usize].as_ref().is_some_and(|c| c.grid.near_stale())).collect();
        stale.sort_unstable();
        stale.dedup();
        if !stale.is_empty() {
            let mut grids: Vec<&mut Grid> = Vec::with_capacity(stale.len());
            let mut want = stale.iter().peekable();
            for (i, c) in self.cold.iter_mut().enumerate() {
                if want.peek() == Some(&&(i as u32)) {
                    want.next();
                    grids.push(&mut c.as_mut().unwrap().grid);
                }
            }
            grids.into_par_iter().for_each(|g| g.refresh_near());
        }
        let hot = &self.hot;
        // 窄相。
        let cold = &self.cold;
        let one = |p: &mut PairTouch| -> (u32, u32) {
            let (ha, hb) = (&hot[p.a as usize], &hot[p.b as usize]);
            let (ca, cb) = (cold[p.a as usize].as_deref().unwrap(), cold[p.b as usize].as_deref().unwrap());
            let sw = ((ha.vel - hb.vel).length() + ha.ang.length() * solver::radius(ca) + hb.ang.length() * solver::radius(cb)) * DT + gl * DT * DT;
            if p.drift + sw < p.margin - REUSE_SLACK {
                let ra = DMat3::from_quat(ha.rot);
                for c in &mut p.list {
                    let w = ha.pos + ra * c.r;
                    c.vn0 = c.normal.dot(relative_velocity(ha, hb, w));
                }
            } else {
                let prev = std::mem::take(&mut p.list);
                p.drift = 0.0;
                p.margin = collide_bodies(ha, ca, hb, cb, BASE_MARGIN + sw, &prev, &mut p.list);
                p.drift += sw;
                return (1, p.list.is_empty() as u32);
            }
            p.drift += sw;
            (0, 0)
        };
        let add = |a: (u32, u32), b: (u32, u32)| (a.0 + b.0, a.1 + b.1);
        let (det, empty) = if pairs.len() >= 4 { pairs.par_iter_mut().with_min_len(1).map(one).reduce(|| (0, 0), add) } else { pairs.iter_mut().map(one).fold((0, 0), add) };
        self.pair_stats[4] = det;
        self.pair_stats[5] = empty;
        // 碰到了睡着的物体：叫醒。
        for p in &pairs {
            if !p.list.is_empty() {
                for i in [p.a, p.b] {
                    if self.hot[i as usize].state == State::Asleep {
                        self.wake_slot(i as usize);
                    }
                }
            }
        }
        self.pairs = pairs;
    }

    /// 各状态的物体个数：(醒, 睡, 冻)。
    pub fn counts(&self) -> (usize, usize, usize) {
        let mut c = (0, 0, 0);
        for h in self.hot.iter().filter(|h| h.alive) {
            match h.state {
                State::Awake => c.0 += 1,
                State::Asleep => c.1 += 1,
                State::Frozen => c.2 += 1,
            }
        }
        c
    }
}

/// 有接触的物体对用并查集连成岛。返回每个物体在哪个岛（不在多物体岛里 = u32::MAX）、各个岛的数据
/// （物体的热数据拷出来，接触缓存、物体对取出来，解完再写回）、取出了几个物体对。
#[allow(clippy::too_many_arguments)]
fn build_islands<'a>(
    pairs: &mut [PairTouch],
    touch: &mut [Touch],
    hot: &[Hot],
    cold: &'a [Option<Box<Cold>>],
    clear: &[bool],
    pinned: &[bool],
    stats: &mut [u32; 6],
) -> (Vec<u32>, Vec<Island<'a>>, usize) {
    let n = hot.len();
    let mut island_of = vec![u32::MAX; n];
    let live = |p: &PairTouch| !p.list.is_empty();
    let n_contact = pairs.iter().filter(|p| live(p)).count();
    stats[..4].copy_from_slice(&[pairs.len() as u32, n_contact as u32, 0, 0]);
    if n_contact == 0 {
        return (island_of, Vec::new(), 0);
    }
    let mut parent: Vec<u32> = (0..n as u32).collect();
    fn find(parent: &mut [u32], mut x: u32) -> u32 {
        while parent[x as usize] != x {
            parent[x as usize] = parent[parent[x as usize] as usize];
            x = parent[x as usize];
        }
        x
    }
    for p in pairs.iter().filter(|p| live(p)) {
        let (ra, rb) = (find(&mut parent, p.a), find(&mut parent, p.b));
        if ra != rb {
            parent[ra.max(rb) as usize] = ra.min(rb);
        }
    }
    // 给每个岛编号；物体在岛里的下标。
    let mut local = vec![0usize; n];
    let mut slots: Vec<Vec<usize>> = Vec::new();
    let mut root_island: world::fast::Map<u32, u32> = Default::default();
    for p in pairs.iter().filter(|p| live(p)) {
        for i in [p.a, p.b] {
            if island_of[i as usize] != u32::MAX {
                continue;
            }
            let r = find(&mut parent, i);
            let k = *root_island.entry(r).or_insert_with(|| {
                slots.push(Vec::new());
                slots.len() as u32 - 1
            });
            island_of[i as usize] = k;
            local[i as usize] = slots[k as usize].len();
            slots[k as usize].push(i as usize);
        }
    }
    let mut groups: Vec<Vec<(usize, usize, PairTouch)>> = (0..slots.len()).map(|_| Vec::new()).collect();
    for p in pairs.iter_mut().filter(|p| !p.list.is_empty()) {
        let k = island_of[p.a as usize] as usize;
        let (la, lb) = (local[p.a as usize], local[p.b as usize]);
        // 原位留一个空位（a = b = u32::MAX），解完再放回来。
        let taken = std::mem::replace(p, PairTouch::new(u32::MAX, u32::MAX));
        groups[k].push((la, lb, taken));
    }
    let mut touches: Vec<Vec<Touch>> = slots.iter().map(|s| s.iter().map(|&i| std::mem::take(&mut touch[i])).collect()).collect();
    stats[2] = slots.len() as u32;
    stats[3] = slots.iter().map(|s| s.len() as u32).sum();
    let islands = slots
        .into_iter()
        .zip(groups)
        .zip(touches.drain(..))
        .map(|((s, pairs), touch)| Island {
            hot: s.iter().map(|&i| hot[i]).collect(),
            cold: s.iter().map(|&i| cold[i].as_deref().unwrap()).collect(),
            touch,
            clear: s.iter().map(|&i| clear[i]).collect(),
            pinned: s.iter().any(|&i| pinned[i]),
            pairs,
            slots: s,
        })
        .collect();
    (island_of, islands, n_contact)
}

/// 一个局部盒子 [lo, hi] 旋转平移后的世界包围盒，再往外扩 pad。
fn aabb(origin: DVec3, rot: DMat3, lo: DVec3, hi: DVec3, pad: f64) -> Aabb {
    let c = origin + rot * ((lo + hi) * 0.5);
    let abs = DMat3::from_cols(rot.x_axis.abs(), rot.y_axis.abs(), rot.z_axis.abs());
    let e = abs * ((hi - lo) * 0.5) + pad;
    Aabb { lo: c - e, hi: c + e }
}

/// 64³ 格的区域 r（区段坐标 r·4 .. r·4+3）连同外面一圈区段，是不是全都已加载、而且没有会碰撞的方块、也没有水。
fn region_empty(terrain: &dyn Terrain, r: IVec3) -> bool {
    let base = r * 4;
    for x in -1..5 {
        for y in -1..5 {
            for z in -1..5 {
                // 有水的不算空（浮力要用地形缓存）。
                let ok = terrain.section(base + IVec3::new(x, y, z)).is_some_and(|sec| sec.uniform().is_some_and(|b| !crate::shape::of(b).collides() && crate::props::water(b) == 0));
                if !ok {
                    return false;
                }
            }
        }
    }
    true
}

/// 惯性张量求逆；退化（比如一排方块绕长轴）时按对角线兜底，避免 NaN。
fn safe_inverse(m: DMat3) -> DMat3 {
    let det = m.determinant();
    if det.abs() > 1e-12 {
        m.inverse()
    } else {
        let d = DVec3::new(m.x_axis.x, m.y_axis.y, m.z_axis.z).max(DVec3::splat(1e-6));
        DMat3::from_diagonal(d.recip())
    }
}

/// 积分速度：重力、外力、阻尼；角速度用隐式陀螺项（ω' = ω0 − J⁻¹·f(ω0)，f(ω) = dt·ω×(Iω) − dt·τ，局部坐标）。
#[inline]
pub(crate) fn integrate_velocity(h: &mut Hot, gravity: DVec3, dt: f64) {
    h.vel += (gravity + h.force * h.inv_mass) * dt;
    h.vel *= 1.0 / (1.0 + UNIVERSAL_DRAG * dt);
    let inv_rot = h.rot.inverse();
    let w0 = inv_rot * h.ang;
    let tau = inv_rot * h.torque;
    let i = h.inertia;
    let iw = i * w0;
    let f = (w0.cross(iw) - tau) * dt;
    let jac = i + (skew(w0) * i - skew(iw)) * dt;
    let w = if jac.determinant().abs() > 1e-12 { w0 - jac.inverse() * f } else { w0 + h.inv_inertia * (tau - w0.cross(iw)) * dt };
    h.ang = (h.rot * w) * (1.0 / (1.0 + UNIVERSAL_DRAG * dt));
}

/// 按速度推进位置、朝向（朝向每次归一化）。
#[inline]
pub(crate) fn integrate_position(h: &mut Hot, dt: f64) {
    h.pos += h.vel * dt;
    let spin = DQuat::from_xyzw(h.ang.x, h.ang.y, h.ang.z, 0.0) * h.rot;
    h.rot = DQuat::from_xyzw(h.rot.x + 0.5 * dt * spin.x, h.rot.y + 0.5 * dt * spin.y, h.rot.z + 0.5 * dt * spin.z, h.rot.w + 0.5 * dt * spin.w).normalize();
}

/// 一步走完：清掉外力，判断要不要睡。
#[inline]
pub(crate) fn finish_step(h: &mut Hot) {
    h.force = DVec3::ZERO;
    h.torque = DVec3::ZERO;
    // 只在没有外力持续作用时才可能安静（重力下自由落体永远不会安静）。
    if h.vel.length_squared() < SLEEP_LINEAR * SLEEP_LINEAR && h.ang.length_squared() < SLEEP_ANGULAR * SLEEP_ANGULAR {
        h.quiet = h.quiet.saturating_add(1);
        if h.quiet >= SLEEP_STEPS {
            h.state = State::Asleep;
            h.vel = DVec3::ZERO;
            h.ang = DVec3::ZERO;
        }
    } else {
        h.quiet = 0;
    }
}

#[inline]
fn skew(v: DVec3) -> DMat3 {
    DMat3::from_cols(DVec3::new(0.0, v.z, -v.y), DVec3::new(-v.z, 0.0, v.x), DVec3::new(v.y, -v.x, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planks() -> BlockId {
        world::id_of("oak_planks").unwrap()
    }

    fn rod(n: i32) -> Vec<(IVec3, BlockId)> {
        (0..n).map(|x| (IVec3::new(x, 0, 0), planks())).collect()
    }

    #[test]
    fn free_fall() {
        let mut w = World::new();
        let id = w.add(rod(3), DVec3::new(0.0, 100.0, 0.0), DQuat::IDENTITY).unwrap();
        let y0 = w.hot(id).unwrap().pos.y;
        for _ in 0..60 {
            w.step();
        }
        // 1 秒后：v ≈ −11（阻尼让它略小）；半隐式欧拉的位移 = ½gt² + ½g·dt·t ≈ −5.59，阻尼再少一点。
        let h = w.hot(id).unwrap();
        assert!(h.vel.y < -10.0 && h.vel.y > -11.0, "{}", h.vel.y);
        let dy = h.pos.y - y0;
        assert!(dy < -5.3 && dy > -5.6, "{dy}");
    }

    #[test]
    fn set_block_keeps_world_position() {
        let mut w = World::new();
        w.gravity = DVec3::ZERO;
        let rot = DQuat::from_rotation_y(0.7) * DQuat::from_rotation_x(0.3);
        let id = w.add(rod(4), DVec3::new(10.0, 20.0, 30.0), rot).unwrap();
        let before = w.pose(id).unwrap();
        w.set_block(id, IVec3::new(0, 5, 0), world::id_of("iron_block").unwrap());
        let after = w.pose(id).unwrap();
        let p = DVec3::new(2.5, 0.5, 0.5);
        assert!((before.to_world(p) - after.to_world(p)).length() < 1e-9);
        // 重心移向铁块那边。
        assert!(w.hot(id).unwrap().pos.distance(before.to_world(DVec3::new(2.0, 0.5, 0.5))) > 0.5);
    }

    #[test]
    fn spin_conserves_angular_momentum() {
        // 不对称物体自由翻滚：没有外力时角动量守恒，能量不增加。
        // 隐式陀螺项有一点耗散（只会变小、不会发散），60 Hz 下 10 秒约少 8%；P2 加子步后会更小。
        let mut w = World::new();
        w.gravity = DVec3::ZERO;
        let mut blocks = rod(6);
        blocks.push((IVec3::new(0, 2, 1), planks()));
        blocks.push((IVec3::new(3, -1, 0), planks()));
        let id = w.add(blocks, DVec3::ZERO, DQuat::IDENTITY).unwrap();
        w.hot_mut(id).unwrap().ang = DVec3::new(0.3, 4.0, 0.2);
        let momentum = |h: &Hot| {
            let r = DMat3::from_quat(h.rot);
            (r * h.inertia * r.transpose()) * h.ang
        };
        let energy = |h: &Hot| {
            let r = DMat3::from_quat(h.rot);
            0.5 * h.ang.dot((r * h.inertia * r.transpose()) * h.ang)
        };
        let (l0, e0) = (momentum(w.hot(id).unwrap()), energy(w.hot(id).unwrap()));
        for _ in 0..600 {
            w.step();
        }
        let h = w.hot(id).unwrap();
        // 阻尼每秒 0.09：10 秒后剩 (1/(1+0.09/60))^600 ≈ 0.407。
        let decay = (1.0 / (1.0 + UNIVERSAL_DRAG * DT)).powi(600);
        let l1 = momentum(h) / decay;
        assert!((l1 - l0).length() / l0.length() < 0.12, "{l0} → {l1}");
        assert!(energy(h) <= e0 * 1.001);
    }

    #[test]
    fn sleeps_and_wakes() {
        let mut w = World::new();
        w.gravity = DVec3::ZERO;
        let id = w.add(rod(2), DVec3::ZERO, DQuat::IDENTITY).unwrap();
        for _ in 0..61 {
            w.step();
        }
        assert_eq!(w.hot(id).unwrap().state, State::Asleep);
        w.apply_force(id, DVec3::X, DVec3::ZERO);
        assert_eq!(w.hot(id).unwrap().state, State::Awake);
    }

    #[test]
    fn removing_last_block_removes_body() {
        let mut w = World::new();
        let id = w.add(rod(1), DVec3::ZERO, DQuat::IDENTITY).unwrap();
        assert!(!w.set_block(id, IVec3::ZERO, world::AIR));
        assert!(!w.exists(id));
        let id2 = w.add(rod(1), DVec3::ZERO, DQuat::IDENTITY).unwrap();
        assert_eq!(id2.index, id.index);
        assert_ne!(id2.generation, id.generation);
    }
}

/// 物体身上的力提供者：apply = true 时把力加上去。返回有没有提供者出力。
fn provider_forces(h: &mut Hot, cold: &Cold, cache: &TerrainCache, providers: &Map<BlockId, Provider>, apply: bool) -> bool {
    let rot = DMat3::from_quat(h.rot);
    let origin = h.pos - h.rot * cold.com;
    let mut pushed = false;
    let reach = (cold.grid.max - cold.grid.min + 1).as_dvec3().length();
    for &(cell, block) in &cold.active {
        let Some(f) = providers.get(&block) else { continue };
        let pos = origin + rot * (cell.as_dvec3() + 0.5);
        // 往上查到整条船的高度：敞口的船舱要知道真的水面有没有过船舷。
        let s = cache.surface(pos.x.floor() as i32, pos.z.floor() as i32, pos.y.floor() as i32 - 2, (pos.y + 2.0 + reach).floor() as i32);
        let dry = pos.y >= s || (cold.hydro.is_built() && cold.hydro.dry_cell(cell, s - origin.y));
        let input = ForceInput { block, cell, pos, rot: h.rot, vel: h.velocity_at(pos), dry };
        if let Some((force, at)) = f(&input)
            && force.length_squared() > 1e-12
        {
            pushed = true;
            if !apply {
                return true;
            }
            h.force += force;
            h.torque += (at - h.pos).cross(force);
        }
    }
    pushed
}
