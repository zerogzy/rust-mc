//! 岛：互相接触的一群物体（船压船、船靠船）一起解。
//!
//! 和单个物体（`solver::step_body`）同一套软约束 + 4 子步，只是约束有两种：
//! - 物体对地形：另一边不动；
//! - 物体对物体：冲量两边各加一份（等大反向），有效质量把两边都算上。
//!
//! 一个岛只解一段（不切段）：船对船的检测余量已经按两边的相对速度放大，几十格/秒内不会穿过去；
//! 只有单独一个物体（不在任何岛里）才走切段的高速路径。
//!
//! 休眠按整个岛：岛里每个物体都安静够久，整个岛一起睡；有一个在动，谁也不睡（不会出现上面的船睡着、下面的船还在晃）。

use crate::body::{Cold, Hot, State};
use crate::contact::{Contact, Touch};
use crate::pair::PairTouch;
use crate::solver::{self, CONTACT_HERTZ, DAMPING_RATIO, MAX_PUSH, RESTITUTION_ITERS, RESTITUTION_THRESHOLD, ROLLING, SUBSTEPS};
use crate::terrain::TerrainCache;
use crate::world::{SLEEP_ANGULAR, SLEEP_LINEAR, SLEEP_STEPS, integrate_position, integrate_velocity};
use glam::{DMat3, DVec3};

/// 另一边是地形（不动）。
const STATIC: usize = usize::MAX;

/// 一个岛的数据（从世界里拷出来解，解完再写回去，各个岛可以并行）。
pub struct Island<'a> {
    /// 岛里物体在世界里的下标。
    pub slots: Vec<usize>,
    pub hot: Vec<Hot>,
    pub cold: Vec<&'a Cold>,
    pub touch: Vec<Touch>,
    /// 附近没有地形（不用检测地形）。
    pub clear: Vec<bool>,
    /// 物体对物体的接触，a、b 换成了岛内下标。
    pub pairs: Vec<(usize, usize, PairTouch)>,
    /// 有物体压在没加载的区段上：整个岛这一步不动。
    pub pinned: bool,
}

struct Row {
    a: usize,
    b: usize,
    n: DVec3,
    t: [DVec3; 2],
    /// 接触点相对两个重心（世界方向，这一步开始时的朝向）。
    ra: DVec3,
    rb: DVec3,
    nmass: f64,
    tmass: [f64; 2],
}

