//! 矿。矿脉的形状、大小、数量照原版 OreFeature / OrePlacements，只有两处不同：
//! - 深浅按离地面多深算，不按绝对高度：原版 y 63 → −64 对应这里从地面往下 127 格（地面不够高就压缩到基岩），
//!   再深的都和最深处一样。高山表层另有煤、铁、绿宝石。
//! - 每个区段的矿脉只由坐标决定，随时能单独算：没挖到的地底一直共用那份纯石头，挖到附近才把矿放进去（`fill`）。

use modapi::generator::{BandOres, Column, SECTIONS_PER_COLUMN, STONE, WORLD_HEIGHT, idx};
use modapi::{BlockId, DVec3, IVec3, reg};
use std::sync::{Arc, LazyLock};

/// 交给 [`modapi::generator::BandFeatures`] 的那份。
pub struct Ores;

impl BandOres for Ores {
    fn rows_of(&self, placed: &str) -> u64 {
        rows_of(placed)
    }
    fn fill(&self, col: &mut Column, cx: i32, cz: i32, seed: u64, tops: &[i16; 9], which: u128, off: &[u64; 9]) {
        fill_without(col, cx, cz, seed, tops, which, off);
    }
}

/// 原版海平面到基岩多厚。
const SPAN: f32 = 127.0;
/// 从多高的地面起算山，多高算足。
const HILL: f32 = 250.0;
const PEAK: f32 = 600.0;

/// 沿高度怎么分布（原版的 y）。
#[derive(Clone, Copy)]
enum Spread {
    Even(f32, f32),
    /// 中间最多，往两头减到 0。
    Tent(f32, f32),
    /// 高山离地面这么深以内，每格多少条。
    Hill(f32),
}
use Spread::*;

struct Kind {
    id: BlockId,
    size: u32,
    /// 每区块几条（高山的：每格高几条）。
    count: f32,
    spread: Spread,
    /// `ROWS` 的第几行（按位）。
    row: u64,
}

impl Kind {
    /// 最密的地方每格高有几条。
    fn peak(&self) -> f32 {
        match self.spread {
            Even(a, b) => self.count / (b - a + 1.0),
            Tent(a, b) => self.count * 2.0 / (b - a),
            Hill(_) => self.count,
        }
    }

    /// 相对最密处的几成。v = 折算成原版的 y，depth = 离地面，hill = 多像高山。
    fn share(&self, v: f32, depth: f32, hill: f32) -> f32 {
        match self.spread {
            Even(a, b) => (a..=b).contains(&v) as u8 as f32,
            Tent(a, b) => (1.0 - (v - (a + b) / 2.0).abs() / ((b - a) / 2.0)).max(0.0),
            Hill(d) => if depth < d { hill } else { 0.0 },
        }
    }
}

