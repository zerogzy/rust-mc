//! 原版星空（SkyRenderer.buildStars）：种子 10842 的 48 位 LCG，1500 次取点，留下 0.01 < |p|² < 1 的，
//! 每颗星是距离 100、朝向原点的小正方形（半边长 0.15..0.25），绕自身随机转一个角度。
//!
//! 结果写成一张数据贴图给“原版天空”模块用（RGBA8，宽 256）：
//! - 前 1536 个像素：方向格子表（立方体 6 面 × 16 × 16），每格 = (起始记录号 u16, 记录数 u16)；
//! - 之后每条记录 4 个像素：中心方向 xyz、正方形的 x 轴 xyz（都是 [-1,1] → u16）、半边长（[0,0.5] → u16）。
//!
//! 一颗星压到几个格子就在几个格子里各放一份，着色器只查自己那一格。

struct Lcg(u64);

impl Lcg {
    fn new(seed: i64) -> Self {
        Lcg((seed as u64 ^ 0x5DEECE66D) & ((1 << 48) - 1))
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5DEECE66D).wrapping_add(11)) & ((1 << 48) - 1);
        (self.0 >> (48 - bits)) as i64 as i32
    }
    fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * 5.960_464_5e-8
    }
    fn next_double(&mut self) -> f64 {
        let upper = self.next(26) as i64;
        let lower = self.next(27) as i64;
        ((upper << 27) + lower) as f64 * (1.110223e-16f32 as f64)
    }
}

pub struct Star {
    pub center: [f32; 3],
    pub ex: [f32; 3],
    pub ey: [f32; 3],
    pub size: f32,
}

fn norm(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

pub fn generate() -> Vec<Star> {
    let mut r = Lcg::new(10842);
    let mut out = Vec::new();
    for _ in 0..1500 {
        let x = r.next_float() * 2.0 - 1.0;
        let y = r.next_float() * 2.0 - 1.0;
        let z = r.next_float() * 2.0 - 1.0;
        let size = 0.15 + r.next_float() * 0.1;
        let len_sq = x * x + y * y + z * z;
        if len_sq <= 0.010000001 || len_sq >= 1.0 {
            continue;
        }
        let c = norm([x, y, z]);
        let z_rot = (r.next_double() * std::f32::consts::PI as f64 * 2.0) as f32;
        // JOML Matrix3f.rotateTowards(-c, up)：第 0 列 left = up × dir，第 1 列 = dir × left，第 2 列 = dir。
        let dir = [-c[0], -c[1], -c[2]];
        let up = [0.0f32, 1.0, 0.0];
        let left = [up[1] * dir[2] - up[2] * dir[1], up[2] * dir[0] - up[0] * dir[2], up[0] * dir[1] - up[1] * dir[0]];
        let ll = (left[0] * left[0] + left[1] * left[1] + left[2] * left[2]).sqrt();
        if ll < 1e-6 {
            continue; // 正好在天顶/天底，原版这里会算出 NaN（看不见）
        }
        let left = [left[0] / ll, left[1] / ll, left[2] / ll];
        let upn = [dir[1] * left[2] - dir[2] * left[1], dir[2] * left[0] - dir[0] * left[2], dir[0] * left[1] - dir[1] * left[0]];
        // 再 rotateZ(-zRot)：ex = M·Rz(-z)·(1,0,0)，ey = M·Rz(-z)·(0,1,0)。
        let (s, co) = (-z_rot).sin_cos();
        let ex = [left[0] * co + upn[0] * s, left[1] * co + upn[1] * s, left[2] * co + upn[2] * s];
        let ey = [-left[0] * s + upn[0] * co, -left[1] * s + upn[1] * co, -left[2] * s + upn[2] * co];
        out.push(Star { center: c, ex, ey, size });
    }
    out
}

/// 和 vanilla_sky.wgsl 的 cube_cell 一样。
fn cube_cell(d: [f32; 3]) -> u32 {
    let a = [d[0].abs(), d[1].abs(), d[2].abs()];
    let (face, u, v) = if a[0] >= a[1] && a[0] >= a[2] {
        (if d[0] > 0.0 { 0 } else { 1 }, d[1] / a[0], d[2] / a[0])
    } else if a[1] >= a[2] {
        (if d[1] > 0.0 { 2 } else { 3 }, d[0] / a[1], d[2] / a[1])
    } else {
        (if d[2] > 0.0 { 4 } else { 5 }, d[0] / a[2], d[1] / a[2])
    };
    let cx = (((u + 1.0) * 0.5 * 16.0).floor()).clamp(0.0, 15.0) as u32;
    let cy = (((v + 1.0) * 0.5 * 16.0).floor()).clamp(0.0, 15.0) as u32;
    face * 256 + cy * 16 + cx
}

/// 生成数据贴图（宽 256），返回 (宽, 高, RGBA)。
pub fn data_texture(stars: &[Star]) -> (u32, u32, Vec<u8>) {
    const CELLS: usize = 6 * 256;
    let mut lists: Vec<Vec<usize>> = vec![Vec::new(); CELLS];
    for (i, s) in stars.iter().enumerate() {
        // 在正方形上取 5×5 个点（星星比格子小得多，够覆盖到它压着的所有格子）。
        let mut cells = Vec::new();
        for a in 0..5 {
            for b in 0..5 {
                let fa = (a as f32 / 2.0 - 1.0) * s.size * 1.05;
                let fb = (b as f32 / 2.0 - 1.0) * s.size * 1.05;
                let p = [
                    s.center[0] * 100.0 + s.ex[0] * fa + s.ey[0] * fb,
                    s.center[1] * 100.0 + s.ex[1] * fa + s.ey[1] * fb,
                    s.center[2] * 100.0 + s.ex[2] * fa + s.ey[2] * fb,
                ];
                let c = cube_cell(p);
                if !cells.contains(&c) {
                    cells.push(c);
                }
            }
        }
        for c in cells {
            lists[c as usize].push(i);
        }
    }
    let records: usize = lists.iter().map(|l| l.len()).sum();
    let pixels = CELLS + records * 4;
    let w = 256u32;
    let h = pixels.div_ceil(w as usize) as u32;
    let mut px = vec![0u8; (w * h * 4) as usize];
    let put = |px: &mut Vec<u8>, i: usize, lo: u16, hi: u16| {
        px[i * 4..i * 4 + 4].copy_from_slice(&[(lo & 255) as u8, (lo >> 8) as u8, (hi & 255) as u8, (hi >> 8) as u8]);
    };
    let q = |v: f32| (((v.clamp(-1.0, 1.0) + 1.0) * 0.5) * 65535.0).round() as u16;
    let mut next = 0usize;
    for (c, list) in lists.iter().enumerate() {
        put(&mut px, c, next as u16, list.len() as u16);
        for &i in list {
            let s = &stars[i];
            let base = CELLS + next * 4;
            put(&mut px, base, q(s.center[0]), q(s.center[1]));
            put(&mut px, base + 1, q(s.center[2]), q(s.ex[0]));
            put(&mut px, base + 2, q(s.ex[1]), q(s.ex[2]));
            put(&mut px, base + 3, ((s.size / 0.5).clamp(0.0, 1.0) * 65535.0).round() as u16, 0);
            next += 1;
        }
    }
    (w, h, px)
}
