//! 原版世界的远景：地面上的树、雪和冰（openspec 变更 terrain-features，design.md D7）。
//!
//! 一格不到 4 格宽的和真正生成的列一样；更宽的按地表的群系查 [`TREES`]，疏密和高度是量出来的。

use super::NoiseBasedChunkGenerator;
use crate::blocks::flag;
use crate::lod::{Crown, is_leaf};
use crate::terrain_gen::Ground;
use crate::trees::hash01;
use crate::{AIR, BlockId, Column, reg};
use levelgen::BiomeKey;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

/// 每个群系的树冠：(群系, 盖住地面的比例, 树冠顶平均比地面或水面高多少格, 最多的方块)。没写的盖住不到百分之一，不画。
/// `cargo run --release -p world --bin bench_worldgen -- <官方 jar> crowns` 量出来的（种子 12345，每种 32 个区块）。
const TREES: &[(&str, f32, f32, &str)] = &[
    ("bamboo_jungle", 0.41, 12.9, "jungle_leaves"), // 最多的是贴地的橡树叶丛，远处看到的是丛林树
    ("birch_forest", 0.45, 5.6, "birch_leaves"),
    ("cherry_grove", 0.38, 9.2, "cherry_leaves"),
    ("dappled_forest", 0.57, 9.0, "orange_poplar_leaves"),
    ("dark_forest", 0.74, 8.2, "dark_oak_leaves"),
    ("flower_forest", 0.43, 6.1, "oak_leaves"),
    ("forest", 0.45, 5.6, "oak_leaves"),
    ("grove", 0.41, 6.7, "spruce_leaves"),
    ("ice_spikes", 0.20, 5.3, "packed_ice"),
    ("jungle", 0.86, 10.2, "jungle_leaves"),
    ("mangrove_swamp", 0.66, 13.8, "mangrove_leaves"),
    ("mushroom_fields", 0.10, 6.3, "brown_mushroom_block"),
    ("old_growth_birch_forest", 0.47, 7.4, "birch_leaves"),
    ("old_growth_pine_taiga", 0.51, 10.2, "spruce_leaves"),
    ("old_growth_spruce_taiga", 0.56, 10.7, "spruce_leaves"),
    ("pale_garden", 0.83, 8.5, "pale_oak_leaves"),
    ("savanna", 0.15, 6.9, "acacia_leaves"),
    ("savanna_plateau", 0.13, 7.0, "acacia_leaves"),
    ("snowy_taiga", 0.53, 6.4, "spruce_leaves"),
    ("sparse_jungle", 0.17, 5.1, "oak_leaves"),
    ("swamp", 0.28, 6.0, "oak_leaves"),
    ("taiga", 0.54, 6.6, "spruce_leaves"),
    ("windswept_forest", 0.21, 5.4, "spruce_leaves"),
    ("windswept_savanna", 0.04, 7.7, "acacia_leaves"),
    ("wooded_badlands", 0.09, 4.6, "oak_leaves"),
];

struct Tree {
    share: f32,
    height: f32,
    leaf: BlockId,
}

fn tree(b: BiomeKey) -> Option<&'static Tree> {
    static ALL: LazyLock<HashMap<BiomeKey, Tree>> = LazyLock::new(|| {
        let tree = |&(name, share, height, leaf): &(&str, f32, f32, &str)| {
            (BiomeKey::of(&format!("minecraft:{name}")), Tree { share, height, leaf: reg().default_of(leaf).expect("表里的树叶都是引擎有的方块") })
        };
        TREES.iter().map(tree).collect()
    });
    ALL.get(&b)
}

/// 一格比这宽时，稀稀拉拉的树就看不见了，不画（真实地球的远景也这样）。
const SPARSE: (i32, f32) = (8, 0.3);

/// 一个区块装饰完的地面和上面的东西。
pub(super) struct Top {
    ground: [Ground; 256],
    crowns: [Crown; 256],
}

/// 远景画得出来的方块：整格的，或者树叶。
fn seen(id: BlockId) -> bool {
    id != AIR && (reg().state(id).flag(flag::SOLID_RENDER) || is_leaf(id))
}

fn snow_block() -> BlockId {
    static ID: LazyLock<BlockId> = LazyLock::new(|| reg().default_of("snow_block").expect("引擎有雪块"));
    *ID
}

fn ice() -> BlockId {
    static ID: LazyLock<BlockId> = LazyLock::new(|| reg().default_of("ice").expect("引擎有冰"));
    *ID
}