/// 走一步。返回做了几次地形检测。
pub fn step_island(isl: &mut Island, cache: &TerrainCache, gravity: DVec3, dt: f64) -> u32 {
    if isl.pinned {
        return 0;
    }
    let nb = isl.hot.len();
    let g = gravity.length();
    // 1. 每个物体对地形的接触（能沿用就沿用）。
    // 大岛按物体并行检测（检测比求解贵得多）。
    let one = |((h, cold), (touch, clear)): ((&Hot, &&Cold), (&mut Touch, &bool))| -> u32 {
        if *clear {
            touch.list.clear();
            touch.invalidate();
            return 0;
        }
        let sw = solver::sweep(h, solver::radius(cold), g, dt);
        solver::terrain_touch(h, cold, cache, touch, sw)
    };
    let detections: u32 = if nb >= 8 {
        use rayon::prelude::*;
        isl.hot.par_iter().zip(isl.cold.par_iter()).zip(isl.touch.par_iter_mut().zip(isl.clear.par_iter())).map(one).sum()
    } else {
        isl.hot.iter().zip(isl.cold.iter()).zip(isl.touch.iter_mut().zip(isl.clear.iter())).map(one).sum()
    };

    // 2. 所有接触摊平成一张表。
    let rot0: Vec<DMat3> = isl.hot.iter().map(|h| DMat3::from_quat(h.rot)).collect();
    let ii: Vec<DMat3> = isl.hot.iter().map(|h| h.inv_inertia_world()).collect();
    let inv_m: Vec<f64> = isl.hot.iter().map(|h| h.inv_mass).collect();
    let mut cs: Vec<Contact> = Vec::new();
    let mut rows: Vec<Row> = Vec::new();
    // 每个物体的地形接触在表里的范围；每对物体的接触在表里的范围。
    let mut body_range = Vec::with_capacity(nb);
    let mut pair_range = Vec::with_capacity(isl.pairs.len());
    let k_of = |a: usize, ra: DVec3, b: usize, rb: DVec3, d: DVec3| {
        let rn = ra.cross(d);
        let mut v = inv_m[a] + rn.dot(ii[a] * rn);
        if b != STATIC {
            let rn = rb.cross(d);
            v += inv_m[b] + rn.dot(ii[b] * rn);
        }
        if v > 0.0 { 1.0 / v } else { 0.0 }
    };
    let push_row = |cs: &mut Vec<Contact>, rows: &mut Vec<Row>, c: &Contact, a: usize, b: usize| {
        let ra = rot0[a] * c.r;
        let rb = if b == STATIC { DVec3::ZERO } else { rot0[b] * c.rb };
        let (t1, t2) = c.normal.any_orthonormal_pair();
        rows.push(Row { a, b, n: c.normal, t: [t1, t2], ra, rb, nmass: k_of(a, ra, b, rb, c.normal), tmass: [k_of(a, ra, b, rb, t1), k_of(a, ra, b, rb, t2)] });
        let mut c = *c;
        c.max_jn = 0.0;
        cs.push(c);
    };
    for k in 0..nb {
        let start = cs.len();
        for c in &isl.touch[k].list {
            push_row(&mut cs, &mut rows, c, k, STATIC);
        }
        body_range.push(start..cs.len());
    }
    for (a, b, p) in &isl.pairs {
        let start = cs.len();
        for c in &p.list {
            push_row(&mut cs, &mut rows, c, *a, *b);
        }
        pair_range.push(start..cs.len());
    }

    // 3. 分组：每个物体的地形接触一组（只动这个物体），每对物体的接触一组（动两个物体）。
    //    组染色：同一种颜色里的组互不共享物体，可以并行解（Box2D v3 的图着色）；颜色按顺序一种一种解。
    let sub = dt / SUBSTEPS as f64;
    let inv_h = 1.0 / sub;
    let hz = CONTACT_HERTZ.min(0.25 * inv_h);
    let omega = 2.0 * std::f64::consts::PI * hz;
    let a1 = 2.0 * DAMPING_RATIO + sub * omega;
    let a2 = sub * omega * a1;
    let a3 = 1.0 / (1.0 + a2);
    let soft = Soft { inv_h, bias_rate: omega / a1, mass_scale: a2 * a3, impulse_scale: a3 };
    // 滚动阻力的上限按 2 倍自重封顶（一对物体按轻的那个）。
    let weight: Vec<f64> = inv_m.iter().map(|&im| if im > 0.0 { 2.0 * g * sub / im } else { 0.0 }).collect();
    let mut groups: Vec<Group> = Vec::new();
    for k in 0..nb {
        if !body_range[k].is_empty() {
            let roll_mass = rot0[k] * isl.hot[k].inertia * rot0[k].transpose();
            groups.push(Group { a: k, b: STATIC, rows: body_range[k].clone(), weight: weight[k], roll_mass });
        }
    }
    for (p, (a, b, _)) in isl.pairs.iter().enumerate() {
        if !pair_range[p].is_empty() {
            // 两个物体的相对转动用的有效惯量 (I_a⁻¹ + I_b⁻¹)⁻¹。
            let m = ii[*a] + ii[*b];
            let roll_mass = if m.determinant().abs() > 1e-18 { m.inverse() } else { DMat3::ZERO };
            groups.push(Group { a: *a, b: *b, rows: pair_range[p].clone(), weight: weight[*a].min(weight[*b]), roll_mass });
        }
    }
    let colors = color(&groups, nb);
    let par = nb >= PAR_BODIES;
    let ctx = Ctx { rows: &rows, groups: &groups, inv_m: &inv_m, ii: &ii, soft };
    let mut roll = vec![DVec3::ZERO; groups.len()];

    for _ in 0..SUBSTEPS {
        each_body(&mut isl.hot, par, |h| integrate_velocity(h, gravity, sub));
        roll.fill(DVec3::ZERO);
        run_colors(&colors, par, &mut isl.hot, &mut cs, &mut roll, |g, h, c, r| ctx.warm(g, h, c, r));
        run_colors(&colors, par, &mut isl.hot, &mut cs, &mut roll, |g, h, c, r| ctx.solve(g, h, c, r, true));
        each_body(&mut isl.hot, par, |h| integrate_position(h, sub));
        run_colors(&colors, par, &mut isl.hot, &mut cs, &mut roll, |g, h, c, r| ctx.solve(g, h, c, r, false));
    }
    let hot = &mut isl.hot;
    let apply = |hot: &mut [Hot], r: &Row, p: DVec3| {
        let h = &mut hot[r.a];
        h.vel += p * inv_m[r.a];
        h.ang += ii[r.a] * r.ra.cross(p);
        if r.b != STATIC {
            let h = &mut hot[r.b];
            h.vel -= p * inv_m[r.b];
            h.ang -= ii[r.b] * r.rb.cross(p);
        }
    };
    let rel_v = |hot: &[Hot], r: &Row| {
        let va = hot[r.a].vel + hot[r.a].ang.cross(r.ra);
        if r.b == STATIC { va } else { va - (hot[r.b].vel + hot[r.b].ang.cross(r.rb)) }
    };

    // 4. 弹性。
    let bouncy = |c: &Contact| c.restitution > 0.0 && c.vn0 < -RESTITUTION_THRESHOLD && c.max_jn > 0.0;
    if cs.iter().any(bouncy) {
        for _ in 0..RESTITUTION_ITERS {
            for (c, r) in cs.iter_mut().zip(&rows) {
                if !bouncy(c) {
                    continue;
                }
                let vn = r.n.dot(rel_v(hot, r));
                let imp = -r.nmass * (vn + c.restitution * c.vn0);
                let new = (c.jn + imp).max(0.0);
                let d = new - c.jn;
                c.jn = new;
                apply(hot, r, r.n * d);
            }
        }
    }

    // 5. 冲量写回接触缓存（下一步暖启动）。
    for k in 0..nb {
        let range = body_range[k].clone();
        isl.touch[k].list.copy_from_slice(&cs[range]);
    }
    for (p, (_, _, pt)) in isl.pairs.iter_mut().enumerate() {
        let range = pair_range[p].clone();
        pt.list.copy_from_slice(&cs[range]);
    }

    // 6. 清外力；整个岛都安静够久才一起睡。
    let mut all_quiet = true;
    for h in isl.hot.iter_mut() {
        h.force = DVec3::ZERO;
        h.torque = DVec3::ZERO;
        if h.vel.length_squared() < SLEEP_LINEAR * SLEEP_LINEAR && h.ang.length_squared() < SLEEP_ANGULAR * SLEEP_ANGULAR {
            h.quiet = h.quiet.saturating_add(1);
        } else {
            h.quiet = 0;
        }
        all_quiet &= h.quiet >= SLEEP_STEPS;
    }
    if all_quiet {
        for h in isl.hot.iter_mut() {
            h.state = State::Asleep;
            h.vel = DVec3::ZERO;
            h.ang = DVec3::ZERO;
        }
    }
    detections
}

