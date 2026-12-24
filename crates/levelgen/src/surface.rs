//! 接进游戏用的取值入口（openspec 变更 vanilla-terrain，design.md D5、D8）：基岩层单独取值；不生成整个区块，只问一个点的地面。

use crate::climate::quantize;
use crate::random::PositionalRandomFactory;
use crate::volume::DensityVolume;
use crate::{BiomeKey, BlockState, ChunkGenerator, RandomState, SamplerContext, mth};

/// 主世界密度插值格的大小。
const CELL_XZ: i32 = 4;
const CELL_Y: i32 = 8;

/// 世界最底下的基岩层：主世界地表规则里的 `bedrock_floor`，最低一层全是，往上到第 5 层越来越少。
pub struct BedrockFloor {
    random: PositionalRandomFactory,
    min_y: i32,
}

impl BedrockFloor {
    /// 基岩最高只到最低一层往上这么多层（不含）。
    pub const LAYERS: i32 = 5;

    pub fn new(state: &RandomState, min_y: i32) -> Self {
        Self { random: state.random_factory("bedrock_floor"), min_y }
    }

    pub fn is_bedrock(&self, x: i32, y: i32, z: i32) -> bool {
        let (below, above) = (self.min_y, self.min_y + Self::LAYERS);
        y <= below || y < above && (self.random.at(x, y, z).next_float() as f64) < mth::map(y as f64, below as f64, above as f64, 1.0, 0.0)
    }
}

/// 一个点的地面。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfacePoint {
    /// 最高的实心方块的 y（水面不算）。
    pub top: i32,
    pub block: BlockState,
    pub biome: BiomeKey,
}

/// 一列插值格点上的密度（从 `min_y` 起每 8 格一个）→ 最高的实心方块。
fn top_of(density: &[f32], min_y: i32) -> i32 {
    let Some(i) = density.iter().rposition(|&d| d > 0.0) else { return min_y };
    let low = min_y + i as i32 * CELL_Y;
    // 两个格点之间密度是直线，找最后一个大于 0 的整数高度
    density.get(i + 1).map_or(low, |&above| low + (1..CELL_Y).take_while(|&k| density[i] + (above - density[i]) * k as f32 / CELL_Y as f32 > 0.0).count() as i32)
}

impl ChunkGenerator {
    /// 一个点的地面，远处的画面用。x、z 往下取到密度插值的格点上，那里的高度和真正生成的一样；表层的方块按这一点的群系
    /// 算一次地表规则，不算陡坡、恶地石柱、冰山。`context` 只能给这个生成器用，连着问很多点时用同一个。
    pub fn surface_point(&self, context: &mut SamplerContext, x: i32, z: i32) -> SurfacePoint {
        let (x, z) = (x.div_euclid(CELL_XZ) * CELL_XZ, z.div_euclid(CELL_XZ) * CELL_XZ);
        let (min_y, height) = (self.settings().min_y, self.settings().height);
        let volume = DensityVolume::new([1, height / CELL_Y + 1, 1], [x, min_y, z], [CELL_XZ, CELL_Y, CELL_XZ]);
        let mut density = context.acquire(volume.size());
        self.sample_density(context, &mut density, &volume);
        let top = top_of(&density, min_y);
        context.release(density);
        self.dressed(self.noise_biome(x >> 2, top >> 2, z >> 2), x, top, z)
    }

    /// 从 (x0, z0) 起 n×n 个点、每点隔 step 格的地面，先 x 后 z；坐标和间隔要是 4 的倍数。高度和一个个问
    /// [`Self::surface_point`] 的一样；群系是 [`Self::surface_biomes`] 的，边界上可能差一点。
    pub fn surface_points(&self, x0: i32, z0: i32, step: i32, n: usize) -> Vec<SurfacePoint> {
        let (min_y, layers) = (self.settings().min_y, self.settings().height / CELL_Y + 1);
        let volume = DensityVolume::new([n as i32, layers, n as i32], [x0, min_y, z0], [step, CELL_Y, step]);
        let mut density = vec![0.0; volume.size()];
        self.sample_density(&mut SamplerContext::cached(), &mut density, &volume);
        let biomes = self.surface_biomes(x0, z0, step, n, n);
        let mut line = vec![0.0; layers as usize];
        (0..n * n).map(|i| {
            let (x, z) = ((i % n) as i32, (i / n) as i32);
            for (y, d) in line.iter_mut().enumerate() {
                *d = density[volume.index(x, y as i32, z)];
            }
            self.dressed(biomes[i], x0 + x * step, top_of(&line, min_y), z0 + z * step)
        }).collect()
    }

    /// 地面在 `top` 的一点，铺上表层。
    fn dressed(&self, biome: BiomeKey, x: i32, top: i32, z: i32) -> SurfacePoint {
        let water = (top + 1 < self.settings().sea_level).then_some(self.settings().sea_level);
        SurfacePoint { top, block: self.surface_block(biome, x, top, z, water), biome }
    }

