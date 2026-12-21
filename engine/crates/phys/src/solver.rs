//! 接触求解：软约束 + 子步（Box2D v3 的 soft step 做法，搬到三维刚体）。
//!
//! 一个物体一步：
//! 1. 这一步预计走多远（平移 + 转动扫过的最远距离）；超过 0.4 格就把这一步切成几段（最多 16 段），每段单独检测，防止高速穿过去；
//! 2. 每段：检测接触（带预测余量）→ 没接触就直接积分；有接触就做 4 个子步：
//!    积分速度 → 暖启动 → 带偏置求解（把穿进去的推出来，软的）→ 积分位置 → 不带偏置放松（去掉推出来多给的速度）；
//! 3. 最后做一次弹性（只对撞得够快、真的有冲量的点）。
//!
//! 这一阶段只有物体对地形（地形不动），每个物体自己解自己的，可以按物体并行。

use crate::body::{Cold, Hot, State};
use crate::contact::{Contact, Touch, collide_terrain};
use crate::terrain::TerrainCache;
use crate::world::{finish_step, integrate_position, integrate_velocity};
use glam::{DMat3, DVec3};

pub const SUBSTEPS: usize = 4;
/// 接触的软度：弹簧频率（不超过子步频率的 1/4）和阻尼比。
pub(crate) const CONTACT_HERTZ: f64 = 30.0;
pub(crate) const DAMPING_RATIO: f64 = 10.0;
/// 穿进去时往外推的最大速度（格/秒），推得太快会弹飞。
pub(crate) const MAX_PUSH: f64 = 3.0;
/// 滚动阻力（格，等效力臂）：贴着地时，阻止转动的角冲量最多 = 这个 × 法向冲量之和。
/// 体素船壳在台阶上来回摇几乎不耗能，没有这一项侧躺的船会一直摇（Box2D v3 的 rolling resistance）。
pub(crate) const ROLLING: f64 = 0.3;
/// 撞击速度低于这个不弹（格/秒）。
pub(crate) const RESTITUTION_THRESHOLD: f64 = 1.0;
pub(crate) const RESTITUTION_ITERS: usize = 4;
/// 一段最多走多远（格）。走得比这远就切段，每段重新检测；不到这个距离靠预测余量（余量 = 这一步要走的距离）挡住。
const SEGMENT: f64 = 1.0;
const MAX_SEGMENTS: usize = 16;
/// 检测的基础余量（格）：离地形这么近就开始算接触，再加上这一步要走的距离的两倍。
pub(crate) const BASE_MARGIN: f64 = 0.2;
/// 沿用接触时留的余量（格）：检测之后最多走 余量 − 这个 就要重新检测。
pub(crate) const REUSE_SLACK: f64 = 0.03;

/// 物体上离重心最远的点有多远（包围盒角）。
pub fn radius(cold: &Cold) -> f64 {
    let lo = cold.grid.min.as_dvec3() - cold.com;
    let hi = (cold.grid.max + 1).as_dvec3() - cold.com;
    lo.abs().max(hi.abs()).length()
}

/// 走一步（物体对地形）。touch 是这个物体的接触缓存（暖启动、沿用都靠它）。返回这一步做了几次检测。
pub fn step_body(h: &mut Hot, cold: &Cold, cache: &TerrainCache, gravity: DVec3, dt: f64, touch: &mut Touch) -> u32 {
    if !h.alive || h.state != State::Awake {
        return 0;
    }
    let mut detections = 0;
    let r = radius(cold);
    let g = gravity.length();
    let sweep = |h: &Hot, t: f64| (h.vel.length() + h.ang.length() * r) * t + g * t * t;
    let sw = sweep(h, dt);
    let n = ((sw / SEGMENT).ceil() as usize).clamp(1, MAX_SEGMENTS);
    if n == 1 {
        detections += terrain_touch(h, cold, cache, touch, sw);
        if touch.list.is_empty() {
            integrate_velocity(h, gravity, dt);
            integrate_position(h, dt);
        } else {
            solve(h, &mut touch.list, gravity, dt);
        }
    } else {

        // 快：切成几段，每段重新检测。
        let hs = dt / n as f64;
        let mut prev = std::mem::take(&mut touch.list);
        let mut cur = Vec::new();
        for _ in 0..n {
            collide_terrain(h, cold, cache, 0.1 + sweep(h, hs), &prev, &mut cur);
            detections += 1;
            if cur.is_empty() {
                integrate_velocity(h, gravity, hs);
                integrate_position(h, hs);
            } else {
                solve(h, &mut cur, gravity, hs);
            }
            std::mem::swap(&mut prev, &mut cur);
        }
        touch.list = prev;
        touch.invalidate();
    }
    finish_step(h);
    detections
}

