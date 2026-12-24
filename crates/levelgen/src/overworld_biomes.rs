// 照抄原版 26.3 net/minecraft/world/level/biome/OverworldBiomeBuilder.java：主世界群系的气候参数表。添加的次序也照原版，影响搜索树。

use crate::BiomeKey;
use crate::climate::{ParameterPoint, quantize};

type Span = [i64; 2];

fn span(min: f32, max: f32) -> Span {
    [quantize(min), quantize(max)]
}

fn join(a: Span, b: Span) -> Span {
    [a[0], b[1]]
}

const NONE: &str = "";
const OCEANS: [[&str; 5]; 2] = [
    ["deep_frozen_ocean", "deep_cold_ocean", "deep_ocean", "deep_lukewarm_ocean", "warm_ocean"],
    ["frozen_ocean", "cold_ocean", "ocean", "lukewarm_ocean", "warm_ocean"],
];
// 行是温度，列是湿度
const MIDDLE: [[&str; 5]; 5] = [
    ["snowy_plains", "snowy_plains", "snowy_plains", "snowy_taiga", "taiga"],
    ["plains", "plains", "forest", "taiga", "old_growth_spruce_taiga"],
    ["flower_forest", "plains", "forest", "birch_forest", "dark_forest"],
    ["savanna", "savanna", "forest", "jungle", "jungle"],
    ["desert", "desert", "desert", "desert", "desert"],
];
const MIDDLE_VARIANT: [[&str; 5]; 5] = [
    ["ice_spikes", NONE, "snowy_taiga", NONE, NONE],
    ["dappled_forest", NONE, NONE, NONE, "old_growth_pine_taiga"],
    ["sunflower_plains", NONE, NONE, "old_growth_birch_forest", NONE],
    [NONE, NONE, "plains", "sparse_jungle", "bamboo_jungle"],
    [NONE; 5],
];
const PLATEAU: [[&str; 5]; 5] = [
    ["snowy_plains", "snowy_plains", "snowy_plains", "snowy_taiga", "snowy_taiga"],
    ["meadow", "meadow", "forest", "taiga", "old_growth_spruce_taiga"],
    ["meadow", "meadow", "meadow", "meadow", "pale_garden"],
    ["savanna_plateau", "savanna_plateau", "forest", "forest", "jungle"],
    ["badlands", "badlands", "badlands", "wooded_badlands", "wooded_badlands"],
];
const PLATEAU_VARIANT: [[&str; 5]; 5] = [
    ["ice_spikes", NONE, NONE, NONE, NONE],
    ["cherry_grove", NONE, "meadow", "meadow", "old_growth_pine_taiga"],
    ["cherry_grove", "cherry_grove", "forest", "birch_forest", NONE],
    [NONE; 5],
    ["eroded_badlands", "eroded_badlands", NONE, NONE, NONE],
];
const SHATTERED: [[&str; 5]; 5] = [
    ["windswept_gravelly_hills", "windswept_gravelly_hills", "windswept_hills", "windswept_forest", "windswept_forest"],
    ["windswept_gravelly_hills", "windswept_gravelly_hills", "windswept_hills", "windswept_forest", "windswept_forest"],
    ["windswept_hills", "windswept_hills", "windswept_hills", "windswept_forest", "windswept_forest"],
    [NONE; 5],
    [NONE; 5],
];

/// 一格温度、湿度，加上怪异度的正负，决定用哪个群系。
#[derive(Clone, Copy)]
struct Pick {
    t: usize,
    h: usize,
    /// 怪异度的上界不小于 0，用变种。
    variant: bool,
}

