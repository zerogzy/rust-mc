//! 真实地球按气候取的草、树叶颜色，和烘焙贴图时用的取法（`assets::grass_color`）逐个相同（openspec 变更 earth-mod，design.md D7）。

use assets::{Rgba, grass_color};
use world::real_earth::koppen::{KOPPEN, vegetation};
use world::real_earth::tint::plants;

#[test]
fn koppen_plants_match_the_colormap() {
    // 每个点都不一样的假颜色图，取错一行一列都看得出来
    let map = |blue: u8| Rgba { width: 256, height: 256, pixels: (0..256 * 256).flat_map(|i| [(i % 256) as u8, (i / 256) as u8, blue, 255]).collect() };
    let maps = [map(7), map(200)];
    let packed = [0, 1].map(|i| maps[i].pixels.chunks_exact(4).map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect());
    let got = plants(&packed);
    assert_eq!(got.len(), KOPPEN.len());
    for (code, got) in KOPPEN.iter().zip(got) {
        let (t, d) = vegetation(code);
        let want = [0, 1].map(|i| {
            let [r, g, b] = grass_color(&maps[i], t, d);
            r as u32 | (g as u32) << 8 | (b as u32) << 16
        });
        assert_eq!(got, want, "气候 {code}");
    }
    assert!(plants(&Default::default()).is_empty(), "没有颜色图时用平原的颜色");
}
