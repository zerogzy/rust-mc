//! 船对船的碰撞检测（窄相）。
//!
//! 两个方向各查一遍：A 的表面角点换到 B 的局部坐标查 B 的格子，B 的角点换到 A 的局部坐标查 A 的格子。
//! 体素物体的"角戳进面"两边都查到了，就覆盖了绝大多数碰法（只漏掉两条棱斜着交叉、谁的角都没进去的情况，
//! 船壳有很多角，实际不会卡住）。
//!
//! 只查两个物体重叠的那一块：B 的包围盒换到 A 的坐标里，和 A 的包围盒取交集，只走交集里的 A 的区段和 4³ 小块；
//! 每个小块（再到 2³ 子块）先粗查 B 在那附近有没有方块，没有就整块跳过。
//!
//! 接触点的约定和地形一样：normal 把 A 推离 B；r 是接触点在 A 上的位置，rb 是同一点在 B 上的位置（各自局部坐标、相对重心）。

use crate::body::{Cold, Hot};
use crate::contact::{Contact, GridCursor, Verts, facing_table, grid_any, grid_near, mix, reduce, ship_cell_probes, world_cells};
use crate::voxel::{Probe, finish_probes, idx, point_query};
use glam::{DMat3, DVec3, IVec3};

/// 一对物体的接触缓存（和 `Touch` 一样可以沿用），a < b 是两个物体的下标。
#[derive(Default)]
pub struct PairTouch {
    pub a: u32,
    pub b: u32,
    pub list: Vec<Contact>,
    pub margin: f64,
    pub drift: f64,
}

impl PairTouch {
    pub fn new(a: u32, b: u32) -> Self {
        Self { a, b, ..Default::default() }
    }

    pub fn invalidate(&mut self) {
        self.margin = 0.0;
    }
}

/// 两个物体世界点 w 的相对速度（A − B）。
#[inline]
pub fn relative_velocity(ha: &Hot, hb: &Hot, w: DVec3) -> DVec3 {
    ha.velocity_at(w) - hb.velocity_at(w)
}

/// 没查到接触时，再粗查这么远（格）以内有没有对方的方块；都没有，之后两个物体相对走出这段距离之前都不用再检测。
const CLEARANCE: [f64; 2] = [4.0, 1.0];

/// 检测 A、B 两个物体的接触。结果写进 out（先清空），从 prev 按编号继承冲量。
/// 返回结果在多远以内是完整的（有接触时就是 margin；一个接触都没有时，按粗查能多保证几格）。
pub fn collide_bodies(ha: &Hot, ca: &Cold, hb: &Hot, cb: &Cold, margin: f64, prev: &[Contact], out: &mut Vec<Contact>) -> f64 {
    out.clear();
    let mut cands = Vec::new();
    probe_into(ha, ca, hb, cb, ha, hb, margin, false, &mut cands);
    probe_into(hb, cb, ha, ca, ha, hb, margin, true, &mut cands);
    if cands.is_empty() {
        let small = if ca.grid.solid <= cb.grid.solid { (ha, ca, hb, cb) } else { (hb, cb, ha, ca) };
        for extra in CLEARANCE {
            if !bricks_near(small.0, small.1, small.2, small.3, margin + extra) {
                return margin + extra;
            }
        }
        return margin;
    }
    reduce(&mut cands, out);
    for c in out.iter_mut() {
        if let Some(p) = prev.iter().find(|p| p.key == c.key) {
            c.jn = p.jn;
            c.jt = p.jt;
        }
    }
    margin
}

/// P 的局部坐标 → T 的局部坐标的变换 (r, o)：x_t = r·x_p + o；以及 T 的包围盒落在 P 坐标里的格子范围（和 P 自己的包围盒取交集）。
fn frame(ph: &Hot, pc: &Cold, th: &Hot, tc: &Cold, margin: f64) -> (DMat3, DVec3, IVec3, IVec3) {
    let prot = DMat3::from_quat(ph.rot);
    let trot = DMat3::from_quat(th.rot);
    let porig = ph.pos - ph.rot * pc.com;
    let torig = th.pos - th.rot * tc.com;
    let tinv = trot.transpose();
    let r = tinv * prot;
    let o = tinv * (porig - torig);
    let rt = r.transpose();
    let (lo, hi) = world_cells(-(rt * o), rt, tc.grid.min.as_dvec3(), (tc.grid.max + 1).as_dvec3(), margin);
    (r, o, lo.max(pc.grid.min - 1), hi.min(pc.grid.max + 1))
}