/// 岛里多于这么多物体才并行（按颜色并行有固定开销）。
const PAR_BODIES: usize = 24;

#[derive(Clone, Copy)]
struct Soft {
    inv_h: f64,
    bias_rate: f64,
    mass_scale: f64,
    impulse_scale: f64,
}

/// 一组接触：一个物体对地形（b = STATIC），或者一对物体。滚动阻力也按组算。
struct Group {
    a: usize,
    b: usize,
    rows: std::ops::Range<usize>,
    /// 滚动阻力的法向冲量上限（2 倍自重，一对物体按轻的）。
    weight: f64,
    /// 滚动阻力的有效惯量：对地形是物体的世界惯性张量；一对物体是 (I_a⁻¹ + I_b⁻¹)⁻¹。
    roll_mass: DMat3,
}

/// 贪心染色：每组取两个物体都还没用过的最小颜色。超过 64 种颜色的组放进最后一个"顺序解"的颜色。
/// 返回 (这种颜色里的组, 能不能并行)。
fn color(groups: &[Group], nb: usize) -> Vec<(Vec<usize>, bool)> {
    let mut used = vec![0u64; nb];
    let mut colors: Vec<(Vec<usize>, bool)> = Vec::new();
    let mut overflow = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        let taken = used[g.a] | if g.b == STATIC { 0 } else { used[g.b] };
        let c = (!taken).trailing_zeros() as usize;
        if c >= 64 {
            overflow.push(gi);
            continue;
        }
        used[g.a] |= 1 << c;
        if g.b != STATIC {
            used[g.b] |= 1 << c;
        }
        if colors.len() <= c {
            colors.resize_with(c + 1, || (Vec::new(), true));
        }
        colors[c].0.push(gi);
    }
    if !overflow.is_empty() {
        colors.push((overflow, false));
    }
    colors
}

