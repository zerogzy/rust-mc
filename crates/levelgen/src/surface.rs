//! 接进游戏用的取值入口（openspec 变更 vanilla-terrain，design.md D5、D8）：基岩层单独取值；不生成整个区块，只问一个点的地面。

use crate::climate::quantize;
use crate::random::PositionalRandomFactory;
use crate::volume::DensityVolume;
use crate::{BiomeKey, BlockState, ChunkGenerator, RandomState, SamplerContext, mth};

/// 主世界密度插值格的大小。
const CELL_XZ: i32 = 4;
const CELL_Y: i32 = 8;
/// 预估地面高度的插值格有多宽（`chunk_surface_level` 的 `cell_size_xz`）。
const LEVEL_CELL: i32 = 16;
/// 没碰到地面时每次再往下算多深。
const DEEPER: i32 = 24;
/// 成片取地面时几乘几个点一块，一块里算同一段高度。量过 2～9，差不到两成，隔得开时小的好。
const PATCH: usize = 3;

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
        let mut context = SamplerContext::cached();
        let highs = self.highs(&mut context, [x0, z0], step, n);
        let lows = self.lows(&mut context, [x0, z0], step, n);
        let mut tops = vec![0; n * n];
        for z in (0..n).step_by(PATCH) {
            for x in (0..n).step_by(PATCH) {
                let size = [PATCH.min(n - x), PATCH.min(n - z)];
                let at: Vec<usize> = (0..size[0] * size[1]).map(|i| (z + i / size[0]) * n + x + i % size[0]).collect();
                let low = at.iter().map(|&i| lows[i]).min().unwrap();
                let high = at.iter().map(|&i| highs[i]).max().unwrap();
                let patch = self.tops_between(&mut context, [x0 + x as i32 * step, z0 + z as i32 * step], step, size, low, high);
                at.iter().zip(patch).for_each(|(&i, top)| tops[i] = top);
            }
        }
        let biomes = self.surface_biomes(x0, z0, step, n, n);
        (0..n * n).map(|i| self.dressed(biomes[i], x0 + (i % n) as i32 * step, tops[i], z0 + (i / n) as i32 * step)).collect()
    }

    /// 每个点从多高起（插值格点）一定全是空的：那里往上密度的上界都不大于 0。不知道上界时是世界顶。
    fn highs(&self, context: &mut SamplerContext, [x0, z0]: [i32; 2], step: i32, n: usize) -> Vec<i32> {
        let (min_y, layers) = (self.settings().min_y, (self.settings().height / CELL_Y + 1) as usize);
        let volume = DensityVolume::new([n as i32, layers as i32, n as i32], [x0, min_y, z0], [step, CELL_Y, step]);
        let mut ceiling = context.acquire(volume.size());
        let known = self.sample_ceiling(context, &mut ceiling, &volume);
        let empty_from = |line: &[f32]| line.iter().rposition(|&d| d > 0.0).map_or(0, |i| i + 1).min(layers - 1);
        let highs = ceiling.chunks_exact(layers).map(|line| min_y + if known { empty_from(line) } else { layers - 1 } as i32 * CELL_Y).collect();
        context.release(ceiling);
        highs
    }

    /// 每个点从多高起往上算：预估的地面（没算三维噪声）再低一点。只是估计，没碰到地面会再往下算。
    ///
    /// 往下取到预估高度自己的格点上：不在格点上取的话，采样器要把整片逐个方块展开，隔得开时比算密度还慢。
    fn lows(&self, context: &mut SamplerContext, [x0, z0]: [i32; 2], step: i32, n: usize) -> Vec<i32> {
        let gap = if step % LEVEL_CELL == 0 { step } else { LEVEL_CELL };
        let from = [x0, z0].map(|v| v.div_euclid(LEVEL_CELL) * LEVEL_CELL);
        let cell = |i: usize, axis: usize| ([x0, z0][axis] + i as i32 * step - from[axis]) / gap;
        let volume = DensityVolume::new([cell(n - 1, 0) + 1, 1, cell(n - 1, 1) + 1], [from[0], 0, from[1]], [gap, 1, gap]);
        let mut levels = context.acquire(volume.size());
        self.sample_surface_level(context, &mut levels, &volume);
        let lows = (0..n * n).map(|i| levels[volume.index(cell(i % n, 0), 0, cell(i / n, 1))] as i32 - CELL_Y).collect();
        context.release(levels);
        lows
    }

    /// 一小块点各自最高的实心方块，先 x 后 z。`high` 往上全是空的；从 `low` 算到 `high`，还有没碰到地面的就再往下算。
    fn tops_between(&self, context: &mut SamplerContext, [x, z]: [i32; 2], step: i32, [nx, nz]: [usize; 2], low: i32, high: i32) -> Vec<i32> {
        let min_y = self.settings().min_y;
        let mut tops = vec![None; nx * nz];
        // 两头都要是插值格点，而且至少隔一格
        let mut high = high.max(min_y + CELL_Y);
        let mut low = (min_y + (low - min_y).div_euclid(CELL_Y) * CELL_Y).clamp(min_y, high - CELL_Y);
        loop {
            let layers = ((high - low) / CELL_Y + 1) as usize;
            let volume = DensityVolume::new([nx as i32, layers as i32, nz as i32], [x, low, z], [step, CELL_Y, step]);
            let mut density = context.acquire(volume.size());
            self.sample_density(context, &mut density, &volume);
            for (top, line) in tops.iter_mut().zip(density.chunks_exact(layers)) {
                if top.is_none() && line.iter().any(|&d| d > 0.0) {
                    *top = Some(top_of(line, low));
                }
            }
            context.release(density);
            if low == min_y || !tops.contains(&None) {
                return tops.into_iter().map(|t| t.unwrap_or(min_y)).collect();
            }
            (low, high) = ((low - DEEPER).max(min_y), low);
        }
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
        let (mut low, mut high) = (i32::MAX, i32::MIN);
        // 间隔大的几片跨好几种地形（(3000, 9000) 那片里有悬空的）；再在每片最低、最高的地方各细看一片
        let wide = [(-64, 128, 4), (1000, -3000, 16), (-20_000, 5000, 256), (3000, 9000, 64), (12_000, -16_000, 128), (-6000, -6000, 32)];
        let mut places = wide.to_vec();
        for (x0, z0, step) in wide {
            let points = g.surface_points(x0, z0, step, 12);
            for pick in [points.iter().enumerate().min_by_key(|(_, p)| p.top), points.iter().enumerate().max_by_key(|(_, p)| p.top)] {
                let i = pick.unwrap().0 as i32;
                places.push((x0 + i % 12 * step, z0 + i / 12 * step, 4));
            }
        }
        for (x0, z0, step) in places {
            for (i, p) in g.surface_points(x0, z0, step, 12).into_iter().enumerate() {
                let one = g.surface_point(&mut context, x0 + i as i32 % 12 * step, z0 + i as i32 / 12 * step);
                assert_eq!(p.top, one.top, "({x0}, {z0}) 起每 {step} 格，第 {i} 点");
                assert!(p.biome != one.biome || p.block == one.block, "({x0}, {z0}) 起每 {step} 格，第 {i} 点的方块");
                (low, high) = (low.min(p.top), high.max(p.top));
            }
        }
        println!("比到的地面从 {low} 到 {high}");
        assert!(low < 40 && high > 150, "没比到深海和高山：{low}～{high}");
    }

    /// 密度哪里都不超过它的上界，而且上界真的省事：多数点顶上一大截不用算。放大化的世界也一样。
    #[test]
    fn jar_ceiling_is_above_the_density() {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let data = WorldgenData::open(&jar).unwrap();
        for name in ["overworld", "amplified"] {
            let settings = data.noise_settings(name).unwrap().without_caves().unwrap();
            let g = ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), 12345).unwrap();
            let mut context = SamplerContext::cached();
            for (x0, z0, step) in [(-64, 128, 4), (3000, 9000, 64), (-20_000, 5000, 256)] {
                let layers = g.settings().height / CELL_Y + 1;
                let volume = DensityVolume::new([24, layers, 24], [x0, g.settings().min_y, z0], [step, CELL_Y, step]);
                let (mut density, mut ceiling) = (vec![0.0; volume.size()], vec![0.0; volume.size()]);
                g.sample_density(&mut context, &mut density, &volume);
                assert!(g.sample_ceiling(&mut context, &mut ceiling, &volume), "{name} 没有上界");
                if let Some(i) = density.iter().zip(&ceiling).position(|(d, c)| d > c) {
                    panic!("{name} ({x0}, {z0}) 起每 {step} 格，第 {i} 个：密度 {} 比上界 {} 大", density[i], ceiling[i]);
                }
                if name == "overworld" {
                    let highs = g.highs(&mut context, [x0, z0], step, 24);
                    let mean = highs.iter().sum::<i32>() / highs.len() as i32;
                    println!("({x0}, {z0}) 起每 {step} 格：平均从 {mean} 往上不用算");
                    assert!(mean < 200, "上界太松：平均要算到 {mean}");
                }
            }
        }
    }

    /// 带洞穴的设置没有上界（洞穴的噪声不单调），退回整列全算，结果照样对。
    #[test]
    fn jar_surface_points_with_caves() {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let data = WorldgenData::open(&jar).unwrap();
        let g = ChunkGenerator::new(&data, data.noise_settings("overworld").unwrap(), MultiNoiseBiomeSource::overworld(), 12345).unwrap();
        let mut context = SamplerContext::cached();
        assert!(!g.sample_ceiling(&mut context, &mut [0.0], &DensityVolume::blocks(1, 1, 1, 0, 0, 0)), "前提：带洞穴的没有上界");
        for (i, p) in g.surface_points(-64, 128, 16, 6).into_iter().enumerate() {
            assert_eq!(p.top, g.surface_point(&mut context, -64 + i as i32 % 6 * 16, 128 + i as i32 / 6 * 16).top, "第 {i} 点");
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
