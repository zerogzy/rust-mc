//! 接进游戏用的取值入口（openspec 变更 vanilla-terrain，design.md D5、D8）：基岩层单独取值；不生成整个区块，只问一个点的地面。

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

impl ChunkGenerator {
    /// 一个点的地面，远处的画面用。x、z 往下取到密度插值的格点上，那里的高度和真正生成的一样；表层的方块按这一点的群系
    /// 算一次地表规则，不算陡坡、恶地石柱、冰山。`context` 只能给这个生成器用，连着问很多点时用同一个。
    pub fn surface_point(&self, context: &mut SamplerContext, x: i32, z: i32) -> SurfacePoint {
        let (x, z) = (x.div_euclid(CELL_XZ) * CELL_XZ, z.div_euclid(CELL_XZ) * CELL_XZ);
        let (min_y, height) = (self.settings().min_y, self.settings().height);
        let volume = DensityVolume::new([1, height / CELL_Y + 1, 1], [x, min_y, z], [CELL_XZ, CELL_Y, CELL_XZ]);
        let mut density = context.acquire(volume.size());
        self.sample_density(context, &mut density, &volume);
        let top = match density.iter().rposition(|&d| d > 0.0) {
            None => min_y,
            Some(i) => {
                let low = min_y + i as i32 * CELL_Y;
                // 两个格点之间密度是直线，找最后一个大于 0 的整数高度
                density.get(i + 1).map_or(low, |&above| low + (1..CELL_Y).take_while(|&k| density[i] + (above - density[i]) * k as f32 / CELL_Y as f32 > 0.0).count() as i32)
            }
        };
        context.release(density);
        let biome = self.noise_biome(x >> 2, top >> 2, z >> 2);
        let water = (top + 1 < self.settings().sea_level).then_some(self.settings().sea_level);
        SurfacePoint { top, block: self.surface_block(biome, x, top, z, water), biome }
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
