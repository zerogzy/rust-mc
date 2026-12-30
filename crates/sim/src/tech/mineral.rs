//! 矿脉（ExcavatorHandler / MineralVein / MineralWorldInfo / MineralMix）。
//!
//! 原版在区块生成时每个区块试一次：PerlinSimplexNoise(LegacyRandomSource(1309), [0]) 在 16×16 列里找最大的 |噪声|，
//! 超过 0.9 就在那一列放一条半径 12..43 的矿脉（和已有的相交就不放），矿种按权重从这里的生物群系允许的 MineralMix 里挑。
//! 这里不在生成时做，改成有人问（挖掘机、取样钻）时把附近 ±3 个区块补上，记在 Level 里（存档）。
//! 生物群系按 world::terrain_gen::biome 近似。

use crate::item::Stack;
use crate::level::{Level, View};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;
use world::blocks::Lcg;
use world::terrain_gen::biome;

/// IEServerConfig.MACHINES：excavator_yield / initial_depletion / theshold。
pub const YIELD: i32 = 38400;
pub const INITIAL_DEPLETION: f64 = 0.2;
pub const THRESHOLD: f64 = 0.9;

// ---------------- 噪声（SimplexNoise / PerlinSimplexNoise，1.21.1） ----------------

const GRADIENT: [[i32; 3]; 16] = [
    [1, 1, 0], [-1, 1, 0], [1, -1, 0], [-1, -1, 0], [1, 0, 1], [-1, 0, 1], [1, 0, -1], [-1, 0, -1],
    [0, 1, 1], [0, -1, 1], [0, 1, -1], [0, -1, -1], [1, 1, 0], [0, -1, 1], [-1, 1, 0], [0, -1, -1],
];

pub(crate) struct Simplex {
    p: [i32; 256],
    xo: f64,
    yo: f64,
}

pub(crate) fn next_double(r: &mut Lcg) -> f64 {
    let a = r.next_bits(26) as i64;
    let b = r.next_bits(27) as i64;
    ((a << 27) + b) as f64 * (1.0 / (1u64 << 53) as f64)
}

impl Simplex {
    pub(crate) fn new(r: &mut Lcg) -> Self {
        let xo = next_double(r) * 256.0;
        let yo = next_double(r) * 256.0;
        let _zo = next_double(r) * 256.0;
        let mut p: [i32; 256] = std::array::from_fn(|i| i as i32);
        for l in 0..256 {
            let j = r.next_int(256 - l as i32) as usize;
            p.swap(l, j + l);
        }
        Self { p, xo, yo }
    }

    fn perm(&self, i: i32) -> i32 {
        self.p[(i & 0xFF) as usize]
    }

    fn corner(g: i32, x: f64, y: f64) -> f64 {
        let t = 0.5 - x * x - y * y;
        if t < 0.0 {
            return 0.0;
        }
        let t = t * t;
        let gr = GRADIENT[g as usize];
        t * t * (gr[0] as f64 * x + gr[1] as f64 * y)
    }

    pub(crate) fn get(&self, x: f64, y: f64) -> f64 {
        let sqrt3 = 3f64.sqrt();
        let f2 = 0.5 * (sqrt3 - 1.0);
        let g2 = (3.0 - sqrt3) / 6.0;
        let s = (x + y) * f2;
        let i = (x + s).floor() as i32;
        let j = (y + s).floor() as i32;
        let t = (i + j) as f64 * g2;
        let x0 = x - (i as f64 - t);
        let y0 = y - (j as f64 - t);
        let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
        let x1 = x0 - i1 as f64 + g2;
        let y1 = y0 - j1 as f64 + g2;
        let x2 = x0 - 1.0 + 2.0 * g2;
        let y2 = y0 - 1.0 + 2.0 * g2;
        let ii = i & 0xFF;
        let jj = j & 0xFF;
        let g0 = self.perm(ii + self.perm(jj)) % 12;
        let g1 = self.perm(ii + i1 + self.perm(jj + j1)) % 12;
        let gg = self.perm(ii + 1 + self.perm(jj + 1)) % 12;
        70.0 * (Self::corner(g0, x0, y0) + Self::corner(g1, x1, y1) + Self::corner(gg, x2, y2))
    }
}

/// PerlinSimplexNoise(LegacyRandomSource(1309), [0])：只有一层，getValue(x, z, true) = 那层带偏移的值。
static NOISE: LazyLock<Simplex> = LazyLock::new(|| Simplex::new(&mut Lcg::new(1309)));

pub fn noise(x: f64, z: f64) -> f64 {
    let n = &*NOISE;
    n.get(x + n.xo, z + n.yo)
}

// ---------------- 矿种（MineralMix） ----------------

