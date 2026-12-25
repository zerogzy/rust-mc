//! 哪里有水、水面多高。按块算好存着：一块 128×128 个像素，像素 2 格（远处按级放大）。
//!
//! 1. 水的形状 = 卫星地表图的水面 + 河道线画出来的小河。
//!    河和湖比真实的宽、深（用户要震撼）：岸往外扩，越大的扩得越多；海不扩。
//! 2. 水面高度 = 水面上高程的局部最低值，再抹平；湖是一个高度，河顺着坡往下。
//! 3. 存成“离岸多远”（水里为正、岸上为负）和水面高度，取样时插值，岸线就是顺的，深浅和河岸也都从它来。

use crate::data::*;
use crate::rivers::{self, Kind};
use crate::{Earth, net};

/// 一块多少像素；四周多算多少像素。
pub const CORE: usize = 128;
const M: usize = 56;
const N: usize = CORE + 2 * M;
/// 存下来的边长：两边各多一个像素，插值不用读隔壁块。
const S: usize = CORE + 2;

pub struct Tile {
    /// 离岸（格）。整块连边上都没有水就是空的。
    d: Vec<f32>,
    /// 最上面一层水的 y（连续值），岸上是离得最近那片水的。
    level: Vec<f32>,
    /// 这片水是不是海，0..1。
    sea: Vec<f32>,
}

#[derive(Clone, Copy)]
pub struct Sample {
    pub d: f32,
    pub level: f32,
    pub sea: bool,
}

/// 像素多大（2^级 × 2 格）。
pub fn pixel(step: i32) -> (u8, i32) {
    let g = (step.max(2) as u32 / 2).ilog2() as u8;
    (g, 2 << g)
}

impl Tile {
    /// (px, pz) = 以像素为单位、从这一块左上角算起的位置。
    pub fn at(&self, px: f64, pz: f64) -> Option<Sample> {
        if self.d.is_empty() {
            return None;
        }
        let (gx, gz) = (px + 0.5, pz + 0.5);
        let (x, z) = ((gx as usize).min(S - 2), (gz as usize).min(S - 2));
        let (fx, fz) = ((gx - x as f64) as f32, (gz - z as f64) as f32);
        let i = z * S + x;
        let mix = |v: &[f32]| {
            let a = v[i] + (v[i + 1] - v[i]) * fx;
            let b = v[i + S] + (v[i + S + 1] - v[i + S]) * fx;
            a + (b - a) * fz
        };
        Some(Sample { d: mix(&self.d), level: mix(&self.level), sea: mix(&self.sea) > 0.5 })
    }
}

/// 河道线画多宽（半宽，格）。太细的在远处不画。
fn half_width(kind: Kind, scale: f64, px: i32) -> Option<f32> {
    let w = match kind {
        Kind::River => (80.0 / scale).max(24.0),
        Kind::Canal => (20.0 / scale).max(8.0),
        Kind::Stream if scale <= 12.0 => (12.0 / scale).max(7.0),
        Kind::Stream => return None,
    };
    (w >= 0.7 * px as f64).then_some(w as f32 / 2.0)
}

/// 用哪一级的河道线瓦片。
fn line_zoom(scale: f64, px: i32) -> Option<u8> {
    half_width(Kind::River, scale, px)?;
    Some(match px as f64 * scale {
        m if m <= 14.0 => 13,
        m if m <= 30.0 => 12,
        m if m <= 90.0 => 11,
        _ => return None,
    })
}

/// 算 (gx, gz) 这一块要用的数据。
pub fn jobs(e: &Earth, g: u8, tx: i32, tz: i32, out: &mut Vec<net::Job>) {
    let px = 2i32 << g;
    let at = |t: i32, o: i64| (t as i64 * CORE as i64 + o) as f64 * px as f64;
    let (x0, z0) = (at(tx, -(M as i64) - 4), at(tz, -(M as i64) - 4));
    let (x1, z1) = (at(tx, (CORE + M) as i64 + 4), at(tz, (CORE + M) as i64 + 4));
    out.extend(e.jobs(x0, z0, x1, z1, px as f64));
    if let Some(z) = line_zoom(e.p.scale, px) {
        let (a, b) = (e.merc(x0, z0), e.merc(x1, z1));
        out.extend(rivers::jobs(z, a.0, a.1, b.0, b.1));
    }
}

