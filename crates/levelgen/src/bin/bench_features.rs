//! 单线程装饰一个区块的耗时，按群系分开，不含地形。要本机的官方 jar。
//!
//! `cargo run --release -p levelgen --bin bench_features -- <官方 jar 的路径>`

use std::sync::Arc;
use std::time::Instant;

use levelgen::feature::{Decorator, FeatureChunk, FeatureData, Region};
use levelgen::{BiomeKey, ChunkBiomes, ChunkGenerator, MultiNoiseBiomeSource, WorldgenData};

const SEED: i64 = 0;
/// 每项量几轮，取中位数。
const ROUNDS: usize = 5;
/// 每种群系找几个中心在它里面的区块。
const CHUNKS: usize = 8;
const BIOMES: [&str; 12] = [
    "plains",
    "forest",
    "flower_forest",
    "dark_forest",
    "taiga",
    "old_growth_spruce_taiga",
    "jungle",
    "bamboo_jungle",
    "swamp",
    "desert",
    "ocean",
    "snowy_plains",
];

struct Place {
    cx: i32,
    cz: i32,
    chunks: [Arc<FeatureChunk>; 9],
    biomes: Vec<ChunkBiomes>,
    /// 九个区块里有的群系。
    possible: Vec<BiomeKey>,
}

fn main() {
    let jar = std::path::PathBuf::from(std::env::args_os().nth(1).expect("用法：bench_features <官方 jar 的路径>"));
    let start = Instant::now();
    let features = Arc::new(FeatureData::open(&jar).unwrap());
    println!("读 jar：{:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    let source = MultiNoiseBiomeSource::overworld();
    let mut all: Vec<BiomeKey> = Vec::new();
    for (_, biome) in source.parameters() {
        if !all.contains(biome) {
            all.push(*biome);
        }
    }
    let start = Instant::now();
    let decorator = Decorator::new(features.clone(), &all).unwrap();
    println!("解析全部地物、排总次序：{:.1} ms", start.elapsed().as_secs_f64() * 1e3);

    let data = WorldgenData::open(&jar).unwrap();
    let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
    let generator = ChunkGenerator::new(&data, settings, source, SEED).unwrap();
    println!("单线程每个区块，每种群系 {CHUNKS} 个区块 × {ROUNDS} 轮的中位数：");
    for name in BIOMES {
        let places = find(&generator, BiomeKey::of(&format!("minecraft:{name}"))).map(|(cx, cz)| Place::new(&features, &generator, cx, cz)).take(CHUNKS);
        measure(name, &decorator, &places.collect::<Vec<_>>());
    }
}

/// 从原点往外找中心在这种群系里的区块。
fn find(generator: &ChunkGenerator, biome: BiomeKey) -> impl Iterator<Item = (i32, i32)> + '_ {
    let ring = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| (x, z))).filter(move |(x, z)| x.abs().max(z.abs()) == r);
    (0..200).flat_map(ring).map(|(x, z)| (x * 6, z * 6)).filter(move |(cx, cz)| generator.noise_biome(cx * 4 + 2, 16, cz * 4 + 2) == biome)
}

impl Place {
    fn new(features: &FeatureData, generator: &ChunkGenerator, cx: i32, cz: i32) -> Self {
        let around = |i: usize| (cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1);
        let chunks = std::array::from_fn(|i| {
            let (x, z) = around(i);
            Arc::new(FeatureChunk::new(features, &generator.generate(x, z)).unwrap())
        });
        let biomes: Vec<ChunkBiomes> = (0..9).map(|i| generator.chunk_biomes(around(i).0, around(i).1)).collect();
        let mut possible = Vec::new();
        for (i, b) in biomes.iter().enumerate() {
            let (x, z) = around(i);
            for q in 0..16 {
                for qy in -16..80 {
                    let biome = b.get(x * 4 + q % 4, qy, z * 4 + q / 4);
                    if !possible.contains(&biome) {
                        possible.push(biome);
                    }
                }
            }
        }
        Self { cx, cz, chunks, biomes, possible }
    }
}

fn measure(name: &str, decorator: &Decorator, places: &[Place]) {
    if places.is_empty() {
        return println!("  {name}：没找到");
    }
    let mut changed = 0;
    let mut rounds: Vec<f64> = (0..ROUNDS)
        .map(|_| {
            changed = 0;
            let start = Instant::now();
            for p in places {
                let biome = |x: i32, y: i32, z: i32| {
                    // 放大以后最多往外查一格，落在外圈以外的取最近的
                    let (x, z) = (x.clamp(p.cx * 4 - 4, p.cx * 4 + 7), z.clamp(p.cz * 4 - 4, p.cz * 4 + 7));
                    let i = ((x >> 2) - p.cx + 1) + ((z >> 2) - p.cz + 1) * 3;
                    p.biomes[i as usize].get(x, y, z)
                };
                let mut region = Region::new(decorator.data(), p.chunks.clone(), SEED, 63, &biome);
                decorator.decorate(&mut region, p.cx, p.cz, p.possible.iter().copied());
                changed += region.changes().len();
            }
            start.elapsed().as_secs_f64() * 1e3 / places.len() as f64
        })
        .collect();
    rounds.sort_by(f64::total_cmp);
    println!("  {name}：{:.3} ms（{:.3}～{:.3}），改 {} 格", rounds[ROUNDS / 2], rounds[0], rounds[ROUNDS - 1], changed / places.len());
}
