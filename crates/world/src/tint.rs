//! 草、树叶、水的颜色按当地气候变：相机周围一大片的颜色图，每个点 128 格。在后台线程算好，显卡上查。

use crate::terrain_gen::Terrain;
use crate::visual::visuals;

/// 边长（点）和一个点多少格。gfx 里有同样的数。
pub const SIZE: usize = 512;
pub const TEXEL: i32 = 128;
/// 走出中心这么远就重算一张。
pub const MOVE: f64 = 8192.0;

/// 平原的水，sRGB 0xBBGGRR。
pub const PLAIN_WATER: u32 = 0xe4_763f;

/// 以 (cx, cz) 为中心的颜色图左上角的方块坐标。
pub fn corner(texel: i32, cx: f64, cz: f64) -> [i32; 2] {
    [cx, cz].map(|c| (c as i32).div_euclid(texel) * texel - SIZE as i32 / 2 * texel)
}

/// `ChunkGenerator::climate_tint` 的一个点 → (草, 树叶, 水)，sRGB 0xBBGGRR。
pub fn pack(c: &[f32; 9]) -> [u32; 3] {
    std::array::from_fn(|i| (0..3).fold(0, |v, b| v | (c[i * 3 + b].round().clamp(0.0, 255.0) as u32) << (8 * b)))
}

/// 按气候带的世界：以 (cx, cz) 为中心的颜色图：左上角的方块坐标，和每个点的 (草, 树叶, 水)，sRGB 0xBBGGRR。
/// 颜色到处一样的世界是 None。一个点 `Terrain::tint_texel` 格。
pub fn build(t: &Terrain, cx: f64, cz: f64) -> Option<([i32; 2], Vec<[u32; 3]>)> {
    let origin = corner(t.tint_texel(), cx, cz);
    Some((origin, t.climate_tint(origin, t.tint_texel(), SIZE)?.iter().map(pack).collect()))
}

/// 原版世界的格距：群系只有几百格宽，128 格一点看不出来。512 点盖 16384 格。
pub const BIOME_TEXEL: i32 = 32;
/// 原版世界走出中心这么远就重算。
pub const BIOME_MOVE: f64 = 1024.0;

/// 有群系的世界：以 (cx, cz) 为中心的颜色图，同 [`build`]。按气候带的世界是 None。
pub fn build_biomes(t: &Terrain, cx: f64, cz: f64) -> Option<([i32; 2], Vec<[u32; 3]>)> {
    let origin = corner(BIOME_TEXEL, cx, cz);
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
            None => [vis.plains[0], vis.plains[1], PLAIN_WATER],
        }
    };
    let mut out: Vec<[u32; 3]> = keys.iter().enumerate().map(color).collect();
    // 命令改过群系的地方可能比一个点小：在点里多取几处求平均，不然改了一小片看不出来
    for i in edited_points(t, origin, texel, nx, nz) {
        const SIDE: i32 = 8;
        let step = (texel / SIDE).max(4) & !3;
        let n = (texel / step).max(1);
        let at = [origin[0] + (i % nx) as i32 * texel, origin[1] + (i / nx) as i32 * texel];
        let keys = t.surface_biomes(at[0], at[1], step, n as usize, n as usize)?;
        let mut sum = [[0u32; 3]; 3];
        for (j, k) in keys.iter().enumerate() {
            let (x, z) = (at[0] + j as i32 % n * step, at[1] + j as i32 / n * step);
            let c = data.get(*k).map_or([vis.plains[0], vis.plains[1], PLAIN_WATER],|b| [b.grass_color(x as f64, z as f64, &maps), b.foliage_color(&maps), b.water].map(swap));
            for (sum, c) in sum.iter_mut().zip(c) {
                for (d, s) in sum.iter_mut().enumerate() {
                    *s += c >> (8 * d) & 255;
                }
            }
        }
        let count = keys.len() as u32;
        out[i] = sum.map(|s| (0..3).fold(0, |v, d| v | (s[d] + count / 2) / count << (8 * d)));
    }
    Some(out)
}

/// 碰到命令改过群系的区块的那些点的下标。
fn edited_points(t: &Terrain, origin: [i32; 2], texel: i32, nx: usize, nz: usize) -> std::collections::BTreeSet<usize> {
    let mut out = std::collections::BTreeSet::new();
    for (cx, cz) in t.edited_biomes().map(|e| e.chunks()).unwrap_or_default() {
        let range = |c: i32, origin: i32, n: usize| {
            let (a, b) = ((c * 16 - origin).div_euclid(texel), (c * 16 + 15 - origin).div_euclid(texel));
            a.max(0)..(b + 1).min(n as i32)
        };
        for z in range(cz, origin[1], nz) {
            out.extend(range(cx, origin[0], nx).map(|x| z as usize * nx + x as usize));
        }
    }
    out
}
