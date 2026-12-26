// 照抄原版 26.3 net/minecraft/world/level/biome/{Biome,BiomeManager}.java 里和地形有关的部分

use std::sync::LazyLock;

use crate::noise::Noise;
use crate::random::RandomSource;
use crate::{BiomeKey, hash};

static TEMPERATURE_NOISE: LazyLock<Noise> = LazyLock::new(|| Noise::simplex(&mut RandomSource::legacy(1234), true));
static FROZEN_TEMPERATURE_NOISE: LazyLock<Noise> = LazyLock::new(|| {
    let mut random = RandomSource::legacy(3456);
    let layers = [(1.0, 0.14285715), (0.5, 0.2857143), (0.25, 0.5714286)];
    Noise::stack(layers.map(|(frequency, amplitude)| (Noise::simplex(&mut random, true), frequency, amplitude)))
});
static BIOME_INFO_NOISE: LazyLock<Noise> = LazyLock::new(|| Noise::simplex(&mut RandomSource::legacy(2345), true));

/// `Biome.BIOME_INFO_NOISE`，沼泽的草色用。
pub fn biome_info_noise(x: f64, z: f64) -> f64 {
    BIOME_INFO_NOISE.get2(x, z) as f64
}

/// 群系里和地形有关的数据。
#[derive(Clone, Copy, Debug)]
pub struct Biome {
    pub(crate) temperature: f32,
    /// `temperature_modifier` 是 `frozen`：冰冻海洋里有一块块不冻的地方。
    pub(crate) frozen: bool,
}

impl Biome {
    /// 这个位置的气温（`Biome.getHeightAdjustedTemperature` 加 `temperature_modifier`）。
    pub fn temperature(&self, x: i32, y: i32, z: i32, sea_level: i32) -> f32 {
        let mut t = self.temperature;
        if self.frozen {
            let at = |scale: f64| (x as f64 * scale, z as f64 * scale);
            let get = |noise: &Noise, (x, z): (f64, f64)| noise.get2(x, z);
            let large = (get(&FROZEN_TEMPERATURE_NOISE, at(0.05)) * 7.0) as f64;
            let edge = get(&BIOME_INFO_NOISE, at(0.2)) as f64;
            if large + edge < 0.3 && (get(&BIOME_INFO_NOISE, at(0.09)) as f64) < 0.8 {
                t = 0.2;
            }
        }
        let snow_level = sea_level + 17;
        if y <= snow_level {
            return t;
        }
        let v = TEMPERATURE_NOISE.get2((x as f32 / 8.0) as f64, (z as f32 / 8.0) as f64) * 8.0;
        t - (v + y as f32 - snow_level as f32) * 0.05 / 40.0
    }

    pub fn cold_enough_to_snow(&self, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
        self.temperature(x, y, z, sea_level) < 0.15
    }

    pub(crate) fn melts_icebergs_slightly(&self, x: i32, z: i32, sea_level: i32) -> bool {
        self.temperature(x, sea_level, z, sea_level) > 0.1
    }
}

/// 一个区块的群系，每个四分之一格一个。
#[derive(Clone)]
pub struct ChunkBiomes {
    /// 最小的四分之一格坐标。
    pub(crate) min: [i32; 3],
    pub(crate) height: i32,
    /// 下标 y + (x + z*4)*height。
    pub(crate) biomes: Vec<BiomeKey>,
}

impl ChunkBiomes {
    /// 从别处还原：`min` 是最小的四分之一格坐标，`height` 是竖着几个四分之一格，`of` 给 (x, y, z) 的群系，都从 0 数起。
    pub fn from_fn(min: [i32; 3], height: i32, of: impl Fn(usize, usize, usize) -> BiomeKey) -> Self {
        let h = height as usize;
        Self { min, height, biomes: (0..16 * h).map(|i| of(i / h & 3, i % h, i / h >> 2)).collect() }
    }

    /// 同 [`Self::get`]，x、z 是区块里的（0 到 3），y 照旧是世界的四分之一格坐标。
    pub fn local(&self, x: usize, qy: i32, z: usize) -> BiomeKey {
        self.get(self.min[0] + x as i32, qy, self.min[2] + z as i32)
    }