pub fn build(e: &Earth, g: u8, tx: i32, tz: i32) -> Result<Tile, ()> {
    let px = 2i32 << g;
    let p = px as f64;
    let (ox, oz) = ((tx as i64 * CORE as i64 - M as i64) as f64 * p, (tz as i64 * CORE as i64 - M as i64) as f64 * p);
    let at = |i: usize, o: f64| o + (i as f64 + 0.5) * p;
    let zoom = e.zoom(p);

    // 地表图上是不是水：像素之间插值，过半算水
    let lv = e.cover_level(p);
    let w = WC_W[lv as usize] as f64 / 3.0;
    let split = |v: f64| ((v - 0.5).floor() as i64, (v - 0.5 - (v - 0.5).floor()) as f32);
    let cols: Vec<_> = (0..N).map(|i| split((e.lonlat(at(i, ox), oz).0 + 180.0) * w)).collect();
    let mut wet = vec![false; N * N];
    let mut elev = vec![f32::MAX; N * N];
    for j in 0..N {
        let z = at(j, oz);
        let lat = e.lonlat(ox, z).1;
        let mapped = (WC_BOTTOM..WC_TOP).contains(&lat);
        let (gy, fy) = split((WC_TOP - lat) * w);
        for (i, &(gx, fx)) in cols.iter().enumerate() {
            let k = j * N + i;
            let mut blank = !mapped;
            if mapped {
                let c = |dx, dy| wc_px(lv, gx + dx, gy + dy);
                let v = [c(0, 0)?, c(1, 0)?, c(0, 1)?, c(1, 1)?];
                let o = v.map(|v| matches!(v, 0 | 80) as u8 as f32);
                let (a, b) = (o[0] + (o[1] - o[0]) * fx, o[2] + (o[3] - o[2]) * fx);
                if a + (b - a) * fy <= 0.5 {
                    continue;
                }
                blank = !v.contains(&80);
            }
            let (mx, my) = e.merc(at(i, ox), z);
            let h = if e.inside((mx, my)) { land(mx, my, zoom)? } else { None };
            elev[k] = match h {
                None => 0.0, // 高程图整块没有：海
                Some(h) if (-2.0..=0.5).contains(&h) => 0.0,
                Some(_) if blank => continue,
                Some(h) => h.max(sunk(e, mx, my, zoom)?),
            };
            wet[k] = true;
        }
    }
    drop_specks(&mut wet, &elev, if g == 0 { 8 } else { 3 }, (0.2 * 2.0 * p * e.p.scale) as f32);

    // 河道线：exact = 半宽 − 到线的距离
    let mut exact = vec![f32::MIN; N * N];
    // 紧挨着中心线的像素：那条线的半宽
    let mut center = vec![0f32; N * N];
    let mut lined = false;
    if let Some(z) = line_zoom(e.p.scale, px) {
        let (a, b) = (e.merc(ox, oz), e.merc(ox + N as f64 * p, oz + N as f64 * p));
        for tile in rivers::around(z, a.0, a.1, b.0, b.1)? {
            for l in tile.iter() {
                let Some(half) = half_width(l.kind, e.p.scale, px) else { continue };
                let q: Vec<(f64, f64)> = l.pts.iter().map(|&(x, y)| (((x - e.ox) / e.k - ox) / p - 0.5, ((e.oy - y) / e.k - oz) / p - 0.5)).collect();
                let reach = half as f64 / p + 4.0;
                for s in q.windows(2) {
                    let ((x0, y0), (x1, y1)) = (s[0], s[1]);
                    let lo = |a: f64, b: f64| (a.min(b) - reach).floor().max(0.0) as usize;
                    let hi = |a: f64, b: f64| ((a.max(b) + reach).ceil().min(N as f64 - 1.0) + 1.0).max(0.0) as usize;
                    let (dx, dy) = (x1 - x0, y1 - y0);
                    let len = (dx * dx + dy * dy).max(1e-9);
                    for j in lo(y0, y1)..hi(y0, y1) {
                        for i in lo(x0, x1)..hi(x0, x1) {
                            let (cx, cy) = (i as f64 - x0, j as f64 - y0);
                            let t = ((cx * dx + cy * dy) / len).clamp(0.0, 1.0);
                            let d = ((cx - dx * t).powi(2) + (cy - dy * t).powi(2)).sqrt();
                            if d <= reach {
                                let v = &mut exact[j * N + i];
                                *v = v.max(half - (d * p) as f32);
                                if d <= 0.8 {
                                    center[j * N + i] = center[j * N + i].max(half);
                                }
                                lined = true;
                            }
                        }
                    }
                }
            }
        }
    }
    if !lined && !wet.contains(&true) {
        return Ok(Tile { d: Vec::new(), level: Vec::new(), sea: Vec::new() });
    }

    let mut all = wet.clone();
    if lined {
        for j in 0..N {
            for i in 0..N {
                let k = j * N + i;
                if wet[k] || center[k] == 0.0 {
                    continue;
                }
                // 河道线画得不一定正好在沟底：取附近最低的地方，也不高于压平后的地面
                let (x, z) = (at(i, ox), at(j, oz));
                let (mx, my) = e.merc(x, z);
                let mut h = e.elevation(mx, my, zoom)?.map_or(0.0, |v| v.0);
                let floor = sunk(e, mx, my, zoom)?;
                for dj in -1..=1 {
                    for di in -1..=1 {
                        let r = 4.0f64.max(p);
                        let (mx, my) = e.merc(x + di as f64 * r, z + dj as f64 * r);
                        h = h.min(land(mx, my, zoom)?.unwrap_or(0.0));
                    }
                }
                elev[k] = h.max(floor);
                all[k] = true;
            }
        }
    }

    // 水面高度：附近（约 40 米）最低的，再抹匀
    let r = ((40.0 / e.p.scale / p).round() as usize).clamp(1, 16);
    for (v, a) in elev.iter_mut().zip(&all) {
        if !a {
            *v = f32::MAX;
        }
    }
    let low = min_filter(&elev, r);
    let mut num: Vec<f32> = low.iter().zip(&all).map(|(v, a)| if *a { *v } else { 0.0 }).collect();
    let mut den: Vec<f32> = all.iter().map(|a| *a as u8 as f32).collect();
    for _ in 0..2 {
        num = blur(&num, r);
        den = blur(&den, r);
    }
    let cap = (M as f64 * p * 0.95) as f32;
    // 同一片水里差不到一格的起伏不算，跟着附近最低的走，江面湖面才不会有台阶
    let calm = min_filter(&low.iter().zip(&all).map(|(v, a)| if *a { *v } else { f32::MAX }).collect::<Vec<_>>(), 24);
    let slack = 1.2 * e.p.scale as f32;
    let (far, near) = distance(&all);
    let mut level = vec![0f32; N * N];
    let mut sea = vec![0f32; N * N];
    let mut reach = vec![-cap; N * N];
    for k in 0..N * N {
        let Some(q) = near[k].map(|v| v as usize) else { continue };
        // 海和一整片平的湖不参与抹匀，保证一个高度
        let h = if low[q] == 0.0 { 0.0 } else { calm[q] + (num[q] / den[q].max(1e-6) - calm[q] - slack).max(0.0) };
        // 归到 1/64 格再抬一点点：湖面正好落在整数上时，计算误差会让水面一格高一格低
        level[k] = ((crate::SEA - 1.0 + h / e.p.scale as f32).clamp(crate::FLOOR, crate::CEIL) * 64.0).round() / 64.0 + 0.01;
        sea[k] = (low[q] == 0.0) as u8 as f32;
        reach[k] = (center[q].max(0.5 * p as f32) - far[k] * p as f32).max(-cap);
    }
    let level = blur(&level, 1);

    let (to_wet, _) = distance(&wet);
    let dry: Vec<bool> = wet.iter().map(|w| !w).collect();
    let (to_dry, _) = distance(&dry);
    let raw: Vec<f32> = (0..N * N)
        .map(|k| if wet[k] { ((to_dry[k] - 0.5) * p as f32).min(cap) } else { ((0.5 - to_wet[k]) * p as f32).max(-cap) })
        .collect();
    let soft = blur(&raw, 1);
    // 每处水面的半宽 = 附近离岸最远的那一点
    let mut wide: Vec<f32> = raw.iter().map(|v| -v.max(0.0)).collect();
    let r = ((32.0 / p).ceil() as usize).max(1);
    for _ in 0..2 {
        wide = min_filter(&wide, r);
    }
    let (_, shore) = distance(&wet);
    let grow: Vec<f32> = (0..N * N)
        .map(|k| match shore[k].map(|q| q as usize) {
            Some(q) if low[q] != 0.0 => (-wide[q] * WIDEN).clamp(WIDEN_MIN, WIDEN_MAX),
            _ => 0.0,
        })
        .collect();
    let grow = blur(&blur(&grow, 2), 2);
    let d: Vec<f32> = (0..N * N)
        .map(|k| {
            let shore = if wet[k] { soft[k].max(0.3 * p as f32) } else { soft[k] };
            let shore = if to_wet[k] * (p as f32) < cap { shore + grow[k] } else { shore };
            shore.max(if exact[k] > f32::MIN { exact[k] } else { reach[k] })
        })
        .collect();

    let cut = |v: &[f32]| -> Vec<f32> { (0..S).flat_map(|j| v[(M - 1 + j) * N + M - 1..][..S].iter().copied()).collect() };
    let d = cut(&d);
    if d.iter().all(|v| *v <= -cap) {
        return Ok(Tile { d: Vec::new(), level: Vec::new(), sea: Vec::new() });
    }
    Ok(Tile { d, level: cut(&level), sea: cut(&sea) })
}