/// 放哪些矿：(对应的原版放置地物, 方块, 大小, 每区块几条, 分布)。模组可以按原版的放置名去掉（`neoforge:remove_features`）；
/// 沉浸工程、通用机械的没有原版名，去不掉；那两个模组搬出底层时，它们的行跟着走。去掉的按行号记在 u64 里，不能超过 64 行。
const ROWS: &[(&str, &str, u32, f32, Spread)] = &[
    ("minecraft:ore_coal_lower", "coal_ore", 17, 20.0, Tent(0.0, 192.0)),
    ("minecraft:ore_coal_upper", "coal_ore", 17, 0.16, Hill(80.0)),
    ("minecraft:ore_iron_middle", "iron_ore", 9, 10.0, Tent(-24.0, 56.0)),
    ("minecraft:ore_iron_small", "iron_ore", 4, 10.0, Even(-64.0, 72.0)),
    ("minecraft:ore_iron_upper", "iron_ore", 9, 0.3, Hill(80.0)),
    ("minecraft:ore_copper", "copper_ore", 10, 16.0, Tent(-16.0, 112.0)),
    ("minecraft:ore_gold", "gold_ore", 9, 4.0, Tent(-64.0, 32.0)),
    ("minecraft:ore_gold_lower", "gold_ore", 9, 0.5, Even(-64.0, -48.0)),
    ("minecraft:ore_redstone", "redstone_ore", 8, 4.0, Even(-64.0, 15.0)),
    ("minecraft:ore_redstone_lower", "redstone_ore", 8, 8.0, Tent(-96.0, -32.0)),
    ("minecraft:ore_lapis", "lapis_ore", 7, 2.0, Tent(-32.0, 32.0)),
    ("minecraft:ore_lapis_buried", "lapis_ore", 7, 4.0, Even(-64.0, 64.0)),
    ("minecraft:ore_diamond", "diamond_ore", 4, 7.0, Tent(-144.0, 16.0)),
    ("minecraft:ore_diamond_medium", "diamond_ore", 8, 2.0, Even(-64.0, -4.0)),
    ("minecraft:ore_diamond_large", "diamond_ore", 12, 1.0 / 9.0, Tent(-144.0, 16.0)),
    ("minecraft:ore_diamond_buried", "diamond_ore", 8, 4.0, Tent(-144.0, 16.0)),
    ("minecraft:ore_emerald", "emerald_ore", 3, 0.2, Hill(160.0)),
    // 沉浸工程（IEServerConfig.Ores.VeinType 的默认值；不管露没露在空气里）
    ("", "ore_aluminum", 6, 16.0, Tent(32.0, 112.0)),
    ("", "ore_lead", 8, 12.0, Tent(-32.0, 80.0)),
    ("", "ore_silver", 9, 10.0, Tent(-48.0, 32.0)),
    ("", "ore_nickel", 5, 7.0, Even(-64.0, 24.0)),
    ("", "ore_nickel", 6, 11.0, Tent(-120.0, -8.0)),
    ("", "ore_uranium", 4, 9.0, Tent(-64.0, -16.0)),
    // 通用机械（OreType 的默认值）。锇矿上层原版在 y 72 到顶、每区块 65 条：按高山表层算，平均每格高 0.24 条
    ("", "tin_ore", 4, 14.0, Tent(-20.0, 94.0)),
    ("", "tin_ore", 9, 12.0, Tent(-32.0, 72.0)),
    ("", "osmium_ore", 7, 0.24, Hill(160.0)),
    ("", "osmium_ore", 9, 6.0, Tent(-32.0, 56.0)),
    ("", "osmium_ore", 4, 8.0, Even(-64.0, 64.0)),
    ("", "uranium_ore", 4, 4.0, Tent(-64.0, 8.0)),
    ("", "uranium_ore", 9, 7.0, Tent(-88.0, -8.0)),
    ("", "fluorite_ore", 5, 5.0, Even(-64.0, 23.0)),
    ("", "fluorite_ore", 13, 3.0, Tent(-64.0, 4.0)),
    ("", "lead_ore", 9, 8.0, Tent(-88.0, 64.0)),
];
const _: () = assert!(ROWS.len() <= 64);

static KINDS: LazyLock<Vec<Kind>> = LazyLock::new(|| {
    ROWS.iter().enumerate().filter_map(|(i, &(_, n, size, count, spread))| Some(Kind { id: reg().default_of(n)?, size, count, spread, row: 1 << i })).collect()
});

/// 原版放置地物 `placed` 对应哪几行（按位）；没有的是 0。
fn rows_of(placed: &str) -> u64 {
    ROWS.iter().enumerate().filter(|(_, r)| !r.0.is_empty() && r.0 == placed).fold(0, |m, (i, _)| m | 1 << i)
}

/// splitmix64。
struct Rng(u64);

