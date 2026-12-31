//! 碰撞：轴对齐包围盒 + 原版 Shapes.collide 的扫掠规则。每个方块的碰撞箱、选中框从 world::blocks 的注册表里查。

use glam::{DVec3, IVec3};
use world::blocks::{Box6, flag, reg};
use world::{AIR, BlockId, LevelHeight};

/// 世界方块查询。没加载的位置当作空气（原版也是这样）。
pub trait Blocks: Sync {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId;
    /// 这一列（区块）是否已加载。
    fn column_loaded(&self, x: i32, z: i32) -> bool;

    /// 世界从哪一层到哪一层。转发别的世界的实现必须一起转发它（vanilla-terrain design.md D3）。
    fn height(&self) -> LevelHeight {
        LevelHeight::TALL
    }

    /// 没加载的列：高过这里一定是空的。None = 不知道。
    fn ceiling(&self, _x: i32, _z: i32) -> Option<i32> {
        None
    }

    /// 能不能进到这个位置：加载好了，或者够高、肯定撞不到东西。
    fn open(&self, p: DVec3) -> bool {
        let (x, z) = (p.x.floor() as i32, p.z.floor() as i32);
        self.column_loaded(x, z) || self.ceiling(x, z).is_some_and(|y| p.y > y as f64)
    }

    /// 不在格子里的碰撞箱（活塞正在推的方块）：把和 region 相交的放进 out。
    fn extra(&self, _region: &Aabb, _out: &mut Vec<Aabb>) {}

    /// 会把人卡住的整格方块（`collidesWithSuffocatingBlock` 看的是碰撞箱，能穿过去的不算）。
    fn solid(&self, x: i32, y: i32, z: i32) -> bool {
        let s = reg().state(self.block(x, y, z));
        s.flag(flag::COLLISION_FULL) && s.flag(flag::SUFFOCATING) && !s.flag(flag::PASSABLE)
    }

    /// 有没有碰撞箱；有就返回最高点（格内高度）。
    fn collision_top(&self, x: i32, y: i32, z: i32) -> Option<f32> {
        solid_boxes(self.block(x, y, z)).iter().map(|b| b[4]).reduce(f32::max)
    }
}

/// 真挡得住身子的碰撞箱：模组去掉了实体碰撞的方块（`Registrar::no_collision_blocks`）算没有。
#[inline]
pub fn solid_boxes(id: BlockId) -> &'static [Box6] {
    if reg().state(id).flag(flag::PASSABLE) { &[] } else { reg().collision(id) }
}

/// 谁在碰（原版 CollisionContext）：脚手架只有站在上面又没潜行时才托得住人。
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    pub bottom: f64,
    pub descending: bool,
}

impl Default for Ctx {
    fn default() -> Self {
        Self { bottom: f64::MAX, descending: false }
    }
}