/// 平原上的水面最低能到哪（米）：压平后的地面往下 2 格多一点，不然小池塘会变成深坑。
fn sunk(e: &Earth, mx: f64, my: f64, zoom: u8) -> Result<f32, ()> {
    Ok(match e.elevation(mx, my, zoom)? {
        Some((h, rough)) if rough < crate::PLAIN * 1.3 && h > 0.5 => (h - 2.4 * e.p.scale as f32).max(0.6),
        _ => f32::MIN,
    })
}

/// 岸往外扩多少格：照这片水自己的半宽来。
const WIDEN: f32 = 0.7;
const WIDEN_MIN: f32 = 4.0;
const WIDEN_MAX: f32 = 40.0;

/// 去掉不到 `min` 个像素的小水点，和斜着的小片：卫星会把山谷里的阴影认成水，真的水面是平的。
/// steep = 相邻三个像素的高低差（米）到多少算斜。
fn drop_specks(wet: &mut [bool], elev: &[f32], min: usize, steep: f32) {
    let mut seen = vec![false; N * N];
    let mut group = Vec::new();
    for s in 0..N * N {
        if !wet[s] || seen[s] {
            continue;
        }
        group.clear();
        group.push(s);
        seen[s] = true;
        let (mut n, mut edge) = (0, false);
        while n < group.len() {
            let k = group[n];
            n += 1;
            let (x, y) = (k % N, k / N);
            edge |= x == 0 || y == 0 || x == N - 1 || y == N - 1;
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                let (a, b) = (x as i32 + dx, y as i32 + dy);
                if (0..N as i32).contains(&a) && (0..N as i32).contains(&b) {
                    let q = b as usize * N + a as usize;
                    if wet[q] && !seen[q] {
                        seen[q] = true;
                        group.push(q);
                    }
                }
            }
        }
        let tilted = || {
            let mut v: Vec<f32> = group
                .iter()
                .filter_map(|&k| {
                    let (x, y) = (k % N, k / N);
                    let pair = |a: usize, b: usize| (wet[a] && wet[b]).then(|| (elev[a] - elev[b]).abs());
                    let h = (x > 0 && x < N - 1).then(|| pair(k - 1, k + 1)).flatten();
                    let v = (y > 0 && y < N - 1).then(|| pair(k - N, k + N)).flatten();
                    h.into_iter().chain(v).reduce(f32::max)
                })
                .collect();
            v.sort_by(f32::total_cmp);
            v.get(v.len() / 2).is_none_or(|m| *m > steep)
        };
        if !edge && (group.len() < min || group.len() < 400 && tilted()) {
            group.iter().for_each(|&k| wet[k] = false);
        }
    }
}