/// 并行时共用的裸指针：同一种颜色里的组互不共享物体、接触行、滚动累加，所以同时写不会冲突。
#[derive(Clone, Copy)]
struct Ptr<T>(*mut T);
unsafe impl<T> Send for Ptr<T> {}
unsafe impl<T> Sync for Ptr<T> {}
impl<T> Ptr<T> {
    /// 调用方保证：同一时刻没有别人在用下标 i。
    #[inline]
    #[allow(clippy::mut_from_ref)]
    unsafe fn at(&self, i: usize) -> &mut T {
        unsafe { &mut *self.0.add(i) }
    }
}

/// 每个物体做一件事（大岛并行）。
fn each_body(hot: &mut [Hot], par: bool, f: impl Fn(&mut Hot) + Sync + Send) {
    if par {
        use rayon::prelude::*;
        hot.par_iter_mut().with_min_len(16).for_each(&f);
    } else {
        hot.iter_mut().for_each(f);
    }
}

/// 按颜色一种一种跑，同一种颜色里的组并行。f(组, 物体, 接触, 滚动累加)。
fn run_colors(colors: &[(Vec<usize>, bool)], par: bool, hot: &mut [Hot], cs: &mut [Contact], roll: &mut [DVec3], f: impl Fn(usize, Ptr<Hot>, Ptr<Contact>, Ptr<DVec3>) + Sync) {
    let (h, c, r) = (Ptr(hot.as_mut_ptr()), Ptr(cs.as_mut_ptr()), Ptr(roll.as_mut_ptr()));
    for (list, can_par) in colors {
        if par && *can_par && list.len() >= 8 {
            use rayon::prelude::*;
            list.par_iter().with_min_len(4).for_each(|&g| f(g, h, c, r));
        } else {
            for &g in list {
                f(g, h, c, r);
            }
        }
    }
}

struct Ctx<'a> {
    rows: &'a [Row],
    groups: &'a [Group],
    inv_m: &'a [f64],
    ii: &'a [DMat3],
    soft: Soft,
}

/// 一组两边物体的速度，在局部变量里改完再写回去。
struct Pair2 {
    va: DVec3,
    wa: DVec3,
    vb: DVec3,
    wb: DVec3,
}