    /// 世界的四分之一格坐标。x、z 要在这个区块里；y 超出世界高度的取最边上的，照原版。
    pub fn get(&self, qx: i32, qy: i32, qz: i32) -> BiomeKey {
        let (x, z) = (qx - self.min[0], qz - self.min[2]);
        assert!((0..4).contains(&x) && (0..4).contains(&z), "四分之一格 ({qx}, {qz}) 不在这个区块里");
        let y = (qy - self.min[1]).clamp(0, self.height - 1);
        self.biomes[(y + (x + z * 4) * self.height) as usize]
    }

    /// 全部格子，下标 y + (x + z*4)*高（存档用）。
    pub fn cells(&self) -> &[BiomeKey] {
        &self.biomes
    }

    /// 同 [`Self::cells`]，能改。
    pub fn cells_mut(&mut self) -> &mut [BiomeKey] {
        &mut self.biomes
    }

    /// 四分之一格坐标在 `lo..=hi` 里的每一格换成 `f` 给的（`f` 拿到现在的），返回真的变了几格。
    pub fn replace(&mut self, lo: [i32; 3], hi: [i32; 3], mut f: impl FnMut(BiomeKey) -> BiomeKey) -> usize {
        let size = [4, self.height, 4];
        let range = |d: usize| (lo[d] - self.min[d]).max(0)..(hi[d] - self.min[d] + 1).min(size[d]);
        let mut changed = 0;
        for z in range(2) {
            for x in range(0) {
                for y in range(1) {
                    let cell = &mut self.biomes[(y + (x + z * 4) * self.height) as usize];
                    let to = f(*cell);
                    changed += (to != *cell) as usize;
                    *cell = to;
                }
            }
        }
        changed
    }

    /// 这个区块里有的群系，不重复，按第一次出现的先后。
    pub fn distinct(&self) -> Vec<BiomeKey> {
        let mut out: Vec<BiomeKey> = Vec::new();
        for b in &self.biomes {
            if out.last() != Some(b) && !out.contains(b) {
                out.push(*b);
            }
        }
        out
    }
}

/// 群系放大到方块用的种子。
pub(crate) fn zoom_seed(seed: i64) -> i64 {
    i64::from_le_bytes(hash::sha256(&seed.to_le_bytes())[..8].try_into().unwrap())
}

/// 方块位置的群系取哪个四分之一格：周围八个里，加了随机偏移后最近的。
pub(crate) fn zoom(seed: i64, x: i32, y: i32, z: i32) -> [i32; 3] {
    let block = [x - 2, y - 2, z - 2];
    let parent = block.map(|v| v >> 2);
    let fraction = block.map(|v| (v & 3) as f64 / 4.0);
    let mut best = (f64::INFINITY, parent);
    for i in 0..8 {
        let far = [i & 4 != 0, i & 2 != 0, i & 1 != 0];
        let corner: [i32; 3] = std::array::from_fn(|a| parent[a] + far[a] as i32);
        let offset: [f64; 3] = std::array::from_fn(|a| if far[a] { fraction[a] - 1.0 } else { fraction[a] });
        let d = fiddled_distance(seed, corner, offset);
        if best.0 > d {
            best = (d, corner);
        }
    }
    best.1
}

fn fiddled_distance(seed: i64, corner: [i32; 3], d: [f64; 3]) -> f64 {
    let next = |r: i64, c: i64| r.wrapping_mul(r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407)).wrapping_add(c);
    let fiddle = |r: i64| ((r >> 24).rem_euclid(1024) as f64 / 1024.0 - 0.5) * 0.9;
    let mut r = seed;
    for _ in 0..2 {
        r = corner.iter().fold(r, |r, &c| next(r, c as i64));
    }
    let x = d[0] + fiddle(r);
    r = next(r, seed);
    let y = d[1] + fiddle(r);
    r = next(r, seed);
    let z = d[2] + fiddle(r);
    z * z + y * y + x * x
}