/// 这一步要走 sw 格：接触还能沿用就沿用（只更新撞击速度），否则重新检测。返回检测次数（0 或 1）。
pub(crate) fn terrain_touch(h: &Hot, cold: &Cold, cache: &TerrainCache, touch: &mut Touch, sw: f64) -> u32 {
    let mut n = 0;
    if touch.drift + sw < touch.margin - REUSE_SLACK {
        let rot = DMat3::from_quat(h.rot);
        for c in &mut touch.list {
            c.vn0 = c.normal.dot(h.vel + h.ang.cross(rot * c.r));
        }
    } else {
        let prev = std::mem::take(&mut touch.list);
        touch.drift = 0.0;
        touch.margin = collide_terrain(h, cold, cache, BASE_MARGIN + 2.0 * sw, &prev, &mut touch.list);
        n = 1;
    }
    touch.drift += sw;
    n
}

/// 物体这一步最多走多远（平移 + 转动扫过 + 重力）。
#[inline]
pub(crate) fn sweep(h: &Hot, r: f64, g: f64, t: f64) -> f64 {
    (h.vel.length() + h.ang.length() * r) * t + g * t * t
}

/// 附近没有地形时走一步：只积分。
pub fn step_free(h: &mut Hot, gravity: DVec3, dt: f64, touch: &mut Touch) {
    if !h.alive || h.state != State::Awake {
        return;
    }
    touch.list.clear();
    touch.invalidate();
    integrate_velocity(h, gravity, dt);
    integrate_position(h, dt);
    finish_step(h);
}

struct Row {
    n: DVec3,
    t: [DVec3; 2],
    /// 接触点相对重心（世界方向，这一段开始时的朝向）。
    rw: DVec3,
    nmass: f64,
    tmass: [f64; 2],
}

#[inline]
fn apply(h: &mut Hot, ii: &DMat3, rw: DVec3, p: DVec3) {
    h.vel += p * h.inv_mass;
    h.ang += *ii * rw.cross(p);
}

