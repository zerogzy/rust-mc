//! 草、树叶、水的颜色按当地气候变：相机周围一大片的颜色图，每个点 128 格。在后台线程算好，显卡上查。

use crate::climate;
use crate::terrain_gen::Terrain;
use crate::visual::visuals;
use earth::Earth;

/// 边长（点）和一个点多少格。gfx 里有同样的数。
pub const SIZE: usize = 512;
pub const TEXEL: i32 = 128;
/// 走出中心这么远就重算一张。
pub const MOVE: f64 = 8192.0;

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

/// 按气候带的世界：以 (cx, cz) 为中心的颜色图：左上角的方块坐标，和每个点的 (草, 树叶, 水)，sRGB 0xBBGGRR。
/// 颜色到处一样的世界是 None。
pub fn build(t: &Terrain, cx: f64, cz: f64) -> Option<([i32; 2], Vec<[u32; 3]>)> {
    let corner = |c: f64| (c as i32).div_euclid(TEXEL) * TEXEL - SIZE as i32 / 2 * TEXEL;
    let origin = [corner(cx), corner(cz)];
    let c = t.climate_tint(origin, TEXEL, SIZE)?;
    Some((origin, c.iter().map(|c| std::array::from_fn(|i| (0..3).fold(0, |v, b| v | (c[i * 3 + b].round().clamp(0.0, 255.0) as u32) << (8 * b)))).collect()))
}

/// 原版世界的格距：群系只有几百格宽，128 格一点看不出来。512 点盖 16384 格。
pub const BIOME_TEXEL: i32 = 32;
/// 原版世界走出中心这么远就重算。
pub const BIOME_MOVE: f64 = 1024.0;

/// 有群系的世界：以 (cx, cz) 为中心的颜色图，同 [`build`]。按气候带的世界是 None。
pub fn build_biomes(t: &Terrain, cx: f64, cz: f64) -> Option<([i32; 2], Vec<[u32; 3]>)> {
    let corner = |c: f64| (c as i32).div_euclid(BIOME_TEXEL) * BIOME_TEXEL - SIZE as i32 / 2 * BIOME_TEXEL;
    let origin = [corner(cx), corner(cz)];
    // 在后台线程里，分四份算
    const PARTS: usize = 4;
    let part = |i: usize| biome_area(t, [origin[0], origin[1] + (SIZE / PARTS * i) as i32 * BIOME_TEXEL], BIOME_TEXEL, SIZE, SIZE / PARTS);
    let parts: Vec<_> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..PARTS).map(|i| s.spawn(move || part(i))).collect();
        jobs.into_iter().map(|j| j.join().expect("算颜色图的线程崩溃")).collect()
    });
    Some((origin, parts.into_iter().collect::<Option<Vec<_>>>()?.concat()))
}

/// 有群系的世界：从 origin 起 nx×nz 个点、每点 texel 格的 (草, 树叶, 水)，sRGB 0xBBGGRR。
pub fn biome_area(t: &Terrain, origin: [i32; 2], texel: i32, nx: usize, nz: usize) -> Option<Vec<[u32; 3]>> {
    let half = texel / 2;
    let keys = t.surface_biomes(origin[0] + half, origin[1] + half, texel, nx, nz)?;
    let (data, vis) = (t.biome_data()?, visuals());
    let maps = crate::biome::ColorMaps { grass: &vis.colormaps[0], foliage: &vis.colormaps[1] };
    let swap = |c: u32| (c & 255) << 16 | c & 0xFF00 | c >> 16;
    let color = |(i, k): (usize, &levelgen::BiomeKey)| {
        let (x, z) = (origin[0] + half + (i % nx) as i32 * texel, origin[1] + half + (i / nx) as i32 * texel);
        match data.get(*k) {
            Some(b) => [b.grass_color(x as f64, z as f64, &maps), b.foliage_color(&maps), b.water].map(swap),
            None => [vis.plains[0], vis.plains[1], 0xe4_763f],
        }
    };
    Some(keys.iter().enumerate().map(color).collect())
}

/// 各种柯本气候（earth::KOPPEN 的顺序）的草、树叶颜色，sRGB 0xBBGGRR，从颜色图（0xRRGGBB）上取。没有颜色图时是空的。
pub fn koppen_plants(maps: &[Vec<u32>; 2]) -> Vec<[u32; 2]> {
    if maps.iter().any(|m| m.len() < 256 * 256) {
        return Vec::new();
    }
    let pick = |code: &&str| {
        let (t, d) = climate::vegetation(code);
        let t = t.clamp(0.0, 1.0);
        let d = d.clamp(0.0, 1.0) * t;
        let i = ((1.0 - d) * 255.0) as usize * 256 + ((1.0 - t) * 255.0) as usize;
        [0, 1].map(|k| maps[k][i]).map(|c| (c & 255) << 16 | c & 0xFF00 | c >> 16)
    };
    climate::KOPPEN.iter().map(pick).collect()
}

/// 真实地球：从 origin 起 size×size 个点、每点 texel 格的 (草, 树叶, 水) 颜色，sRGB 0..255。靠边十来个点不准（要看旁边）。
pub(crate) fn area(e: &Earth, origin: [i32; 2], texel: i32, size: usize) -> Vec<[f32; 9]> {
    let vis = visuals();
    let tints = koppen_plants(&vis.colormaps);
    let at = |i: usize, o: i32| o as f64 + (i as f64 + 0.5) * texel as f64;
    let mut code: Vec<u8> = (0..size * size).map(|k| e.climate_index(at(k % size, origin[0]), at(k / size, origin[1]))).collect();
    let mut c: Vec<[f32; 9]> = vec![[0.0; 9]; size * size];
    for (k, c) in c.iter_mut().enumerate() {
        let w = if code[k] == 0 { sea_water(e.lonlat(at(k % size, origin[0]), at(k / size, origin[1])).1) } else { climate::water(code[k]).unwrap_or(WATER) };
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