impl Ctx<'_> {
    #[inline]
    fn load(&self, g: &Group, hot: Ptr<Hot>) -> Pair2 {
        let ha = unsafe { hot.at(g.a) };
        let (vb, wb) = if g.b == STATIC {
            (DVec3::ZERO, DVec3::ZERO)
        } else {
            let hb = unsafe { hot.at(g.b) };
            (hb.vel, hb.ang)
        };
        Pair2 { va: ha.vel, wa: ha.ang, vb, wb }
    }

    #[inline]
    fn store(&self, g: &Group, hot: Ptr<Hot>, s: &Pair2) {
        let ha = unsafe { hot.at(g.a) };
        ha.vel = s.va;
        ha.ang = s.wa;
        if g.b != STATIC {
            let hb = unsafe { hot.at(g.b) };
            hb.vel = s.vb;
            hb.ang = s.wb;
        }
    }

    #[inline]
    fn apply(&self, g: &Group, s: &mut Pair2, r: &Row, p: DVec3) {
        s.va += p * self.inv_m[g.a];
        s.wa += self.ii[g.a] * r.ra.cross(p);
        if g.b != STATIC {
            s.vb -= p * self.inv_m[g.b];
            s.wb -= self.ii[g.b] * r.rb.cross(p);
        }
    }

    /// 暖启动：把上一次的冲量先加上。
    fn warm(&self, gi: usize, hot: Ptr<Hot>, cs: Ptr<Contact>, _roll: Ptr<DVec3>) {
        let g = &self.groups[gi];
        let mut s = self.load(g, hot);
        for i in g.rows.clone() {
            let (c, r) = (unsafe { cs.at(i) }, &self.rows[i]);
            self.apply(g, &mut s, r, r.n * c.jn + r.t[0] * c.jt[0] + r.t[1] * c.jt[1]);
        }
        self.store(g, hot, &s);
    }

    /// 解一组：每个接触点的法向（软约束）和摩擦，然后滚动阻力。
    fn solve(&self, gi: usize, hot: Ptr<Hot>, cs: Ptr<Contact>, roll: Ptr<DVec3>, use_bias: bool) {
        let g = &self.groups[gi];
        let k = &self.soft;
        let (pa0, ra_m) = {
            let h = unsafe { hot.at(g.a) };
            (h.pos, DMat3::from_quat(h.rot))
        };
        let (pb0, rb_m) = if g.b == STATIC {
            (DVec3::ZERO, DMat3::IDENTITY)
        } else {
            let h = unsafe { hot.at(g.b) };
            (h.pos, DMat3::from_quat(h.rot))
        };
        let mut s = self.load(g, hot);
        let mut total = 0.0;
        for i in g.rows.clone() {
            let (c, r) = (unsafe { cs.at(i) }, &self.rows[i]);
            let pa = pa0 + ra_m * c.r;
            let pb = if g.b == STATIC { c.anchor0 } else { pb0 + rb_m * c.rb };
            let sep = c.sep0 + r.n.dot(pa - pb);
            let (bias, ms, is) = if sep > 0.0 {
                (sep * k.inv_h, 1.0, 0.0)
            } else if use_bias {
                ((k.bias_rate * sep).max(-MAX_PUSH), k.mass_scale, k.impulse_scale)
            } else {
                (0.0, 1.0, 0.0)
            };
            let rel = |s: &Pair2| s.va + s.wa.cross(r.ra) - (s.vb + s.wb.cross(r.rb));
            let vn = r.n.dot(rel(&s));
            let imp = -r.nmass * ms * (vn + bias) - is * c.jn;
            let new = (c.jn + imp).max(0.0);
            let d = new - c.jn;
            c.jn = new;
            c.max_jn = c.max_jn.max(d);
            self.apply(g, &mut s, r, r.n * d);

            let lim = c.friction * c.jn;
            let v = rel(&s);
            let mut jt = [c.jt[0] - r.tmass[0] * r.t[0].dot(v), c.jt[1] - r.tmass[1] * r.t[1].dot(v)];
            let len2 = jt[0] * jt[0] + jt[1] * jt[1];
            if len2 > lim * lim {
                let sc = lim / len2.sqrt();
                jt = [jt[0] * sc, jt[1] * sc];
            }
            let dj = r.t[0] * (jt[0] - c.jt[0]) + r.t[1] * (jt[1] - c.jt[1]);
            c.jt = jt;
            self.apply(g, &mut s, r, dj);
            total += c.jn;
        }
        // 滚动阻力：贴着地形的物体把自己的角速度往零拉；压在一起的两个物体把相对角速度往零拉。
        let acc0 = unsafe { roll.at(gi) };
        let lim = ROLLING * total.min(g.weight);
        let mut acc = *acc0 - g.roll_mass * (s.wa - s.wb);
        let len = acc.length();
        if len > lim {
            acc *= lim / len;
        }
        let d = acc - *acc0;
        s.wa += self.ii[g.a] * d;
        if g.b != STATIC {
            s.wb -= self.ii[g.b] * d;
        }
        *acc0 = acc;
        self.store(g, hot, &s);
    }
}