fn solve(h: &mut Hot, cs: &mut [Contact], gravity: DVec3, hs: f64) {
    let sub = hs / SUBSTEPS as f64;
    let inv_h = 1.0 / sub;
    let ii = h.inv_inertia_world();
    let rot0 = DMat3::from_quat(h.rot);
    let k = |rw: DVec3, d: DVec3| {
        let rn = rw.cross(d);
        let v = h.inv_mass + rn.dot(ii * rn);
        if v > 0.0 { 1.0 / v } else { 0.0 }
    };
    let rows: Vec<Row> = cs
        .iter()
        .map(|c| {
            let rw = rot0 * c.r;
            let (t1, t2) = c.normal.any_orthonormal_pair();
            Row { n: c.normal, t: [t1, t2], rw, nmass: k(rw, c.normal), tmass: [k(rw, t1), k(rw, t2)] }
        })
        .collect();
    // 软约束系数（Box2D b2MakeSoft）。
    let hz = CONTACT_HERTZ.min(0.25 * inv_h);
    let omega = 2.0 * std::f64::consts::PI * hz;
    let a1 = 2.0 * DAMPING_RATIO + sub * omega;
    let a2 = sub * omega * a1;
    let a3 = 1.0 / (1.0 + a2);
    let (bias_rate, mass_scale, impulse_scale) = (omega / a1, a2 * a3, a3);
    for c in cs.iter_mut() {
        c.max_jn = 0.0;
    }

    let inertia_w = rot0 * h.inertia * rot0.transpose();
    let weight = if h.inv_mass > 0.0 { 2.0 * gravity.length() * sub / h.inv_mass } else { 0.0 };
    let pass = |h: &mut Hot, cs: &mut [Contact], roll: &mut DVec3, use_bias: bool| {
        let rot = DMat3::from_quat(h.rot);
        for (c, r) in cs.iter_mut().zip(&rows) {
            // 当前间距 = 检测时的间距 + 接触点沿法线移动的距离。
            let p_now = h.pos + rot * c.r;
            let s = c.sep0 + r.n.dot(p_now - c.anchor0);
            let (bias, ms, is) = if s > 0.0 {
                // 还没碰到：只挡住"这一子步就会撞上"的那部分速度（预测接触）。
                (s * inv_h, 1.0, 0.0)
            } else if use_bias {
                ((bias_rate * s).max(-MAX_PUSH), mass_scale, impulse_scale)
            } else {
                (0.0, 1.0, 0.0)
            };
            let vn = r.n.dot(h.vel + h.ang.cross(r.rw));
            let imp = -r.nmass * ms * (vn + bias) - is * c.jn;
            let new = (c.jn + imp).max(0.0);
            let d = new - c.jn;
            c.jn = new;
            c.max_jn = c.max_jn.max(d);
            apply(h, &ii, r.rw, r.n * d);

            // 摩擦：两个切向一起，按圆截断到 μ·法向冲量。
            let lim = c.friction * c.jn;
            let v = h.vel + h.ang.cross(r.rw);
            let mut jt = [c.jt[0] - r.tmass[0] * r.t[0].dot(v), c.jt[1] - r.tmass[1] * r.t[1].dot(v)];
            let len2 = jt[0] * jt[0] + jt[1] * jt[1];
            if len2 > lim * lim {
                let s = lim / len2.sqrt();
                jt = [jt[0] * s, jt[1] * s];
            }
            let dj = r.t[0] * (jt[0] - c.jt[0]) + r.t[1] * (jt[1] - c.jt[1]);
            c.jt = jt;
            apply(h, &ii, r.rw, dj);
        }
        // 滚动阻力：一个角冲量把角速度往零拉，大小按圆截断。法向冲量按 2 倍自重封顶：只管贴着地的摇晃，不放大撞击。
        let lim = ROLLING * cs.iter().map(|c| c.jn).sum::<f64>().min(weight);
        let mut acc = *roll - inertia_w * h.ang;
        let len = acc.length();
        if len > lim {
            acc *= lim / len;
        }
        h.ang += ii * (acc - *roll);
        *roll = acc;
    };

    for _ in 0..SUBSTEPS {
        integrate_velocity(h, gravity, sub);
        for (c, r) in cs.iter().zip(&rows) {
            apply(h, &ii, r.rw, r.n * c.jn + r.t[0] * c.jt[0] + r.t[1] * c.jt[1]);
        }
        let mut roll = DVec3::ZERO;
        pass(h, cs, &mut roll, true);
        integrate_position(h, sub);
        pass(h, cs, &mut roll, false);
    }

    // 弹性：撞上时速度够快、这一步真的出过力的点。几个点一起撞时逐点解会偏，多迭代几遍。
    if cs.iter().any(|c| c.restitution > 0.0 && c.vn0 < -RESTITUTION_THRESHOLD && c.max_jn > 0.0) {
        for _ in 0..RESTITUTION_ITERS {
            for (c, r) in cs.iter_mut().zip(&rows) {
                if c.restitution == 0.0 || c.vn0 > -RESTITUTION_THRESHOLD || c.max_jn == 0.0 {
                    continue;
                }
                let vn = r.n.dot(h.vel + h.ang.cross(r.rw));
                let imp = -r.nmass * (vn + c.restitution * c.vn0);
                let new = (c.jn + imp).max(0.0);
                let d = new - c.jn;
                c.jn = new;
                apply(h, &ii, r.rw, r.n * d);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::terrain::Terrain;
    use crate::{State, World};
    use glam::{DQuat, DVec3, IVec3};
    use std::sync::Arc;
    use world::section::Section;
    use world::{AIR, BlockId};

    /// y ≤ 63 是石头（地面在 y = 64），pillar 时 (0, 64..68, 0) 再立一根柱子（柱顶 y = 69）。
    struct Ground {
        pillar: bool,
    }
    impl Terrain for Ground {
        fn section(&self, s: IVec3) -> Option<Arc<Section>> {
            let stone = world::id_of("stone").unwrap();
            Some(Arc::new(Section::from_fn(|i| {
                let p = s * 16 + IVec3::new((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32);
                if p.y <= 63 || (self.pillar && p.x == 0 && p.z == 0 && p.y <= 68) { stone } else { AIR }
            })))
        }
    }

    fn plate(n: i32, block: &str) -> Vec<(IVec3, BlockId)> {
        let b = world::id_of(block).unwrap();
        (0..n).flat_map(|x| (0..n).map(move |z| (IVec3::new(x, 0, z), b))).collect()
    }

    fn bottom(w: &World, id: crate::BodyId) -> f64 {
        w.pose(id).unwrap().origin.y
    }

    #[test]
    fn lands_and_sleeps() {
        let mut w = World::new();
        let id = w.add(plate(3, "oak_planks"), DVec3::new(0.0, 67.0, 0.0), DQuat::IDENTITY).unwrap();
        let t = Ground { pillar: false };
        let mut slept = None;
        for s in 0..600 {
            w.step_with(&t);
            if slept.is_none() && w.hot(id).unwrap().state == State::Asleep {
                slept = Some(s);
            }
        }
        let y = bottom(&w, id);
        assert!((y - 64.0).abs() < 0.03, "{y}");
        assert!(slept.is_some_and(|s| s < 300), "{slept:?}");
    }

    #[test]
    fn friction_stops_slide() {
        let mut w = World::new();
        let id = w.add(plate(2, "oak_planks"), DVec3::new(0.0, 64.0, 0.0), DQuat::IDENTITY).unwrap();
        let t = Ground { pillar: false };
        for _ in 0..30 {
            w.step_with(&t);
        }
        let x0 = w.hot(id).unwrap().pos.x;
        w.hot_mut(id).unwrap().vel.x = 6.0;
        for _ in 0..300 {
            w.step_with(&t);
        }
        let d = w.hot(id).unwrap().pos.x - x0;
        let mu = w.contacts(id).first().map_or(0.0, |c| c.friction);
        let expect = 36.0 / (2.0 * mu * 11.0);
        assert!(w.hot(id).unwrap().vel.length() < 0.05);
        assert!((d - expect).abs() < 0.25 * expect, "滑了 {d}，预计 {expect}（μ = {mu}）");
        assert!((bottom(&w, id) - 64.0).abs() < 0.03);
    }

    #[test]
    fn slime_bounces() {
        let mut w = World::new();
        let id = w.add(plate(2, "slime_block"), DVec3::new(0.0, 69.0, 0.0), DQuat::IDENTITY).unwrap();
        let t = Ground { pillar: false };
        let mut landed = false;
        let mut peak: f64 = 0.0;
        for _ in 0..180 {
            w.step_with(&t);
            let y = bottom(&w, id);
            if y < 64.1 {
                landed = true;
            } else if landed {
                peak = peak.max(y - 64.0);
            }
        }
        // 从 5 格高落下，弹性 0.5：大约弹回 5 × 0.25 ≈ 1.2 格。
        assert!(landed && peak > 0.7 && peak < 2.0, "{peak}");
    }

    #[test]
    fn rests_on_pillar_edges() {
        let mut w = World::new();
        // 5×5 板子中心对着 1×1 柱子。
        let id = w.add(plate(5, "oak_planks"), DVec3::new(-2.0, 71.0, -2.0), DQuat::IDENTITY).unwrap();
        let t = Ground { pillar: true };
        for _ in 0..240 {
            w.step_with(&t);
        }
        // 板子中心底下那一点停在柱顶上（板子可以有点歪）。
        let y = w.pose(id).unwrap().to_world(DVec3::new(2.5, 0.0, 2.5)).y;
        assert!((y - 69.0).abs() < 0.05, "{y}");
        assert!(w.hot(id).unwrap().vel.length() < 0.1);
    }

    #[test]
    fn fast_fall_does_not_tunnel() {
        let mut w = World::new();
        let id = w.add(plate(3, "iron_block"), DVec3::new(0.0, 120.0, 0.0), DQuat::from_rotation_z(0.3)).unwrap();
        w.hot_mut(id).unwrap().vel = DVec3::new(0.0, -150.0, 0.0);
        let t = Ground { pillar: false };
        let mut lowest = f64::MAX;
        for _ in 0..600 {
            w.step_with(&t);
            lowest = lowest.min(w.hot(id).unwrap().pos.y);
        }
        // 斜着砸下去会先撬起来翻转（刚体非弹性碰撞本来如此），但不能穿过地面，最后要平躺在地上。
        assert!(lowest > 63.5, "{lowest}");
        let y = w.hot(id).unwrap().pos.y;
        assert!(y > 64.0 && y < 66.0, "{y} {:?}", w.hot(id).unwrap());
    }
}

#[cfg(test)]
mod ship_tests {
    use crate::terrain::Terrain;
    use crate::{State, World};
    use glam::{DQuat, DVec3, IVec3};
    use std::sync::Arc;
    use world::AIR;
    use world::section::Section;

    /// 台阶坡：地面高度 = 63 + floor(slope · x)。
    struct Slope(f64);
    impl Terrain for Slope {
        fn section(&self, s: IVec3) -> Option<Arc<Section>> {
            let stone = world::id_of("stone").unwrap();
            Some(Arc::new(Section::from_fn(|i| {
                let x = s.x * 16 + (i & 15) as i32;
                if s.y * 16 + (i >> 8) as i32 <= 63 + (self.0 * x as f64).floor() as i32 { stone } else { AIR }
            })))
        }
    }

    #[test]
    fn ship_settles_on_stepped_slope() {
        let ship = crate::shipgen::random_ship(3, 3000);
        let lo = ship.iter().fold(IVec3::MAX, |a, (p, _)| a.min(*p));
        for slope in [0.0, 0.2] {
            let mut w = World::new();
            let id = w.add(ship.iter().copied(), DVec3::new(0.0, 72.0 - lo.y as f64, 0.0), DQuat::from_rotation_x(0.1)).unwrap();
            let t = Slope(slope);
            let mut slept = None;
            for s in 0..600 {
                w.step_with(&t);
                if slept.is_none() && w.hot(id).unwrap().state == State::Asleep {
                    slept = Some(s);
                }
            }
            let h = w.hot(id).unwrap();
            let tilt = (h.rot * DVec3::Y).angle_between(DVec3::Y);
            assert!(slept.is_some(), "坡度 {slope}：10 秒没睡下，v = {}", h.vel);
            assert!(tilt < 0.3, "坡度 {slope}：歪了 {tilt}");
            assert!(w.contacts(id).iter().all(|c| c.sep0 > -0.1), "坡度 {slope}：停下时还陷在地里");
        }
    }
}