impl Pick {
    fn or(name: &'static str, other: &'static str) -> &'static str {
        if name == NONE { other } else { name }
    }

    fn middle(self) -> &'static str {
        let base = MIDDLE[self.t][self.h];
        if self.variant { Self::or(MIDDLE_VARIANT[self.t][self.h], base) } else { base }
    }

    fn middle_or_badlands(self) -> &'static str {
        if self.t == 4 { self.badlands() } else { self.middle() }
    }

    fn middle_or_badlands_or_slope(self) -> &'static str {
        if self.t == 0 { self.slope() } else { self.middle_or_badlands() }
    }

    fn or_windswept_savanna(self, other: &'static str) -> &'static str {
        if self.t > 1 && self.h < 4 && self.variant { "windswept_savanna" } else { other }
    }

    fn shattered_coast(self) -> &'static str {
        self.or_windswept_savanna(if self.variant { self.middle() } else { self.beach() })
    }

    fn beach(self) -> &'static str {
        match self.t {
            0 => "snowy_beach",
            4 => "desert",
            _ => "beach",
        }
    }

    fn badlands(self) -> &'static str {
        match self.h {
            0 | 1 if self.variant => "eroded_badlands",
            0..=2 => "badlands",
            _ => "wooded_badlands",
        }
    }

    fn plateau(self) -> &'static str {
        let base = PLATEAU[self.t][self.h];
        if self.variant { Self::or(PLATEAU_VARIANT[self.t][self.h], base) } else { base }
    }

    fn peak(self) -> &'static str {
        match self.t {
            0..=2 if self.variant => "frozen_peaks",
            0..=2 => "jagged_peaks",
            3 => "stony_peaks",
            _ => self.badlands(),
        }
    }

    fn slope(self) -> &'static str {
        match (self.t, self.h) {
            (3.., _) => self.plateau(),
            (_, 0 | 1) => "snowy_slopes",
            _ => "grove",
        }
    }

    fn shattered(self) -> &'static str {
        Self::or(SHATTERED[self.t][self.h], self.middle())
    }
}

struct Builder {
    out: Vec<(ParameterPoint, BiomeKey)>,
    full: Span,
    temperatures: [Span; 5],
    humidities: [Span; 5],
    /// 侵蚀度分七档。
    e: [Span; 7],
    coast: Span,
    inland: Span,
    near: Span,
    mid: Span,
    far: Span,
}

pub fn parameters() -> Vec<(ParameterPoint, BiomeKey)> {
    let mut b = Builder {
        out: Vec::new(),
        full: span(-1.0, 1.0),
        temperatures: [span(-1.0, -0.45), span(-0.45, -0.15), span(-0.15, 0.2), span(0.2, 0.55), span(0.55, 1.0)],
        humidities: [span(-1.0, -0.35), span(-0.35, -0.1), span(-0.1, 0.1), span(0.1, 0.3), span(0.3, 1.0)],
        e: [span(-1.0, -0.78), span(-0.78, -0.375), span(-0.375, -0.2225), span(-0.2225, 0.05), span(0.05, 0.45), span(0.45, 0.55), span(0.55, 1.0)],
        coast: span(-0.19, -0.11),
        inland: span(-0.11, 0.55),
        near: span(-0.11, 0.03),
        mid: span(0.03, 0.3),
        far: span(0.3, 1.0),
    };
    b.off_coast();
    b.inland();
    b.underground();
    b.out
}

impl Builder {
    fn add(&mut self, t: Span, h: Span, c: Span, e: Span, depth: Span, w: Span, biome: &str) {
        self.out.push((ParameterPoint { space: [t, h, c, e, depth, w], offset: 0 }, BiomeKey::of(&format!("minecraft:{biome}"))));
    }

    fn surface(&mut self, t: Span, h: Span, c: Span, e: Span, w: Span, biome: &str) {
        self.add(t, h, c, e, span(0.0, 0.0), w, biome);
        self.add(t, h, c, e, span(1.0, 1.0), w, biome);
    }

    fn off_coast(&mut self) {
        let full = self.full;
        self.surface(full, full, span(-1.2, -1.05), full, full, "mushroom_fields");
        for (i, t) in self.temperatures.into_iter().enumerate() {
            self.surface(t, full, span(-1.05, -0.455), full, full, OCEANS[0][i]);
            self.surface(t, full, span(-0.455, -0.19), full, full, OCEANS[1][i]);
        }
    }

