//! 真实地球的草、树叶、水的颜色：草木按柯本气候从原版颜色图取，海水按纬度，气候带之间慢慢过渡。

use crate::koppen;
use earth::Earth;
use modapi::generator::visuals;

/// 原版平原的水色。
const WATER: [f32; 3] = [0x3f as f32, 0x76 as f32, 0xe4 as f32];

/// 海水颜色：纬度越高越冷（原版暖海、温海、海洋、冷海、冻海）。
fn sea_water(lat: f64) -> [f32; 3] {
    const STOPS: [(f64, [u8; 3]); 5] = [(15.0, [0x43, 0xd5, 0xee]), (28.0, [0x45, 0xad, 0xf2]), (40.0, [0x3f, 0x76, 0xe4]), (57.0, [0x3d, 0x57, 0xd6]), (72.0, [0x39, 0x38, 0xc9])];
    let lat = lat.abs();
    let i = STOPS.iter().position(|s| s.0 > lat).unwrap_or(STOPS.len());
    let (a, b) = (STOPS[i.saturating_sub(1)], STOPS[i.min(STOPS.len() - 1)]);
    let t = if b.0 > a.0 { ((lat - a.0) / (b.0 - a.0)) as f32 } else { 0.0 };
    std::array::from_fn(|k| a.1[k] as f32 + (b.1[k] as f32 - a.1[k] as f32) * t)
}

/// 各种柯本气候（[`koppen::KOPPEN`] 的次序）的草、树叶颜色，sRGB 0xBBGGRR，从颜色图（0xRRGGBB）上取。没有颜色图时是空的。
pub fn plants(maps: &[Vec<u32>; 2]) -> Vec<[u32; 2]> {
    if maps.iter().any(|m| m.len() < 256 * 256) {
        return Vec::new();
    }
    let pick = |code: &&str| {
        let (t, d) = koppen::vegetation(code);
        let t = t.clamp(0.0, 1.0);
        let d = d.clamp(0.0, 1.0) * t;
        let i = ((1.0 - d) * 255.0) as usize * 256 + ((1.0 - t) * 255.0) as usize;
        [0, 1].map(|k| maps[k][i]).map(|c| (c & 255) << 16 | c & 0xFF00 | c >> 16)
    };
    koppen::KOPPEN.iter().map(pick).collect()
}

/// 从 origin 起 size×size 个点、每点 texel 格的 (草, 树叶, 水) 颜色，sRGB 0..255。靠边十来个点不准（要看旁边）。
pub fn area(e: &Earth, origin: [i32; 2], texel: i32, size: usize) -> Vec<[f32; 9]> {
    let vis = visuals();
    let tints = plants(&vis.colormaps);
    let at = |i: usize, o: i32| o as f64 + (i as f64 + 0.5) * texel as f64;
    let mut code: Vec<u8> = (0..size * size).map(|k| e.climate_index(at(k % size, origin[0]), at(k / size, origin[1]))).collect();
    let mut c: Vec<[f32; 9]> = vec![[0.0; 9]; size * size];
    for (k, c) in c.iter_mut().enumerate() {
        let w = if code[k] == 0 { sea_water(e.lonlat(at(k % size, origin[0]), at(k / size, origin[1])).1) } else { koppen::water(code[k]).unwrap_or(WATER) };
        c[6..].copy_from_slice(&w);
    }
    // 海上没有气候记录：拿最近的陆地的，岸边的草才不会变色
    let near = |code: &mut Vec<u8>, k: usize, from: [Option<usize>; 2]| {
        if code[k] == 0 {
            code[k] = from.into_iter().flatten().map(|q| code[q]).find(|v| *v != 0).unwrap_or(0);
        }
    };
    for k in 0..size * size {
        near(&mut code, k, [(k % size > 0).then(|| k - 1), k.checked_sub(size)]);
    }
    for k in (0..size * size).rev() {
        near(&mut code, k, [(k % size < size - 1).then_some(k + 1), (k + size < size * size).then_some(k + size)]);
    }
    for (c, code) in c.iter_mut().zip(&code) {
        let t = tints.get(*code as usize).copied().unwrap_or(vis.plains);
        for (i, v) in t.iter().enumerate() {
            (0..3).for_each(|b| c[i * 3 + b] = (v >> (8 * b) & 255) as f32);
        }
    }
    // 气候带之间慢慢过渡
    for _ in 0..2 {
        for (step, row) in [(1, size), (size, 1)] {
            let mut line = vec![[0f32; 9]; size];
            const R: usize = 4;
            for a in 0..size {
                (0..size).for_each(|b| line[b] = c[a * row + b * step]);
                let get = |b: i64| &line[b.clamp(0, size as i64 - 1) as usize];
                let mut sum = [0f32; 9];
                for b in -(R as i64)..=R as i64 {
                    sum.iter_mut().zip(get(b)).for_each(|(s, v)| *s += v);
                }
                for b in 0..size {
                    c[a * row + b * step] = sum.map(|s| s / (2 * R + 1) as f32);
                    let (i, o) = (get((b + R + 1) as i64), get(b as i64 - R as i64));
                    (0..9).for_each(|k| sum[k] += i[k] - o[k]);
                }
            }
        }
    }
    c
}