pub struct Mineral {
    /// 配方名（"mineral/iron"）。
    pub id: String,
    /// (东西, 几率)，几率已经按总和归一。
    pub ores: Vec<(Stack, f32)>,
    pub spoils: Vec<(Stack, f32)>,
    pub weight: i32,
    pub fail: f32,
    /// 每一条都要满足；一条里任一个标签就行。
    preds: Vec<u16>,
    pub background: String,
}

/// 生物群系标签 → world::terrain_gen::biome 的位；u16::MAX = 主世界哪儿都算，0 = 这里没有。
pub(crate) fn tag_bits(t: &str) -> u16 {
    use biome::*;
    match t {
        "minecraft:is_overworld" => u16::MAX,
        "minecraft:is_river" => RIVER,
        "minecraft:is_ocean" => OCEAN,
        "c:is_swamp" => SWAMP,
        "minecraft:is_mountain" => MOUNTAIN,
        "minecraft:is_badlands" => BADLANDS,
        "minecraft:is_taiga" => TAIGA,
        "immersiveengineering:generate_hardened_clay_pan" => CLAY_PAN,
        "immersiveengineering:generate_ancient_seabed" => SWAMP | BEACH | WARM_OCEAN,
        _ => 0,
    }
}

fn chances(v: &Value) -> Vec<(Stack, f32)> {
    let l: Vec<(Stack, f32)> = v.as_array().into_iter().flatten().filter_map(|e| Some((super::recipe::out(&e["output"])?, e["chance"].as_f64()? as f32))).collect();
    let total: f64 = l.iter().map(|x| x.1 as f64).sum();
    l.into_iter().map(|(s, c)| (s, (c as f64 / total) as f32)).collect()
}

pub static MINERALS: LazyLock<Vec<Mineral>> = LazyLock::new(|| {
    super::recipe::raw("immersiveengineering:mineral_mix")
        .iter()
        .map(|v| Mineral {
            id: v["_id"].as_str().unwrap_or("").to_string(),
            ores: chances(&v["ores"]),
            spoils: chances(&v["spoils"]),
            weight: v["weight"].as_i64().unwrap_or(0) as i32,
            fail: v["fail_chance"].as_f64().unwrap_or(0.0) as f32,
            preds: v["biome_predicates"].as_array().into_iter().flatten().map(|p| p.as_array().into_iter().flatten().filter_map(|t| t.as_str()).fold(0, |a, t| a | tag_bits(t))).collect(),
            background: v["sample_background"].as_str().unwrap_or("minecraft:stone").trim_start_matches("minecraft:").to_string(),
        })
        .collect()
});

pub fn mineral(id: &str) -> Option<&'static Mineral> {
    MINERALS.iter().find(|m| m.id == id)
}

/// 翻译键（MineralMix.getTranslationKey）。
pub fn mineral_key(id: &str) -> String {
    format!("desc.immersiveengineering.info.mineral.{}", id.rsplit('/').next().unwrap_or(id))
}

impl Mineral {
    /// validBiome：没有条件 = 哪儿都行。
    fn valid(&self, tags: u16) -> bool {
        self.preds.iter().all(|&p| p & tags != 0 || p == u16::MAX)
    }

    fn pick(l: &[(Stack, f32)], mut r: f32) -> Option<Stack> {
        for (s, c) in l {
            if *c >= 0.0 {
                r -= c;
                if r < 0.0 {
                    return Some(s.clone());
                }
            }
        }
        None
    }

    /// getRandomOre / getRandomSpoil（r = nextFloat）。
    pub fn random_ore(&self, r: f32) -> Option<Stack> {
        Self::pick(&self.ores, r)
    }

    pub fn random_spoil(&self, r: f32) -> Option<Stack> {
        Self::pick(&self.spoils, r)
    }
}

// ---------------- 矿脉 ----------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vein {
    pub x: i32,
    pub z: i32,
    pub mineral: String,
    pub radius: i32,
    pub depletion: i32,
}

impl Vein {
    /// getFailChance：离中心越远越容易挖出废料（smoothstep）。
    pub fn fail_chance(&self, x: i32, z: i32) -> f64 {
        let (dx, dz) = ((x - self.x) as f64, (z - self.z) as f64);
        let d = (dx * dx + dz * dz) / (self.radius * self.radius) as f64;
        d * d * (-2.0 * d + 3.0)
    }

    pub fn depleted(&self) -> bool {
        YIELD > 0 && self.depletion >= YIELD
    }
}

/// 区块生成时那一刻的随机数（这里按区块坐标定）。
fn chunk_rng(cx: i32, cz: i32) -> Lcg {
    Lcg::new((cx as i64).wrapping_mul(341873128712) ^ (cz as i64).wrapping_mul(132897987541) ^ 1309)
}

/// 问的时候补齐 ±3 个区块（矿脉半径最多 43）。
const NEAR: i32 = 3;