/// 装饰完的一格地面；`g` 是装饰以前的。
fn ground(col: &Column, x: usize, z: usize, g: &Ground) -> Ground {
    if g.water > g.top {
        let id = col.get(x, g.water, z);
        // 结了冰的水面当成地面
        return if seen(id) { Ground { top: g.water, id, fill: id, water: -1, ..*g } } else { Ground { id: col.get(x, g.top, z), ..*g } };
    }
    let mut top = g.top;
    while top > col.height.min_y() && !seen(col.get(x, top, z)) && reg().state(col.get(x, top, z)).fluid == 0 {
        top -= 1;
    }
    let id = if reg().block(col.get(x, top + 1, z)).name == "snow" { snow_block() } else { col.get(x, top, z) };
    Ground { top, id, ..*g }
}

/// 地面（或水面）以上从 `high` 往下看到的第一片东西。
fn crown(col: &Column, x: usize, z: usize, g: &Ground, high: i32) -> Crown {
    let floor = g.top.max(g.water);
    let Some(hi) = (floor + 1..=high).rev().find(|&y| seen(col.get(x, y, z))) else { return Crown::NONE };
    let leaf = col.get(x, hi, z);
    let mut lo = hi;
    while lo - 1 > floor && seen(col.get(x, lo - 1, z)) && is_leaf(col.get(x, lo - 1, z)) == is_leaf(leaf) {
        lo -= 1;
    }
    let below = col.get(x, lo - 1, z);
    Crown { lo, hi, leaf, trunk: if lo - 1 > floor && seen(below) { below } else { AIR } }
}

impl NoiseBasedChunkGenerator {
    fn top(&self, cx: i32, cz: i32) -> Arc<Top> {
        use crate::generator::ChunkGenerator;
        self.far.get(cx, cz, || {
            // 没去过的列，附近有结构的照有结构的一层画（openspec 变更 terrain-structures，design.md D6）
            let col = match self.layer(cx, cz, 3) {
                Some(s) => Arc::new(self.decorated_on(cx, cz, 0, Some(s))),
                None => self.column(cx, cz, 0).expect("原版地形不用等数据"),
            };
            let before = self.tops(cx, cz);
            let high = col.sections.iter().rposition(|s| s.is_some()).map_or(col.height.min_y(), |i| col.height.section_y(i) * 16 + 15);
            let ground = std::array::from_fn(|i| ground(&col, i & 15, i >> 4, &before.ground[i]));
            Top { crowns: std::array::from_fn(|i| crown(&col, i & 15, i >> 4, &ground[i], high)), ground }
        })
    }

    pub(super) fn cover_of(&self, x0: i32, z0: i32, step: i32, n: usize, ground: &mut [Ground]) -> Vec<Crown> {
        profile::zone!("vanilla_cover");
        let mut crowns = vec![Crown::NONE; n * n];
        let at = |i: usize| (x0 + (i % n) as i32 * step + step / 2, z0 + (i / n) as i32 * step + step / 2);
        if step < 4 {
            let mut last: Option<((i32, i32), Arc<Top>)> = None;
            for i in 0..n * n {
                let (x, z) = at(i);
                let c = (x >> 4, z >> 4);
                if last.as_ref().is_none_or(|l| l.0 != c) {
                    last = Some((c, self.top(c.0, c.1)));
                }
                let (top, k) = (&last.as_ref().unwrap().1, ((z & 15) << 4 | x & 15) as usize);
                (ground[i], crowns[i]) = (top.ground[k], top.crowns[k]);
            }
            return crowns;
        }
        let (x, z) = at(0);
        let biomes = self.noise.surface_biomes(x & !3, z & !3, step, n, n);
        for (i, g) in ground.iter_mut().enumerate() {
            let (x, z) = at(i);
            // 去过的旧区块没有地物
            if !self.grown(x >> 4, z >> 4) {
                continue;
            }
            let wet = g.water > g.top;
            let floor = g.top.max(g.water);
            if self.biomes.freezes(biomes[i], x, if wet { g.water } else { g.top + 1 }, z) {
                *g = if wet { Ground { top: g.water, id: ice(), fill: ice(), water: -1, ..*g } } else { Ground { id: snow_block(), ..*g } };
            }
            let Some(t) = tree(biomes[i]) else { continue };
            // 四格一簇，一样高：连成整片画，边少
            let (bx, bz) = (x.div_euclid(step * 2), z.div_euclid(step * 2));
            if step > SPARSE.0 && t.share < SPARSE.1 || hash01(bx, bz, 311) >= t.share {
                continue;
            }
            let hi = floor + (t.height * (0.75 + 0.5 * hash01(bx, bz, 312))).round().max(1.0) as i32;
            crowns[i] = Crown { lo: floor + 1, hi, leaf: t.leaf, trunk: AIR };
        }
        crowns
    }
}