/// 粗查：P 的哪个 4³ 小块 margin 以内有 T 的 4³ 小块吗（按小块，不看格子；结果只会多报不会漏报）。
fn bricks_near(ph: &Hot, pc: &Cold, th: &Hot, tc: &Cold, margin: f64) -> bool {
    let (r, o, lo, hi) = frame(ph, pc, th, tc, margin);
    if lo.cmpgt(hi).any() {
        return false;
    }
    let gc = GridCursor::new(&tc.grid);
    let (slo, shi) = (lo >> 4i32, hi >> 4i32);
    let (blo, bhi) = (lo >> 2i32, hi >> 2i32);
    for (&s, ch) in &pc.grid.chunks {
        if ch.occ.bricks == 0 || s.cmplt(slo).any() || s.cmpgt(shi).any() {
            continue;
        }
        let mut bits = ch.occ.bricks;
        while bits != 0 {
            let b = bits.trailing_zeros();
            bits &= bits - 1;
            let bl = s * 16 + IVec3::new((b & 3) as i32 * 4, (b >> 4) as i32 * 4, (b >> 2 & 3) as i32 * 4);
            let wb = bl >> 2i32;
            if wb.cmplt(blo).any() || wb.cmpgt(bhi).any() {
                continue;
            }
            let (a, c) = world_cells(o, r, bl.as_dvec3(), bl.as_dvec3() + 4.0, margin);
            if grid_any(&gc, a, c) {
                return true;
            }
        }
    }
    false
}