#[cfg(test)]
mod tests {
    use crate::terrain::Terrain;
    use crate::{BodyId, State, World};
    use glam::{DQuat, DVec3, IVec3};
    use std::sync::Arc;
    use world::section::Section;
    use world::{AIR, BlockId};

    /// y ≤ 63 是石头（地面在 y = 64）。
    struct Ground;
    impl Terrain for Ground {
        fn section(&self, s: IVec3) -> Option<Arc<Section>> {
            let stone = world::id_of("stone").unwrap();
            Some(Arc::new(Section::from_fn(|i| if s.y * 16 + (i >> 8) as i32 <= 63 { stone } else { AIR })))
        }
    }

    fn cuboid(x: i32, y: i32, z: i32, block: &str) -> Vec<(IVec3, BlockId)> {
        let b = world::id_of(block).unwrap();
        (0..x).flat_map(|i| (0..y).flat_map(move |j| (0..z).map(move |k| (IVec3::new(i, j, k), b)))).collect()
    }

    fn bottom(w: &World, id: BodyId) -> f64 {
        w.pose(id).unwrap().origin.y
    }

    fn deepest_pair(w: &World) -> f64 {
        w.pairs().iter().flat_map(|p| p.list.iter()).fold(0.0, |m: f64, c| m.max(-c.sep0))
    }

    #[test]
    fn stack_settles_and_sleeps() {
        let mut w = World::new();
        let base = w.add(cuboid(5, 1, 5, "oak_planks"), DVec3::new(0.0, 64.0, 0.0), DQuat::IDENTITY).unwrap();
        let mid = w.add(cuboid(3, 1, 3, "stone"), DVec3::new(1.0, 66.0, 1.0), DQuat::IDENTITY).unwrap();
        let top = w.add(cuboid(2, 2, 2, "iron_block"), DVec3::new(1.5, 69.0, 1.5), DQuat::from_rotation_y(0.4)).unwrap();
        let mut worst: f64 = 0.0;
        for _ in 0..600 {
            w.step_with(&Ground);
            worst = worst.max(deepest_pair(&w));
        }
        for (id, y) in [(base, 64.0), (mid, 65.0), (top, 66.0)] {
            let b = bottom(&w, id);
            assert!((b - y).abs() < 0.05, "底面 {b}，应该 {y}");
            assert_eq!(w.hot(id).unwrap().state, State::Asleep);
        }
        assert!(worst < 0.3, "船对船最深穿透 {worst}");
    }

