//! mip 生成，照原版 MipmapGenerator：镂空贴图保持覆盖率，不然远处的树叶、花草会变稀或糊成一片。

use crate::Rgba;

pub const TILE: usize = 16;
/// 一层全部 5 级 mip 的字节数。
pub const CHAIN: usize = (256 + 64 + 16 + 4 + 1) * 4;

#[derive(Clone, Copy, PartialEq)]
pub enum Strategy {
    Auto,
    Mean,
    Cutout,
    Strict,
    Dark,
}

fn lut() -> &'static [f32; 256] {
    static L: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        })
    });
    &L
}

fn srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

fn coverage(px: &[u8], n: usize, cut: f32, scale: f32) -> f32 {
    if n < 2 {
        return 0.0;
    }
    let a = |x: usize, y: usize| (px[(y * n + x) * 4 + 3] as f32 / 255.0 * scale).clamp(0.0, 1.0);
    let mut hit = 0u32;
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let (a00, a10, a01, a11) = (a(x, y), a(x + 1, y), a(x, y + 1), a(x + 1, y + 1));
            for sy in 0..4 {
                let fy = (sy as f32 + 0.5) / 4.0;
                for sx in 0..4 {
                    let fx = (sx as f32 + 0.5) / 4.0;
                    let v = a00 * (1.0 - fx) * (1.0 - fy) + a10 * fx * (1.0 - fy) + a01 * (1.0 - fx) * fy + a11 * fx * fy;
                    hit += (v > cut) as u32;
                }
            }
        }
    }
    hit as f32 / 16.0 / ((n - 1) * (n - 1)) as f32
}

fn scale_to_coverage(px: &mut [u8], n: usize, want: f32, cut: f32, bias: f32) {
    let (mut lo, mut hi, mut s) = (0.0f32, 4.0f32, 1.0f32);
    let (mut best, mut err) = (1.0f32, f32::MAX);
    for _ in 0..5 {
        let c = coverage(px, n, cut, s);
        let e = (c - want).abs();
        if e < err {
            (err, best) = (e, s);
        }
        if c < want {
            lo = s;
        } else if c > want {
            hi = s;
        } else {
            break;
        }
        s = (lo + hi) * 0.5;
    }
    for p in px.chunks_exact_mut(4) {
        p[3] = ((p[3] as f32 / 255.0 * best + bias + 0.025).clamp(0.0, 1.0) * 255.0) as u8;
    }
}

/// 透明像素的颜色用旁边的实色往外填（缩小后边缘不发黑）。
fn solidify(px: &mut [u8], n: usize) {
    let mut filled: Vec<bool> = px.chunks_exact(4).map(|p| p[3] != 0).collect();
    if filled.iter().all(|f| !f) {
        return;
    }
    while filled.iter().any(|f| !f) {
        let prev = filled.clone();
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                if prev[i] {
                    continue;
                }
                let mut sum = [0u32; 3];
                let mut k = 0;
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx < 0 || yy < 0 || xx >= n as i32 || yy >= n as i32 {
                        continue;
                    }
                    let j = yy as usize * n + xx as usize;
                    if prev[j] {
                        (0..3).for_each(|c| sum[c] += px[j * 4 + c] as u32);
                        k += 1;
                    }
                }
                if k > 0 {
                    (0..3).for_each(|c| px[i * 4 + c] = (sum[c] / k) as u8);
                    filled[i] = true;
                }
            }
        }
    }
}

/// 透明像素填成最深的那个颜色的 3/4（树叶远处显得密实）。
fn fill_dark(px: &mut [u8]) {
    let Some(d) = px.chunks_exact(4).filter(|p| p[3] != 0).min_by_key(|p| p[0] as u32 + p[1] as u32 + p[2] as u32).map(|p| [p[0], p[1], p[2]]) else {
        return;
    };
    for p in px.chunks_exact_mut(4).filter(|p| p[3] == 0) {
        (0..3).for_each(|c| p[c] = (d[c] as u32 * 3 / 4) as u8);
    }
}

/// 一张 16×16 的贴图 → 5 级 mip 连在一起。`is_item`：物品贴图不填透明像素。
pub fn chain(mut px: Vec<u8>, strategy: Strategy, bias: f32, is_item: bool) -> Vec<u8> {
    debug_assert_eq!(px.len(), TILE * TILE * 4);
    let l = lut();
    let strategy = match strategy {
        Strategy::Auto if px.chunks_exact(4).any(|p| p[3] == 0) => Strategy::Cutout,
        Strategy::Auto => Strategy::Mean,
        s => s,
    };
    if !is_item {
        match strategy {
            Strategy::Cutout | Strategy::Strict => solidify(&mut px, TILE),
            Strategy::Dark => fill_dark(&mut px),
            _ => {}
        }
    }
    let cut = if strategy == Strategy::Strict { 0.3 } else { 0.5 };
    let cutout = strategy != Strategy::Mean;
    let want = if cutout { coverage(&px, TILE, cut, 1.0) } else { 0.0 };
    let mut out = Vec::with_capacity(CHAIN);
    out.extend_from_slice(&px);
    let mut n = TILE;
    while n > 1 {
        let h = n / 2;
        let mut next = vec![0u8; h * h * 4];
        for y in 0..h {
            for x in 0..h {
                let at = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| ((y * 2 + dy) * n + x * 2 + dx) * 4);
                let o = (y * h + x) * 4;
                if strategy == Strategy::Dark {
                    for c in 0..4 {
                        let s: f32 = at.iter().filter(|&&i| px[i + 3] != 0).map(|&i| l[px[i + c] as usize]).sum();
                        next[o + c] = srgb(s / 4.0);
                    }
                } else {
                    for c in 0..3 {
                        next[o + c] = srgb(at.iter().map(|&i| l[px[i + c] as usize]).sum::<f32>() / 4.0);
                    }
                    next[o + 3] = (at.iter().map(|&i| px[i + 3] as u32).sum::<u32>() / 4) as u8;
                }
            }
        }
        if cutout {
            scale_to_coverage(&mut next, h, want, cut, bias);
        }
        out.extend_from_slice(&next);
        px = next;
        n = h;
    }
    out
}

/// 一张图里第 k 帧（竖着排的动画）。
pub fn frame(img: &Rgba, size: u32, k: u32) -> Vec<u8> {
    let row = (img.width * 4) as usize;
    let at = (k * size) as usize * row;
    img.pixels[at..at + size as usize * row].to_vec()
}