/// 某个位置上的一个碰撞箱，世界坐标。
#[inline]
fn place(b: &Box6, x: i32, y: i32, z: i32, o: [f32; 3]) -> Aabb {
    let p = DVec3::new(x as f64, y as f64, z as f64);
    let v = |i: usize| DVec3::new((b[i] + o[0]) as f64, (b[i + 1] + o[1]) as f64, (b[i + 2] + o[2]) as f64);
    Aabb { min: p + v(0), max: p + v(3) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: DVec3,
    pub max: DVec3,
}

pub const EPS: f64 = 1.0e-7;

impl Aabb {
    #[inline]
    pub fn new(min: DVec3, max: DVec3) -> Self {
        Self { min: min.min(max), max: min.max(max) }
    }

    /// 以脚底中心为原点、宽 w、高 h 的盒子（原版 EntityDimensions.makeBoundingBox）。
    #[inline]
    pub fn at_feet(pos: DVec3, width: f64, height: f64) -> Self {
        let r = width / 2.0;
        Self { min: DVec3::new(pos.x - r, pos.y, pos.z - r), max: DVec3::new(pos.x + r, pos.y + height, pos.z + r) }
    }

    #[inline]
    pub fn offset(&self, d: DVec3) -> Self {
        Self { min: self.min + d, max: self.max + d }
    }

    /// 原版 AABB.expandTowards：只往移动方向那一侧扩。
    #[inline]
    pub fn expand_towards(&self, d: DVec3) -> Self {
        let mut a = *self;
        for i in 0..3 {
            if d[i] < 0.0 {
                a.min[i] += d[i];
            } else {
                a.max[i] += d[i];
            }
        }
        a
    }

    #[inline]
    pub fn inflate(&self, d: DVec3) -> Self {
        Self { min: self.min - d, max: self.max + d }
    }

    #[inline]
    pub fn deflate(&self, v: f64) -> Self {
        self.inflate(DVec3::splat(-v))
    }

    #[inline]
    pub fn intersects(&self, o: &Aabb) -> bool {
        self.min.x < o.max.x && self.max.x > o.min.x && self.min.y < o.max.y && self.max.y > o.min.y && self.min.z < o.max.z && self.max.z > o.min.z
    }

    /// 底面中心，也就是实体的位置。
    #[inline]
    pub fn feet(&self) -> DVec3 {
        self.center().with_y(self.min.y)
    }

    #[inline]
    pub fn center(&self) -> DVec3 {
        (self.min + self.max) * 0.5
    }

    /// 两个盒子最近处隔多远的平方（`AABB.distanceToSqr(AABB)`），挨着、叠着是 0。
    pub fn distance_squared(&self, o: &Aabb) -> f64 {
        (self.min - o.max).max(o.min - self.max).max(DVec3::ZERO).length_squared()
    }

    /// 线段与盒子是否相交（原版 AABB.intersects(Vec3, Vec3)）。
    pub fn intersects_segment(&self, a: DVec3, b: DVec3) -> bool {
        self.ray(a, b).is_some()
    }

    /// 从 a 到 b 走了几成碰到这个盒子（已经在里面 = 0）。
    pub fn ray(&self, a: DVec3, b: DVec3) -> Option<f64> {
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        let d = b - a;
        for i in 0..3 {
            if d[i].abs() < 1e-12 {
                if a[i] < self.min[i] || a[i] > self.max[i] {
                    return None;
                }
            } else {
                let inv = 1.0 / d[i];
                let (mut ta, mut tb) = ((self.min[i] - a[i]) * inv, (self.max[i] - a[i]) * inv);
                if ta > tb {
                    std::mem::swap(&mut ta, &mut tb);
                }
                t0 = t0.max(ta);
                t1 = t1.min(tb);
                if t0 > t1 {
                    return None;
                }
            }
        }
        Some(t0)
    }
}

/// 收集区域内所有方块的碰撞盒（原版 Level.getBlockCollisions）。往下多看一格：栅栏高一格半。
/// 返回附近的方块带着 `flag::PASSABLE`、`flag::INSIDE` 里的哪些位。
pub fn collect(w: &impl Blocks, region: &Aabb, ctx: Ctx, out: &mut Vec<Aabb>) -> u32 {
    out.clear();
    let mut near = 0;
    let r = reg();
    let x0 = (region.min.x - EPS).floor() as i32 - 1;
    let y0 = (region.min.y - EPS).floor() as i32 - 1;
    let z0 = (region.min.z - EPS).floor() as i32 - 1;
    let x1 = (region.max.x + EPS).floor() as i32 + 1;
    let y1 = (region.max.y + EPS).floor() as i32 + 1;
    let z1 = (region.max.z + EPS).floor() as i32 + 1;
    for y in y0..=y1 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                let id = w.block(x, y, z);
                if id == AIR {
                    continue;
                }
                let mut push = |b: &Box6, o| {
                    let b = place(b, x, y, z, o);
                    if b.intersects(region) {
                        out.push(b);
                    }
                };
                let st = r.state(id);
                near |= st.flags & (flag::PASSABLE | flag::INSIDE);
                if st.flag(flag::PASSABLE) {
                    continue;
                }
                let boxes = r.collision(id);
                if st.flag(flag::COLLISION_FULL) {
                    push(&[0.0, 0.0, 0.0, 1.0, 1.0, 1.0], [0.0; 3]);
                } else if r.block(id).name == "scaffolding" {
                    scaffolding(id, y, ctx).iter().for_each(|b| push(b, [0.0; 3]));
                } else if !boxes.is_empty() {
                    let o = r.shape_offset(id, x, z);
                    boxes.iter().for_each(|b| push(b, o));
                }
            }
        }
    }
    w.extra(region, out);
    near
}