    fn inland(&mut self) {
        self.mid_slice(span(-1.0, -0.93333334));
        self.high_slice(span(-0.93333334, -0.7666667));
        self.peaks(span(-0.7666667, -0.56666666));
        self.high_slice(span(-0.56666666, -0.4));
        self.mid_slice(span(-0.4, -0.26666668));
        self.low_slice(span(-0.26666668, -0.05));
        self.valleys(span(-0.05, 0.05));
        self.low_slice(span(0.05, 0.26666668));
        self.mid_slice(span(0.26666668, 0.4));
        self.high_slice(span(0.4, 0.56666666));
        self.peaks(span(0.56666666, 0.7666667));
        self.high_slice(span(0.7666667, 0.93333334));
        self.mid_slice(span(0.93333334, 1.0));
    }

    /// 每格温度、湿度调一次 `f`，`f` 的 `add` 参数是（大陆性，侵蚀度，群系）。
    fn each(&mut self, w: Span, f: impl Fn(Pick, &mut dyn FnMut(Span, Span, &str))) {
        for (t, temperature) in self.temperatures.into_iter().enumerate() {
            for (h, humidity) in self.humidities.into_iter().enumerate() {
                f(Pick { t, h, variant: w[1] >= 0 }, &mut |c, e, biome| self.surface(temperature, humidity, c, e, w, biome));
            }
        }
    }

    fn peaks(&mut self, w: Span) {
        let (e, coast, near, mid, far) = (self.e, self.coast, self.near, self.mid, self.far);
        self.each(w, |p, add| {
            add(join(coast, far), e[0], p.peak());
            add(join(coast, near), e[1], p.middle_or_badlands_or_slope());
            add(join(mid, far), e[1], p.peak());
            add(join(coast, near), join(e[2], e[3]), p.middle());
            add(join(mid, far), e[2], p.plateau());
            add(mid, e[3], p.middle_or_badlands());
            add(far, e[3], p.plateau());
            add(join(coast, far), e[4], p.middle());
            add(join(coast, near), e[5], p.or_windswept_savanna(p.shattered()));
            add(join(mid, far), e[5], p.shattered());
            add(join(coast, far), e[6], p.middle());
        });
    }

    fn high_slice(&mut self, w: Span) {
        let (e, coast, near, mid, far) = (self.e, self.coast, self.near, self.mid, self.far);
        self.each(w, |p, add| {
            add(coast, join(e[0], e[1]), p.middle());
            add(near, e[0], p.slope());
            add(join(mid, far), e[0], p.peak());
            add(near, e[1], p.middle_or_badlands_or_slope());
            add(join(mid, far), e[1], p.slope());
            add(join(coast, near), join(e[2], e[3]), p.middle());
            add(join(mid, far), e[2], p.plateau());
            add(mid, e[3], p.middle_or_badlands());
            add(far, e[3], p.plateau());
            add(join(coast, far), e[4], p.middle());
            add(join(coast, near), e[5], p.or_windswept_savanna(p.middle()));
            add(join(mid, far), e[5], p.shattered());
            add(join(coast, far), e[6], p.middle());
        });
    }

    /// 中、低两层开头都有的石岸和沼泽。
    fn shore_and_swamps(&mut self, w: Span) {
        let (full, t, e) = (self.full, self.temperatures, self.e);
        self.surface(full, full, self.coast, join(e[0], e[2]), w, "stony_shore");
        self.surface(join(t[1], t[2]), full, join(self.near, self.far), e[6], w, "swamp");
        self.surface(join(t[3], t[4]), full, join(self.near, self.far), e[6], w, "mangrove_swamp");
    }