impl Rng {
    fn at(seed: u64, c: IVec3) -> Self {
        let mut r = Self(seed ^ (c.x as u32 as u64) << 32 ^ c.z as u32 as u64);
        Self(r.next() ^ (c.y as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ self.0 >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

struct Vein {
    id: BlockId,
    size: u32,
    at: IVec3,
    /// 这条脉自己的随机数。
    seed: u64,
}

/// 中心落在这个区段里的矿脉。top = 那一列的地面，off = 去掉的几行（随机数照样取，别的矿不变）。
fn veins(seed: u64, c: IVec3, top: i32, off: u64, out: &mut Vec<Vein>) {
    let y0 = c.y * 16;
    if y0 > top {
        return;
    }
    let mut r = Rng::at(seed, c);
    let squeeze = SPAN / (top as f32).clamp(1.0, SPAN);
    let hill = ((top as f32 - HILL) / (PEAK - HILL)).clamp(0.0, 1.0);
    for k in KINDS.iter() {
        // 地层压薄了就密一点，一共还是那么多；太薄的（深海底）不补满
        let n = k.peak() * 16.0 * squeeze.min(2.0);
        for _ in 0..n as u32 + (r.f() < n.fract()) as u32 {
            let b = r.next();
            let at = IVec3::new(c.x * 16 + (b & 15) as i32, y0 + (b >> 4 & 15) as i32, c.z * 16 + (b >> 8 & 15) as i32);
            let depth = (top - at.y) as f32;
            let v = (63.0 - depth * squeeze).max(-64.0);
            let keep = r.f() < k.share(v, depth, hill);
            if depth >= 0.0 && at.y > 0 && keep && k.row & off == 0 {
                out.push(Vein { id: k.id, size: k.size, at, seed: b });
            }
        }
    }
}

/// OreFeature.doPlace：一串大小不一的球排成一条斜线。
fn lay(v: &Vein, mut put: impl FnMut(IVec3)) {
    let mut r = Rng(v.seed);
    let n = v.size as f32;
    let dir = r.f() as f64 * std::f64::consts::PI;
    let side = DVec3::new(libm::sin(dir), 0.0, libm::cos(dir)) * (n / 8.0) as f64;
    let mut tilt = || (r.next() % 3) as f64 - 2.0;
    let (a, b) = (v.at.as_dvec3() + side + DVec3::Y * tilt(), v.at.as_dvec3() - side + DVec3::Y * tilt());
    for i in 0..v.size {
        let t = i as f32 / n;
        let c = a.lerp(b, t as f64);
        let rad = ((libm::sinf(std::f32::consts::PI * t) + 1.0) * r.f() * n / 16.0 + 1.0) as f64 / 2.0;
        let (lo, hi) = ((c - rad).floor().as_ivec3(), (c + rad).floor().as_ivec3());
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    let p = IVec3::new(x, y, z);
                    if (p.as_dvec3() + 0.5 - c).length_squared() < rad * rad {
                        put(p);
                    }
                }
            }
        }
    }
}

/// 把矿放进这些区段（按位）。tops = 3×3 列的地面高度，off = 这 9 列里模组去掉了哪几行（[`rows_of`]）。放过的区段不再是共用的那份。
fn fill_without(col: &mut Column, cx: i32, cz: i32, seed: u64, tops: &[i16; 9], which: u128, off: &[u64; 9]) {
    if which == 0 {
        return;
    }
    for sy in (0..SECTIONS_PER_COLUMN).filter(|&sy| which >> sy & 1 != 0) {
        if let Some(s) = &mut col.sections[sy] {
            *s = Arc::new((**s).clone());
        }
    }
    // 矿脉最多伸出去 5 格，看四周一圈的区段就够
    let mut list = Vec::new();
    let near = which | which << 1 | which >> 1;
    for (i, &top) in tops.iter().enumerate() {
        let (x, z) = (cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1);
        for sy in (0..SECTIONS_PER_COLUMN as i32).filter(|&sy| near >> sy & 1 != 0) {
            veins(seed, IVec3::new(x, sy, z), top as i32, off[i], &mut list);
        }
    }
    let o = IVec3::new(cx * 16, 0, cz * 16);
    for v in &list {
        let q = v.at - o;
        if q.x < -6 || q.x > 21 || q.z < -6 || q.z > 21 {
            continue;
        }
        lay(v, |p| {
            let q = p - o;
            if (q.x | q.z) & !15 != 0 || !(0..WORLD_HEIGHT).contains(&q.y) || which >> (q.y >> 4) & 1 == 0 {
                return;
            }
            if let Some(s) = &mut col.sections[(q.y >> 4) as usize] {
                let i = idx(q.x as usize, (q.y & 15) as usize, q.z as usize);
                if s[i] == STONE {
                    Arc::make_mut(s).set(i, v.id);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn fill(col: &mut Column, cx: i32, cz: i32, seed: u64, tops: &[i16; 9], which: u128) {
        fill_without(col, cx, cz, seed, tops, which, &[0; 9]);
    }

    fn solid(top: i32) -> Column {
        let mut c = Column::empty();
        for s in &mut c.sections[..(top >> 4) as usize] {
            *s = Some(Arc::new(world::section::Section::filled(STONE)));
        }
        c
    }

    /// 单独算一个区段和整列一起算，结果必须一样；顺便数各种矿有多少、在多深。
    #[test]
    fn same_either_way_and_vanilla_amounts() {
        let top = 127;
        let tops = [top as i16; 9];
        let all = (1u128 << 8) - 1;
        let mut count: HashMap<&str, (u32, i64)> = HashMap::new();
        for c in 0..256 {
            let (cx, cz) = (c % 16, c / 16 - 8);
            let (mut a, mut b) = (solid(128), solid(128));
            fill(&mut a, cx, cz, 7, &tops, all);
            for sy in [3, 0, 7, 1, 2, 6, 5, 4] {
                fill(&mut b, cx, cz, 7, &tops, 1 << sy);
            }
            for sy in 0..8 {
                assert!(a.sections[sy] == b.sections[sy]);
                for (i, &id) in a.sections[sy].as_ref().unwrap().iter().enumerate() {
                    if id != STONE {
                        let e = count.entry(reg().block(id).name).or_default();
                        e.0 += 1;
                        e.1 += (sy * 16 + (i >> 8)) as i64;
                    }
                }
            }
        }
        let per = |n: &str| count[n].0 as f32 / 256.0;
        let mut t: Vec<_> = count.iter().map(|(n, c)| (*n, c.0 as f32 / 256.0, c.1 / c.0 as i64)).collect();
        t.sort_by_key(|t| t.2);
        println!("每区块几个、平均 y：{t:?}");
        assert!(per("coal_ore") > per("iron_ore") && per("iron_ore") > per("redstone_ore") && per("redstone_ore") > per("diamond_ore"));
        assert!((15.0..45.0).contains(&per("diamond_ore")));
        assert!(!count.contains_key("emerald_ore"));
    }

    /// 规格 mod-worldgen「不装模组时不变」：没有地物表时，矿和加地物以前的代码放得逐格一样。
    /// 常量是在提交 ef5d90b（还没改矿的代码）上算出来的；按方块名字算，编号变了不影响。
    #[test]
    fn unchanged_without_mods() {
        let mut h = 0xCBF2_9CE4_8422_2325u64;
        for c in 0..64i32 {
            // 深海底、正好一份、有深处、高山各 16 列，旁边的列高低不一
            let top = [30, 127, 400, 900][c as usize & 3];
            let tops: [i16; 9] = std::array::from_fn(|i| (top + i as i32 * 3) as i16);
            let mut col = solid(top);
            fill(&mut col, c * 5 - 100, 40 - c, 0x5EED, &tops, (1u128 << (top >> 4)) - 1);
            for s in col.sections.iter().flatten() {
                for &id in s.iter() {
                    for b in reg().block(id).name.bytes() {
                        h = (h ^ b as u64).wrapping_mul(0x100_0000_01B3);
                    }
                }
            }
        }
        assert_eq!(h, 14962788145714475026, "矿和加地物以前不一样了");
    }

    #[test]
    fn mountains_have_emeralds() {
        let mut c = solid(800);
        fill(&mut c, 3, 4, 7, &[799; 9], 0b111 << 47);
        let has = |n: &str| c.sections[47..50].iter().flatten().flat_map(|s| s.iter()).any(|&b| reg().block(b).name == n);
        assert!(has("emerald_ore") && has("coal_ore") && has("iron_ore"));
        let t = std::time::Instant::now();
        for i in 0..200 {
            fill(&mut solid(64), i, 0, 7, &[60; 9], 0b1000);
        }
        println!("一个区段 {:?}", t.elapsed() / 200);
    }
}