impl Level {
    /// generatePotentialVein。返回 false = 这块地的数据还没下好，下次再试。
    fn gen_vein(&mut self, v: &dyn View, cx: i32, cz: i32) -> bool {
        let (x0, z0) = (cx * 16, cz * 16);
        let mut best: Option<(i32, i32)> = None;
        let mut max = 0.0;
        for xx in 0..16 {
            for zz in 0..16 {
                let n = noise((x0 + xx) as f64 * 0.0625, (z0 + zz) as f64 * 0.0625) * 0.55;
                let chance = n.abs() / 0.55;
                if chance > THRESHOLD && chance > max {
                    best = Some((x0 + xx, z0 + zz));
                    max = chance;
                }
            }
        }
        let Some((x, z)) = best else { return true };
        let mut rng = chunk_rng(cx, cz);
        let radius = 12 + rng.next_int(32);
        let cross = self.veins.iter().any(|o| {
            let (dx, dz) = ((o.x - x) as i64, (o.z - z) as i64);
            let d = dx * dx + dz * dz;
            d < (o.radius * o.radius) as i64 || d < (radius * radius) as i64
        });
        if cross {
            return true;
        }
        let Some(tags) = v.biomes(x, z) else { return false };
        let valid: Vec<&Mineral> = MINERALS.iter().filter(|m| m.valid(tags)).collect();
        let total: i32 = valid.iter().map(|m| m.weight).sum();
        if total <= 0 {
            return true;
        }
        let mut w = rng.next_int(total);
        let Some(m) = valid.into_iter().find(|m| {
            w -= m.weight;
            w < 0
        }) else {
            return true;
        };
        let depletion = if INITIAL_DEPLETION > 0.0 { (YIELD as f64 * (next_double(&mut rng) * INITIAL_DEPLETION)) as i32 } else { 0 };
        self.veins.push(Vein { x, z, mineral: m.id.clone(), radius, depletion });
        true
    }

    /// 这一列附近的区块都试过放矿脉了。
    pub fn ensure_veins(&mut self, v: &dyn View, x: i32, z: i32) {
        let (cx, cz) = (x >> 4, z >> 4);
        for dx in -NEAR..=NEAR {
            for dz in -NEAR..=NEAR {
                let c = (cx + dx, cz + dz);
                if !self.vein_chunks.contains(&c) && self.gen_vein(v, c.0, c.1) {
                    self.vein_chunks.insert(c);
                }
            }
        }
    }

    /// getMineralWorldInfo：盖住这一列的矿脉和各自的权重（饱和度占比 × 1000）。
    pub fn mineral_info(&self, x: i32, z: i32) -> Vec<(usize, i32)> {
        let mut inside = Vec::new();
        let mut total = 0.0;
        for (i, vein) in self.veins.iter().enumerate() {
            let (dx, dz) = ((vein.x - x) as i64, (vein.z - z) as i64);
            let d = (dx * dx + dz * dz) as f64;
            let r = (vein.radius * vein.radius) as f64;
            if d < r {
                let sat = 1.0 - d / r;
                inside.push((i, sat));
                total += sat;
            }
        }
        inside.into_iter().filter(|&(i, _)| mineral(&self.veins[i].mineral).is_some()).map(|(i, s)| (i, (s / total * 1000.0) as i32)).collect()
    }

    /// getRandomMineral：按权重挑一条（r = 0..总权重）。
    pub fn random_vein(&mut self, x: i32, z: i32) -> Option<usize> {
        let info = self.mineral_info(x, z);
        let total: i32 = info.iter().map(|x| x.1).sum();
        if total == 0 {
            return None;
        }
        let mut w = self.int(total);
        info.into_iter().find(|&(_, k)| {
            w -= k;
            w < 0
        }).map(|x| x.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minerals_load() {
        assert!(MINERALS.len() >= 15, "{}", MINERALS.len());
        let iron = mineral("mineral/banded_iron").expect("铁矿");
        let s: f32 = iron.ores.iter().map(|x| x.1).sum();
        assert!((s - 1.0).abs() < 1e-4);
        // 默认（平原）挑得到矿
        assert!(MINERALS.iter().any(|m| m.valid(biome::CLAY_PAN)));
        // 下界的永远挑不到
        assert!(MINERALS.iter().filter(|m| m.background == "netherrack").all(|m| !m.valid(u16::MAX >> 1)));
    }

    #[test]
    fn noise_range() {
        let mut hit = 0;
        for i in 0..4096 {
            let n = noise(i as f64 * 0.37, i as f64 * 0.11);
            assert!(n.abs() <= 1.0001, "{n}");
            if n.abs() > 0.9 {
                hit += 1;
            }
        }
        assert!(hit > 0);
    }
}