fn min_filter(v: &[f32], r: usize) -> Vec<f32> {
    let pass = |v: &[f32], step: usize, line: usize| {
        let mut out = vec![f32::MAX; N * N];
        for a in 0..N {
            for b in 0..N {
                let k = a * line + b * step;
                out[k] = (b.saturating_sub(r)..=(b + r).min(N - 1)).fold(f32::MAX, |m, c| m.min(v[a * line + c * step]));
            }
        }
        out
    };
    pass(&pass(v, 1, N), N, 1)
}

/// 方框平均（边上按边缘的值算）。
fn blur(v: &[f32], r: usize) -> Vec<f32> {
    let pass = |v: &[f32], step: usize, line: usize| {
        let mut out = vec![0f32; N * N];
        for a in 0..N {
            let get = |b: i64| v[a * line + b.clamp(0, N as i64 - 1) as usize * step] as f64;
            let ri = r as i64;
            let mut sum: f64 = (-ri..=ri).map(get).sum();
            for b in 0..N {
                out[a * line + b * step] = (sum / (2 * r + 1) as f64) as f32;
                sum += get(b as i64 + ri + 1) - get(b as i64 - ri);
            }
        }
        out
    };
    pass(&pass(v, 1, N), N, 1)
}

/// 每个像素到最近的 `set` 像素多远（像素），以及是哪一个。一个都没有 → 很大、None。
fn distance(set: &[bool]) -> (Vec<f32>, Vec<Option<u32>>) {
    const FAR: f32 = 1e6;
    // 先按列：离同一列里最近的多远
    let mut col = vec![(FAR, 0usize); N * N];
    for x in 0..N {
        let mut last = None;
        for y in 0..N {
            last = if set[y * N + x] { Some(y) } else { last };
            if let Some(l) = last {
                col[y * N + x] = ((y - l) as f32, l);
            }
        }
        last = None;
        for y in (0..N).rev() {
            last = if set[y * N + x] { Some(y) } else { last };
            if let Some(l) = last
                && ((l - y) as f32) < col[y * N + x].0
            {
                col[y * N + x] = ((l - y) as f32, l);
            }
        }
    }
    // 再按行：一堆抛物线的下包络
    let mut dist = vec![FAR; N * N];
    let mut near = vec![None; N * N];
    let (mut v, mut z) = (vec![0usize; N], vec![0f32; N + 1]);
    for y in 0..N {
        let row = &col[y * N..][..N];
        let mut n = 0;
        for q in 0..N {
            if row[q].0 >= FAR {
                continue;
            }
            let f = |q: usize| row[q].0 * row[q].0 + (q * q) as f32;
            while n > 0 {
                let s = (f(q) - f(v[n - 1])) / (2 * (q - v[n - 1])) as f32;
                if s > z[n - 1] {
                    z[n] = s;
                    break;
                }
                n -= 1;
            }
            if n == 0 {
                z[0] = f32::MIN;
            }
            v[n] = q;
            n += 1;
        }
        if n == 0 {
            continue;
        }
        let mut k = 0;
        for x in 0..N {
            while k + 1 < n && z[k + 1] < x as f32 {
                k += 1;
            }
            let dx = x as f32 - v[k] as f32;
            dist[y * N + x] = (dx * dx + row[v[k]].0 * row[v[k]].0).sqrt();
            near[y * N + x] = Some((row[v[k]].1 * N + v[k]) as u32);
        }
    }
    (dist, near)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_match_brute_force() {
        let pts = [(3usize, 5usize), (100, 100), (200, 7), (101, 150), (3, 190)];
        let mut set = vec![false; N * N];
        pts.iter().for_each(|&(x, y)| set[y * N + x] = true);
        let (d, near) = distance(&set);
        for y in (0..N).step_by(7) {
            for x in (0..N).step_by(5) {
                let want = pts.iter().map(|&(a, b)| ((a as f32 - x as f32).powi(2) + (b as f32 - y as f32).powi(2)).sqrt()).fold(f32::MAX, f32::min);
                assert!((d[y * N + x] - want).abs() < 1e-2, "{x} {y}: {} {want}", d[y * N + x]);
                assert!(set[near[y * N + x].unwrap() as usize]);
            }
        }
        assert!(distance(&vec![false; N * N]).1.iter().all(Option::is_none));
    }
}