/// ScaffoldingBlock.getCollisionShape。
fn scaffolding(id: BlockId, y: i32, ctx: Ctx) -> &'static [Box6] {
    const A: f32 = 2.0 / 16.0;
    const B: f32 = 14.0 / 16.0;
    static STABLE: [Box6; 5] = [[0.0, B, 0.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, A, 1.0, A], [B, 0.0, 0.0, 1.0, 1.0, A], [0.0, 0.0, B, A, 1.0, 1.0], [B, 0.0, B, 1.0, 1.0, 1.0]];
    static LOW: [Box6; 1] = [[0.0, 0.0, 0.0, 1.0, A, 1.0]];
    let r = reg();
    if ctx.bottom > y as f64 + 1.0 - 1.0e-5 && !ctx.descending {
        &STABLE
    } else if !r.is(id, "distance", "0") && r.is(id, "bottom", "true") && ctx.bottom > y as f64 - 1.0e-5 {
        &LOW
    } else {
        &[]
    }
}

/// 没有任何方块和这个盒子重叠（原版 Level.noCollision）。
pub fn no_collision(w: &impl Blocks, b: &Aabb, ctx: Ctx) -> bool {
    let mut v = Vec::new();
    collect(w, b, ctx, &mut v);
    v.is_empty()
}

/// 身边和脚下一点都是空气，没有东西托着（`ServerGamePacketListenerImpl.noBlocksAround`）。没加载的地方不算空。
pub fn only_air_around(w: &impl Blocks, b: &Aabb) -> bool {
    let lo = (b.min - 0.0625 - DVec3::Y * 0.55).floor().as_ivec3();
    let hi = (b.max + 0.0625).floor().as_ivec3();
    (lo.x..=hi.x).all(|x| {
        (lo.z..=hi.z).all(|z| {
            w.column_loaded(x, z)
                && (lo.y..=hi.y).all(|y| {
                    let id = w.block(x, y, z);
                    id == AIR || matches!(reg().block(id).name, "cave_air" | "void_air")
                })
        })
    })
}

/// 沿一个轴扫掠，返回能走的距离（原版 Shapes.collide / VoxelShape.collideX）。
pub fn collide_axis(axis: usize, moving: &Aabb, boxes: &[Aabb], mut dist: f64) -> f64 {
    let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
    for s in boxes {
        if dist.abs() < EPS {
            return 0.0;
        }
        // 另外两个轴上要真正重叠（原版两边各收 1e-7）。
        if !(s.max[b] > moving.min[b] + EPS && s.min[b] < moving.max[b] - EPS && s.max[c] > moving.min[c] + EPS && s.min[c] < moving.max[c] - EPS) {
            continue;
        }
        if dist > 0.0 {
            let nd = s.min[axis] - moving.max[axis];
            if nd >= -EPS {
                dist = dist.min(nd);
            }
        } else {
            let nd = s.max[axis] - moving.min[axis];
            if nd <= EPS {
                dist = dist.max(nd);
            }
        }
    }
    dist
}

/// 原版 Entity.collideWithShapes：先 Y，再按水平分量大小决定 X/Z 顺序。
pub fn collide_with_shapes(movement: DVec3, bbox: &Aabb, boxes: &[Aabb]) -> DVec3 {
    if boxes.is_empty() {
        return movement;
    }
    let order: [usize; 3] = if movement.x.abs() < movement.z.abs() { [1, 2, 0] } else { [1, 0, 2] };
    let mut resolved = DVec3::ZERO;
    for axis in order {
        let m = movement[axis];
        if m != 0.0 {
            resolved[axis] = collide_axis(axis, &bbox.offset(resolved), boxes, m);
        }
    }
    resolved
}

/// 准星指着的方块（原版 BlockHitResult）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockHit {
    pub pos: glam::IVec3,
    /// 被点中的那一面朝外的法线。
    pub normal: glam::IVec3,
    /// 命中点。
    pub point: DVec3,
    /// 眼睛就在方块形状里面。
    pub inside: bool,
}

/// 视线主方向的反面（Direction.getApproximateNearest(v).getOpposite()）。
fn facing_back(d: DVec3) -> glam::IVec3 {
    let a = d.abs();
    let axis = if a.x >= a.y && a.x >= a.z { 0 } else if a.y >= a.z { 1 } else { 2 };
    let mut n = glam::IVec3::ZERO;
    n[axis] = if d[axis] > 0.0 { -1 } else { 1 };
    n
}

