//! 草、树叶、水的颜色按当地气候变：相机周围一大片的颜色图，每个点 128 格。在后台线程算好，显卡上查。

use crate::terrain_gen::Terrain;
use crate::visual::visuals;

/// 边长（点）和一个点多少格。gfx 里有同样的数。
pub const SIZE: usize = 512;
pub const TEXEL: i32 = 128;
/// 走出中心这么远就重算一张。
pub const MOVE: f64 = 8192.0;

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