    fn mid_slice(&mut self, w: Span) {
        self.shore_and_swamps(w);
        let (e, coast, near, mid, far) = (self.e, self.coast, self.near, self.mid, self.far);
        self.each(w, |p, add| {
            add(join(near, far), e[0], p.slope());
            add(join(near, mid), e[1], p.middle_or_badlands_or_slope());
            add(far, e[1], if p.t == 0 { p.slope() } else { p.plateau() });
            add(near, e[2], p.middle());
            add(mid, e[2], p.middle_or_badlands());
            add(far, e[2], p.plateau());
            add(join(coast, near), e[3], p.middle());
            add(join(mid, far), e[3], p.middle_or_badlands());
            if p.variant {
                add(join(coast, far), e[4], p.middle());
            } else {
                add(coast, e[4], p.beach());
                add(join(near, far), e[4], p.middle());
            }
            add(coast, e[5], p.shattered_coast());
            add(near, e[5], p.or_windswept_savanna(p.middle()));
            add(join(mid, far), e[5], p.shattered());
            add(coast, e[6], if p.variant { p.middle() } else { p.beach() });
            if p.t == 0 {
                add(join(near, far), e[6], p.middle());
            }
        });
    }

    fn low_slice(&mut self, w: Span) {
        self.shore_and_swamps(w);
        let (e, coast, near, mid, far) = (self.e, self.coast, self.near, self.mid, self.far);
        self.each(w, |p, add| {
            add(near, join(e[0], e[1]), p.middle_or_badlands());
            add(join(mid, far), join(e[0], e[1]), p.middle_or_badlands_or_slope());
            add(near, join(e[2], e[3]), p.middle());
            add(join(mid, far), join(e[2], e[3]), p.middle_or_badlands());
            add(coast, join(e[3], e[4]), p.beach());
            add(join(near, far), e[4], p.middle());
            add(coast, e[5], p.shattered_coast());
            add(near, e[5], p.or_windswept_savanna(p.middle()));
            add(join(mid, far), e[5], p.middle());
            add(coast, e[6], p.beach());
            if p.t == 0 {
                add(join(near, far), e[6], p.middle());
            }
        });
    }

    fn valleys(&mut self, w: Span) {
        let (full, t, e) = (self.full, self.temperatures, self.e);
        let (coast, near, mid, far) = (self.coast, self.near, self.mid, self.far);
        let (frozen, unfrozen) = (t[0], join(t[1], t[4]));
        let below = w[1] < 0;
        self.surface(frozen, full, coast, join(e[0], e[1]), w, if below { "stony_shore" } else { "frozen_river" });
        self.surface(unfrozen, full, coast, join(e[0], e[1]), w, if below { "stony_shore" } else { "river" });
        for (c, e) in [(near, join(e[0], e[1])), (join(coast, far), join(e[2], e[5])), (coast, e[6])] {
            self.surface(frozen, full, c, e, w, "frozen_river");
            self.surface(unfrozen, full, c, e, w, "river");
        }
        let inland = join(self.inland, far);
        self.surface(join(t[1], t[2]), full, inland, e[6], w, "swamp");
        self.surface(join(t[3], t[4]), full, inland, e[6], w, "mangrove_swamp");
        self.surface(frozen, full, inland, e[6], w, "frozen_river");
        self.each(w, |p, add| add(join(mid, far), join(e[0], e[1]), p.middle_or_badlands()));
    }

    fn underground(&mut self) {
        let (full, e, depth) = (self.full, self.e, span(0.2, 0.9));
        self.add(full, full, span(0.8, 1.0), full, depth, full, "dripstone_caves");
        self.add(full, span(0.7, 1.0), full, full, depth, full, "lush_caves");
        self.add(full, full, join(self.coast, self.inland), join(e[5], e[6]), depth, span(-1.1, -0.85), "sulfur_caves");
        self.add(full, full, full, join(e[0], e[1]), span(1.1, 1.1), full, "deep_dark");
    }
}