    #[test]
    fn head_on_keeps_momentum() {
        let mut w = World::new();
        w.gravity = DVec3::ZERO;
        let a = w.add(cuboid(3, 3, 3, "oak_planks"), DVec3::new(0.0, 100.0, 0.0), DQuat::IDENTITY).unwrap();
        let b = w.add(cuboid(3, 3, 3, "iron_block"), DVec3::new(8.0, 100.0, 0.0), DQuat::IDENTITY).unwrap();
        w.hot_mut(a).unwrap().vel = DVec3::new(6.0, 0.0, 0.0);
        w.hot_mut(b).unwrap().vel = DVec3::new(-6.0, 0.0, 0.0);
        let momentum = |w: &World| {
            let (ha, hb) = (w.hot(a).unwrap(), w.hot(b).unwrap());
            ha.vel / ha.inv_mass + hb.vel / hb.inv_mass
        };
        let p0 = momentum(&w);
        for _ in 0..120 {
            w.step();
        }
        let p1 = momentum(&w);
        // 通用阻尼每秒 0.09：2 秒后剩 (1/(1+0.09/60))^120。
        let decay = (1.0 / (1.0 + crate::UNIVERSAL_DRAG * crate::DT)).powi(120);
        assert!((p1 - p0 * decay).length() < 0.02 * p0.length().max(1.0), "{p0} → {p1}");
        // 没有穿过去：A 还在 B 左边，而且分开了（不粘在一起）。
        let (xa, xb) = (w.pose(a).unwrap().origin.x, w.pose(b).unwrap().origin.x);
        assert!(xb - xa >= 3.0 - 0.05, "{xa} {xb}");
        assert!(w.hot(b).unwrap().vel.x > w.hot(a).unwrap().vel.x - 1e-6);
    }

    #[test]
    fn hit_wakes_sleeper() {
        let mut w = World::new();
        let base = w.add(cuboid(4, 1, 4, "oak_planks"), DVec3::new(0.0, 64.0, 0.0), DQuat::IDENTITY).unwrap();
        for _ in 0..120 {
            w.step_with(&Ground);
        }
        assert_eq!(w.hot(base).unwrap().state, State::Asleep);
        let rock = w.add(cuboid(2, 2, 2, "iron_block"), DVec3::new(1.0, 70.0, 1.0), DQuat::IDENTITY).unwrap();
        let mut woke = false;
        for _ in 0..300 {
            w.step_with(&Ground);
            woke |= w.hot(base).unwrap().state == State::Awake;
        }
        assert!(woke, "被砸到的板子没醒");
        assert!((bottom(&w, rock) - 65.0).abs() < 0.05, "{}", bottom(&w, rock));
        assert_eq!(w.hot(rock).unwrap().state, State::Asleep);
        assert_eq!(w.hot(base).unwrap().state, State::Asleep);
    }

    #[test]
    fn ship_lands_on_ship() {
        let big = crate::shipgen::random_ship(11, 3000);
        let small = crate::shipgen::random_ship(12, 600);
        let lo = |s: &[(IVec3, BlockId)]| s.iter().fold(IVec3::MAX, |a, (p, _)| a.min(*p));
        let mut w = World::new();
        let a = w.add(big.iter().copied(), DVec3::new(0.0, 64.5 - lo(&big).y as f64, 0.0), DQuat::IDENTITY).unwrap();
        // 小船放在大船最高处（桅杆顶）上方 3 格，落下来会砸在桅杆、帆、甲板上。
        let top = big.iter().map(|(p, _)| p.y).max().unwrap() as f64 + 64.5 - lo(&big).y as f64;
        let b = w.add(small.iter().copied(), DVec3::new(0.0, top + 4.0 - lo(&small).y as f64, 0.0), DQuat::from_rotation_y(0.5)).unwrap();
        let mut worst: f64 = 0.0;
        let mut slept = None;
        for s in 0..1800 {
            w.step_with(&Ground);
            let d = deepest_pair(&w);
            worst = worst.max(d);
            if slept.is_none() && w.hot(b).unwrap().state == State::Asleep {
                slept = Some(s);
            }
        }
        // 小船砸在桅杆上，可能停在甲板上，也可能滑到旁边地上；不管停在哪，都不能陷进船或地里。
        for id in [a, b] {
            assert!(w.contacts(id).iter().all(|c| c.sep0 > -0.1), "陷在地里");
        }
        assert!(worst < 0.5, "最深穿透 {worst}");
        assert!(slept.is_some(), "30 秒没睡下：{:?}", w.hot(b).unwrap().vel);
        assert!(w.pairs().iter().all(|p| p.list.iter().all(|c| c.sep0 > -0.1)));
    }
}
