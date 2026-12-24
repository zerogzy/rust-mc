//! 单线程生成一个区块的耗时。要本机的官方 jar。
//!
//! `cargo run --release -p levelgen --bin bench_levelgen -- <官方 jar 的路径>`

use std::hint::black_box;
use std::time::Instant;

use levelgen::{ChunkBiomes, ChunkGenerator, MultiNoiseBiomeSource, Neighborhood, WorldgenData};

/// 每项量几轮，取中位数。
const ROUNDS: usize = 5;
/// 一轮生成 N×N 个连着的区块，每个种子、位置一片。
const N: i32 = 6;
const PLACES: [(i64, i32, i32); 4] = [(0, 0, 0), (0, 400, -300), (12345, -1000, 700), (-7, 250, 1500)];

fn main() {
    let jar = std::path::PathBuf::from(std::env::args_os().nth(1).expect("用法：bench_levelgen <官方 jar 的路径>"));
    let start = Instant::now();
    let data = WorldgenData::open(&jar).unwrap();
    let full = data.noise_settings("overworld").unwrap();
    let solid = full.without_caves().unwrap();
    println!("读 jar 和解析：{:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    let start = Instant::now();
    let new = |settings: &levelgen::NoiseGeneratorSettings, seed| ChunkGenerator::new(&data, settings.clone(), MultiNoiseBiomeSource::overworld(), seed).unwrap();
    let make = |settings| PLACES.map(|(seed, x, z)| Place::new(new(settings, seed), x, z));
    let (full, solid) = (make(&full), make(&solid));
    println!("建一个生成器：{:.1} ms", start.elapsed().as_secs_f64() * 1e3 / 8.0);

    println!("单线程每个区块，{} 个区块 × {ROUNDS} 轮的中位数：", N * N * PLACES.len() as i32);
    measure("一个区块的群系", &full, |p, x, z| _ = black_box(p.generator.chunk_biomes(x, z)));
    measure("完整：只填石头", &full, |p, x, z| _ = black_box(p.generator.fill(x, z)));
    measure("完整：石头加地表（群系已有）", &full, |p, x, z| _ = black_box(p.generator.generate_with(x, z, &p.around(x, z))));
    measure("底层：只填石头", &solid, |p, x, z| _ = black_box(p.generator.fill(x, z)));
    measure("底层：石头加地表（群系已有）", &solid, |p, x, z| _ = black_box(p.generator.generate_with(x, z, &p.around(x, z))));
    measure("底层：只算地表上下一段（群系已有）", &solid, |p, x, z| _ = black_box(p.generator.generate_band_with(x, z, &p.around(x, z))));
    let heights: Vec<i32> = solid.iter().flat_map(|p| p.chunks().map(|(x, z)| p.generator.generate_band(x, z).height())).collect();
    println!("段的高度：平均 {} 格，最高 {} 格", heights.iter().sum::<i32>() / heights.len() as i32, heights.iter().max().unwrap());
}

struct Place {
    generator: ChunkGenerator,
    x: i32,
    z: i32,
    /// 比要生成的一片多一圈。
    biomes: Vec<ChunkBiomes>,
}

impl Place {
    fn new(generator: ChunkGenerator, x: i32, z: i32) -> Self {
        let biomes = (0..(N + 2) * (N + 2)).map(|i| generator.chunk_biomes(x - 1 + i % (N + 2), z - 1 + i / (N + 2))).collect();
        Self { generator, x, z, biomes }
    }

    fn chunks(&self) -> impl Iterator<Item = (i32, i32)> {
        (0..N * N).map(|i| (self.x + i % N, self.z + i / N))
    }

    fn around(&self, x: i32, z: i32) -> Neighborhood<'_> {
        Neighborhood(std::array::from_fn(|i| &self.biomes[((x - self.x + i as i32 % 3) + (z - self.z + i as i32 / 3) * (N + 2)) as usize]))
    }
}

fn measure(what: &str, places: &[Place], f: impl Fn(&Place, i32, i32)) {
    let mut rounds: Vec<f64> = (0..ROUNDS)
        .map(|_| {
            let start = Instant::now();
            for p in places {
                p.chunks().for_each(|(x, z)| f(p, x, z));
            }
            start.elapsed().as_secs_f64() * 1e3 / (places.len() as f64 * (N * N) as f64)
        })
        .collect();
    rounds.sort_by(f64::total_cmp);
    println!("  {what}：{:.3} ms（{:.3}～{:.3}）", rounds[ROUNDS / 2], rounds[0], rounds[ROUNDS - 1]);
}