    /// 从 (x0, z0) 起 nx×nz 个点、每点隔 step 格的地表群系，先 x 后 z；坐标和间隔要是 4 的倍数。
    /// 在世界最高处取：那里的“深度”是负的，离所有地表群系一样远，比出来的就是地表群系，不会是洞穴的。
    pub fn surface_biomes(&self, x0: i32, z0: i32, step: i32, nx: usize, nz: usize) -> Vec<BiomeKey> {
        let top = self.settings().min_y + self.settings().height - 4;
        let volume = DensityVolume::new([nx as i32, 1, nz as i32], [x0, top, z0], [step; 3]);
        let mut context = SamplerContext::cached();
        // 只有一层，体积里的次序就是先 x 后 z
        let size = volume.size();
        let mut values = vec![0.0; size * self.climate.len()];
        for (out, sampler) in values.chunks_exact_mut(size).zip(&self.climate) {
            sampler.sample_volume(&mut context, out, &volume);
        }
        let mut last = None;
        (0..size).map(|i| self.source.find(&std::array::from_fn(|d| values.get(i + d * size).map_or(0, |v| quantize(*v))), &mut last)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MultiNoiseBiomeSource, WorldgenData};

    fn generator(seed: i64) -> ChunkGenerator {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let data = WorldgenData::open(&jar).unwrap();
        let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
        ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), seed).unwrap()
    }

    /// 单独取的基岩和整列生成的一样。
    #[test]
    fn jar_bedrock_floor_same_as_whole_chunk() {
        let g = generator(12345);
        let floor = BedrockFloor::new(g.state(), g.settings().min_y);
        let bedrock = BlockState::of("minecraft:bedrock");
        let mut some = [0; 2];
        for (cx, cz) in [(0, 0), (-37, 12)] {
            let chunk = g.generate(cx, cz);
            for y in -64..-56 {
                for i in 0..256 {
                    let is = chunk.get(i % 16, y, i / 16) == bedrock;
                    assert_eq!(floor.is_bedrock(cx * 16 + i as i32 % 16, y, cz * 16 + i as i32 / 16), is, "({cx}, {cz}) 的 {i} y = {y}");
                    some[is as usize] += (y > -64) as i32;
                }
            }
        }
        assert!(some[0] > 0 && some[1] > 0, "−63 往上应该有基岩也有别的：{some:?}");
    }

    /// 成片取的地表群系绝大多数和地面上的一样（离地面几格的深度差会让少数边界上的点归到旁边），而且从来不是洞穴的。
    #[test]
    fn jar_surface_biomes_match_the_ground() {
        let g = generator(12345);
        let (step, n) = (256, 40);
        let from = -step * n / 2;
        let all = g.surface_biomes(from, from, step, n as usize, n as usize);
        let mut context = SamplerContext::cached();
        let mut same = 0;
        for (i, b) in all.iter().enumerate() {
            let p = g.surface_point(&mut context, from + i as i32 % n * step, from + i as i32 / n * step);
            same += (p.biome == *b) as usize;
            assert!(!b.name().ends_with("_caves") && b.name() != "minecraft:deep_dark", "第 {i} 点是 {}", b.name());
        }
        println!("地表群系一样的有 {same} / {}", all.len());
        assert!(same * 100 >= all.len() * 95, "地表群系一样的只有 {same} / {}", all.len());
    }

    /// 成片取的地面和一个个问的高度完全一样，群系一样的地方方块也一样。
    #[test]
    fn jar_surface_points_same_as_one_by_one() {
        let g = generator(12345);
        let mut context = SamplerContext::cached();
        for (x0, z0, step) in [(-64, 128, 4), (1000, -3000, 16), (-20_000, 5000, 256)] {
            for (i, p) in g.surface_points(x0, z0, step, 12).into_iter().enumerate() {
                let one = g.surface_point(&mut context, x0 + i as i32 % 12 * step, z0 + i as i32 / 12 * step);
                assert_eq!(p.top, one.top, "({x0}, {z0}) 起每 {step} 格，第 {i} 点");
                assert!(p.biome != one.biome || p.block == one.block, "({x0}, {z0}) 起每 {step} 格，第 {i} 点的方块");
            }
        }
    }

    /// 格点上取的地面高度和真正生成的一样；表层方块绝大多数一样（陡坡、群系边界的抖动不算）。
    #[test]
    fn jar_surface_point_matches_generated_columns() {
        let g = generator(12345);
        let mut context = SamplerContext::cached();
        let (mut same, mut all) = (0, 0);
        for i in 0..64 {
            let (cx, cz) = (i % 8 * 23 - 90, i / 8 * 31 - 120);
            let chunk = g.generate_band(cx, cz);
            // 石柱、冰山是另外加上去的，不比
            let odd = ["minecraft:eroded_badlands", "minecraft:frozen_ocean", "minecraft:deep_frozen_ocean"];
            if odd.contains(&g.noise_biome(cx * 4, 16, cz * 4).name()) {
                continue;
            }
            for (x, z) in [(0, 0), (12, 4), (8, 8)] {
                let point = g.surface_point(&mut context, cx * 16 + x, cz * 16 + z);
                let top = (chunk.min_y()..chunk.min_y() + chunk.height()).rev().find(|&y| chunk.get(x as usize, y, z as usize).is_solid());
                assert_eq!(Some(point.top), top, "区块 ({cx}, {cz}) 的 ({x}, {z})");
                all += 1;
                same += (point.block == chunk.get(x as usize, point.top, z as usize)) as i32;
            }
        }
        println!("表层方块一样的有 {same} / {all}");
        assert!(all > 100, "比到的点太少：{all}");
        assert!(same * 100 >= all * 90, "表层方块一样的只有 {same} / {all}");
    }
}