/// 采样物体 P 的角点查目标物体 T 的格子。flip = false 时 P 是 A；true 时 P 是 B（接触点要换成 A 的视角）。
#[allow(clippy::too_many_arguments)]
fn probe_into(ph: &Hot, pc: &Cold, th: &Hot, tc: &Cold, ha: &Hot, hb: &Hot, margin: f64, flip: bool, cands: &mut Vec<Contact>) {
    let (pg, tg) = (&pc.grid, &tc.grid);
    let trot = DMat3::from_quat(th.rot);
    let torig = th.pos - th.rot * tc.com;
    // P 的局部 → T 的局部：x_t = r·x_p + o；只查 T 的包围盒和 P 的包围盒重叠的那一块。
    let (r, o, lo, hi) = frame(ph, pc, th, tc, margin);
    if lo.cmpgt(hi).any() {
        return;
    }
    let table = facing_table(r);
    let gc = GridCursor::new(tg);
    // P 上一个立方块（局部最小角 lo、边长 size）附近 margin 以内 T 有没有碰撞格子：
    // 中心到角 + 余量不超过 1、2、4 格时查一位膨胀位图（中心所在格子周围 ±r 格覆盖了中心 ±r 的范围），否则按包围盒粗查。
    let near = |blo: DVec3, size: f64| {
        let reach = size * 0.8661 + margin;
        if reach <= 4.0 {
            let rr = if reach <= 1.0 { 1 } else if reach <= 2.0 { 2 } else { 4 };
            gc.near((o + r * (blo + size * 0.5)).floor().as_ivec3(), rr)
        } else {
            let (a, b) = world_cells(o, r, blo, blo + size, margin);
            grid_any(&gc, a, b)
        }
    };
    let tag = if flip { 1u64 << 62 } else { 0 };
    let mut raw = Vec::new();
    let mut probes: Vec<Probe> = Vec::new();
    let (slo, shi) = (lo >> 4i32, hi >> 4i32);
    let (blo_all, bhi_all) = (lo >> 2i32, hi >> 2i32);
    for (&s, ch) in &pg.chunks {
        if ch.occ.bricks == 0 || s.cmplt(slo).any() || s.cmpgt(shi).any() {
            continue;
        }
        let base = (s * 16).as_dvec3();
        let mut bits = ch.occ.bricks;
        while bits != 0 {
            let b = bits.trailing_zeros();
            bits &= bits - 1;
            let bl = IVec3::new((b & 3) as i32 * 4, (b >> 4) as i32 * 4, (b >> 2 & 3) as i32 * 4);
            let wb = (s * 16 + bl) >> 2i32;
            if wb.cmplt(blo_all).any() || wb.cmpgt(bhi_all).any() {
                continue;
            }
            if !near(base + bl.as_dvec3(), 4.0) {
                continue;
            }
            let mut verts = Verts { bits: 0, block: [0; 125], dirs: [0; 125] };
            for sb in 0..8 {
                let so = bl + IVec3::new(sb & 1, sb >> 2, sb >> 1 & 1) * 2;
                if !near(base + so.as_dvec3(), 2.0) {
                    continue;
                }
                for k in 0..8 {
                    let l = so + IVec3::new(k & 1, k >> 2, k >> 1 & 1);
                    if ch.occ.collides(idx(l)) && near(base + l.as_dvec3(), 1.0) {
                        ship_cell_probes(pg, s, ch, l, l - bl, &mut verts, &mut raw);
                    }
                }
            }
            finish_probes(&mut raw, &mut probes, tag);
            let corner = s * 16 + bl;
            let mut vb = verts.bits;
            while vb != 0 {
                let i = vb.trailing_zeros() as i32;
                vb &= vb - 1;
                let p = corner + IVec3::new(i % 5, i / 25, i / 5 % 5);
                probes.push(Probe { p: p.as_dvec3(), key: crate::voxel::pack(p * 2) ^ tag, block: verts.block[i as usize], dirs: verts.dirs[i as usize] });
            }
            for p in probes.drain(..) {
                let t = o + r * p.p;
                let close = if margin <= 1.0 { gc.near(t.floor().as_ivec3(), 1) } else { grid_near(&gc, t, margin) };
                if !close {
                    continue;
                }
                let Some(hit) = point_query(&gc, t, margin, table[p.dirs as usize]) else { continue };
                // hit.normal：从 T 指向这个点，把 P 推离 T。
                let n = trot * hit.normal;
                let w = torig + trot * t;
                let (friction, restitution) = mix(p.block, hit.block);
                let (r_a, r_b, normal) = if flip { (t - tc.com, p.p - pc.com, -n) } else { (p.p - pc.com, t - tc.com, n) };
                let vn0 = normal.dot(relative_velocity(ha, hb, w));
                cands.push(Contact { key: p.key, r: r_a, rb: r_b, anchor0: w, normal, sep0: hit.sep, friction, restitution, vn0, jn: 0.0, jt: [0.0; 2], max_jn: 0.0 });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::World;
    use glam::DQuat;

    fn plate(n: i32) -> Vec<(IVec3, world::BlockId)> {
        let b = world::id_of("oak_planks").unwrap();
        (0..n).flat_map(|x| (0..n).map(move |z| (IVec3::new(x, 0, z), b))).collect()
    }

    #[test]
    fn plate_on_plate_gives_up_normal() {
        let mut w = World::new();
        w.gravity = DVec3::ZERO;
        let a = w.add(plate(3), DVec3::new(0.0, 65.05, 0.0), DQuat::IDENTITY).unwrap();
        let b = w.add(plate(5), DVec3::new(-1.0, 64.0, -1.0), DQuat::IDENTITY).unwrap();
        // 走一步：两个物体成对，膨胀位图算好（没有速度，不会动）。
        w.step();
        let mut out = Vec::new();
        let (ia, ib) = (a.index as usize, b.index as usize);
        collide_bodies(&w.hot[ia], w.cold(a).unwrap(), &w.hot[ib], w.cold(b).unwrap(), 0.1, &[], &mut out);
        assert!(!out.is_empty());
        for c in &out {
            assert!((c.normal - DVec3::Y).length() < 1e-9, "{:?}", c.normal);
            assert!((c.sep0 - 0.05).abs() < 1e-9, "{}", c.sep0);
        }
        // 两个物体隔得远：没有接触。
        w.hot_mut(a).unwrap().pos.y += 3.0;
        collide_bodies(&w.hot[ia], w.cold(a).unwrap(), &w.hot[ib], w.cold(b).unwrap(), 0.1, &[], &mut out);
        assert!(out.is_empty());
    }
}

#[cfg(test)]
mod bench {
    use super::*;
    use crate::World;
    use glam::DQuat;

    /// 两艘 3000 方块的船并排（船壳最宽处贴着 / 隔 1 格），单线程测一次检测多久。
    /// cargo test --release -p phys --lib pair::bench -- --ignored --nocapture
    #[test]
    #[ignore]
    fn detect_cost() {
        let a_ship = crate::shipgen::random_ship(11, 3000);
        let b_ship = crate::shipgen::random_ship(11, 3000);
        let (lo, hi) = a_ship.iter().fold((IVec3::MAX, IVec3::MIN), |(l, h), (p, _)| (l.min(*p), h.max(*p)));
        for (name, gap, margin) in [("贴着", 0.05, 0.3), ("贴着、余量大", 0.05, 1.2), ("隔 1 格", 1.0, 0.3), ("斜着压上去", -0.3, 0.5)] {
            let mut w = World::new();
            w.gravity = DVec3::ZERO;
            let a = w.add(a_ship.iter().copied(), DVec3::ZERO, DQuat::IDENTITY).unwrap();
            let rot = if gap < 0.0 { DQuat::from_rotation_z(0.15) } else { DQuat::IDENTITY };
            let b = w.add(b_ship.iter().copied(), DVec3::new((hi.x - lo.x + 1) as f64 + gap, 0.0, 3.0), rot).unwrap();
            w.step();
            let (ia, ib) = (a.index as usize, b.index as usize);
            let (ha, hb, ca, cb) = (w.hot[ia], w.hot[ib], w.cold(a).unwrap(), w.cold(b).unwrap());
            let mut out = Vec::new();
            let n = 200;
            let t = std::time::Instant::now();
            for _ in 0..n {
                collide_bodies(&ha, ca, &hb, cb, margin, &[], &mut out);
            }
            let us = t.elapsed().as_secs_f64() * 1e6 / n as f64;
            println!("{name}（余量 {margin}）：每次 {us:.1} µs，接触 {}", out.len());
        }
    }
}