/// 线段打盒子：返回 (比例 0..1, 法线)。终点正好在面上不算打中（`AABB.clipPoint` 的 `s < scaleReference[0]`，开头是 1）。
fn clip_box(b: &Aabb, from: DVec3, d: DVec3) -> Option<(f64, glam::IVec3)> {
    let (mut best, mut normal) = (1.0, None);
    for i in 0..3 {
        if d[i].abs() < 1e-12 {
            continue;
        }
        // 只可能从迎面那一侧进去。
        let face = if d[i] > 0.0 { b.min[i] } else { b.max[i] };
        let t = (face - from[i]) / d[i];
        if t < 0.0 || t >= best {
            continue;
        }
        let p = from + d * t;
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        if p[j] > b.min[j] - EPS && p[j] < b.max[j] + EPS && p[k] > b.min[k] - EPS && p[k] < b.max[k] + EPS {
            let mut n = glam::IVec3::ZERO;
            n[i] = if d[i] > 0.0 { -1 } else { 1 };
            (best, normal) = (t, Some(n));
        }
    }
    normal.map(|n| (best, n))
}

/// 原版 Level.clip + VoxelShape.clip：沿线段一格一格走，每格拿 `shape` 给的盒子（方块的、流体的）求交。
fn clip(w: &impl Blocks, from: DVec3, d: DVec3, shape: impl Fn(IVec3, BlockId) -> [&'static [Box6]; 2]) -> Option<BlockHit> {
    let r = reg();
    let mut cell = from.floor().as_ivec3();
    let step = d.signum().as_ivec3();
    let mut t_max = DVec3::INFINITY;
    let mut t_delta = DVec3::INFINITY;
    for i in 0..3 {
        if d[i].abs() >= 1e-12 {
            let next = if step[i] > 0 { cell[i] + 1 } else { cell[i] } as f64;
            t_max[i] = (next - from[i]) / d[i];
            t_delta[i] = 1.0 / d[i].abs();
        }
    }
    loop {
        let id = w.block(cell.x, cell.y, cell.z);
        let sets = if id == AIR { [&[] as &[Box6]; 2] } else { shape(cell, id) };
        if sets.iter().any(|s| !s.is_empty()) {
            let o = r.shape_offset(id, cell.x, cell.z);
            let probe = from + d * 0.001;
            let mut best: Option<(f64, glam::IVec3)> = None;
            for (b, o) in sets[0].iter().map(|b| (b, o)).chain(sets[1].iter().map(|b| (b, [0.0; 3]))) {
                let b = place(b, cell.x, cell.y, cell.z, o);
                if probe.cmpge(b.min).all() && probe.cmplt(b.max).all() {
                    return Some(BlockHit { pos: cell, normal: facing_back(d), point: probe, inside: true });
                }
                if let Some(h) = clip_box(&b, from, d)
                    && best.is_none_or(|x| h.0 < x.0)
                {
                    best = Some(h);
                }
            }
            if let Some((t, normal)) = best {
                return Some(BlockHit { pos: cell, normal, point: from + d * t, inside: false });
            }
        }
        let axis = if t_max.x < t_max.y { if t_max.x < t_max.z { 0 } else { 2 } } else if t_max.y < t_max.z { 1 } else { 2 };
        if t_max[axis] > 1.0 {
            return None;
        }
        cell[axis] += step[axis];
        t_max[axis] += t_delta[axis];
    }
}

/// 箭这些飞着的打方块（ClipContext.Block.COLLIDER：有碰撞箱的都挡，玻璃也挡），返回命中点。
pub fn raycast_collider(w: &impl Blocks, from: DVec3, to: DVec3) -> Option<DVec3> {
    if (to - from).length_squared() < 1e-18 {
        return None;
    }
    clip(w, from, to - from, |_, id| [solid_boxes(id), &[]]).map(|h| h.point)
}

/// 第三人称相机用的遮挡射线（ClipContext.Block.VISUAL：玻璃不挡），返回命中点。
pub fn raycast(w: &impl Blocks, from: DVec3, to: DVec3) -> Option<DVec3> {
    if (to - from).length_squared() < 1e-18 {
        return None;
    }
    let r = reg();
    clip(w, from, to - from, |_, id| [if r.block(id).is("TransparentBlock") { &[] } else { solid_boxes(id) }, &[]]).map(|h| h.point)
}

/// 子弹、弹丸撞上的方块：看碰撞箱，`skip` 说能穿过去的不算。
pub fn cast(w: &impl Blocks, from: DVec3, to: DVec3, skip: impl Fn(IVec3, BlockId) -> bool) -> Option<BlockHit> {
    if (to - from).length_squared() < 1e-18 {
        return None;
    }
    clip(w, from, to - from, |p, id| [if skip(p, id) { &[] } else { solid_boxes(id) }, &[]])
}

/// 桶、睡莲叶用的：除了方块还看流体（`source` = 只认源头）。
pub fn pick_fluid(w: &impl Blocks, from: DVec3, dir: DVec3, range: f64, source: bool) -> Option<BlockHit> {
    static LEVELS: [[Box6; 1]; 9] = {
        let mut a = [[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]; 9];
        let mut i = 0;
        while i < 8 {
            a[i][0][4] = (i as f32 + 1.0) / 9.0;
            i += 1;
        }
        a
    };
    clip(w, from, dir.normalize_or_zero() * range, |p, id| {
        let f = crate::fluid::fluid_of(id).filter(|f| !source || f.source);
        let top = |f: crate::fluid::Fluid| {
            let same = crate::fluid::fluid_of(w.block(p.x, p.y + 1, p.z)).is_some_and(|a| a.kind == f.kind);
            &LEVELS[if same { 8 } else { f.amount.clamp(1, 8) as usize - 1 }][..]
        };
        [reg().outline(id), f.map_or(&[], top)]
    })
}

/// 原版 Entity.pick → Level.clip（ClipContext.Block.OUTLINE、不看液体）：从眼睛沿视线最多 `range` 格。
pub fn pick_block(w: &impl Blocks, from: DVec3, dir: DVec3, range: f64) -> Option<BlockHit> {
    let dir = dir.normalize_or_zero();
    if dir == DVec3::ZERO {
        return None;
    }
    clip(w, from, dir * range, |_, id| [reg().outline(id), &[]])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一块方块放在原点。
    struct One(BlockId);
    impl Blocks for One {
        fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
            if (x, y, z) == (0, 0, 0) { self.0 } else { AIR }
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }

    #[test]
    fn shapes() {
        let r = reg();
        let slab = One(r.default_of("oak_slab").unwrap());
        // 从上往下看半砖：打在半格高处、法线朝上。
        let h = pick_block(&slab, DVec3::new(0.5, 3.0, 0.5), DVec3::NEG_Y, 5.0).unwrap();
        assert_eq!((h.normal, h.point.y), (glam::IVec3::Y, 0.5));
        // 平着从上半格穿过去。
        assert!(pick_block(&slab, DVec3::new(-2.0, 0.75, 0.5), DVec3::X, 5.0).is_none());
        // 终点正好在面上：没打中；再往里一点就打中了。
        let stone = One(r.default_of("stone").unwrap());
        let above = DVec3::new(0.2, 2.8, 0.3);
        assert!(raycast(&stone, above, DVec3::new(0.5, 1.0, 0.5)).is_none());
        assert!(raycast(&stone, above, DVec3::new(0.5, 0.99, 0.5)).is_some());
        // 栅栏高一格半：站在上面一格也会被挡住。
        let fence = One(r.default_of("oak_fence").unwrap());
        assert!(!no_collision(&fence, &Aabb::at_feet(DVec3::new(0.5, 1.2, 0.5), 0.6, 1.8), Ctx::default()));
        assert!(no_collision(&fence, &Aabb::at_feet(DVec3::new(0.5, 1.5, 0.5), 0.6, 1.8), Ctx::default()));
        // 脚手架：站上面托得住，从里面穿得过。
        let sc = One(r.default_of("scaffolding").unwrap());
        let feet = Aabb::at_feet(DVec3::new(0.5, 0.9, 0.5), 0.6, 1.8);
        assert!(no_collision(&sc, &feet, Ctx { bottom: 0.5, descending: false }));
        assert!(!no_collision(&sc, &feet, Ctx { bottom: 1.0, descending: false }));
    }
}
