// 照抄原版 26.3 net/minecraft/world/level/levelgen/NoiseBasedChunkGenerator.java 的 doFill、buildSurface，和 Aquifer.createDisabled、ChunkGenerator 填群系的次序
// 改动：没有含水层、洞穴雕刻和矿脉；多一个只算地表上下一段的入口（design.md D6、D7、D9）。

use std::collections::HashMap;

use structure::Beardifier;

use crate::biome::{self, ChunkBiomes};
use crate::climate::{MultiNoiseBiomeSource, Target, quantize};
use crate::data::WorldgenData;
use crate::material::MaterialSystem;
use crate::sampler::{Sampler, SamplerContext};
use crate::settings::NoiseGeneratorSettings;
use crate::state::RandomState;
use crate::volume::DensityVolume;
use crate::{BiomeKey, BlockState, Error};

/// 主世界密度插值格的高度。
const CELL: i32 = 8;
/// 只算一段时，预估地表高度上下各多算这么多，要是 [`CELL`] 的倍数。
const BAND_MARGIN: i32 = 24;

/// 一个区块（或其中一段高度）的方块。
#[derive(Clone)]
pub struct Chunk {
    pub(crate) cx: i32,
    pub(crate) cz: i32,
    min_y: i32,
    height: i32,
    /// 下标 y + (x + z*16)*height。
    blocks: Vec<BlockState>,
    /// 每列最高的非空气方块再往上一格。
    tops: [i32; 256],
}

impl Chunk {
    fn empty(cx: i32, cz: i32, min_y: i32, height: i32) -> Self {
        Self { cx, cz, min_y, height, blocks: vec![BlockState::AIR; 256 * height as usize], tops: [min_y; 256] }
    }

    /// 高度范围往上扩到 `high`，新的部分是空气。
    fn raise(&mut self, high: i32) {
        let (old, height) = (self.height as usize, high - self.min_y);
        if height <= self.height {
            return;
        }
        let mut blocks = vec![BlockState::AIR; 256 * height as usize];
        for (to, from) in blocks.chunks_exact_mut(height as usize).zip(self.blocks.chunks_exact(old)) {
            to[..old].copy_from_slice(from);
        }
        (self.blocks, self.height) = (blocks, height);
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    fn index(&self, x: usize, y: i32, z: usize) -> Option<usize> {
        let dy = y - self.min_y;
        (dy >= 0 && dy < self.height).then(|| dy as usize + (x + z * 16) * self.height as usize)
    }

    /// x、z 是区块内的 0..16，y 是世界坐标；高度范围以外是空气。
    #[inline]
    pub fn get(&self, x: usize, y: i32, z: usize) -> BlockState {
        self.index(x, y, z).map_or(BlockState::AIR, |i| self.blocks[i])
    }

    pub(crate) fn top(&self, x: usize, z: usize) -> i32 {
        self.tops[x + z * 16]
    }

    /// 高度范围以外的不放，照原版。
    pub(crate) fn set(&mut self, x: usize, y: i32, z: usize, state: BlockState) {
        let Some(i) = self.index(x, y, z) else { return };
        self.blocks[i] = state;
        let top = self.top(x, z);
        if !state.is_air() {
            self.tops[x + z * 16] = top.max(y + 1);
        } else if y + 1 == top {
            self.tops[x + z * 16] = (self.min_y..y).rev().find(|&y| !self.get(x, y, z).is_air()).map_or(self.min_y, |y| y + 1);
        }
    }
}

/// 一个区块和周围八个区块的群系。连着生成一片区块时，调用方留着算过的 [`ChunkBiomes`] 拼出来，不用重算。
pub struct Neighborhood<'a>(
    /// 下标（dx+1）+（dz+1）*3。
    pub [&'a ChunkBiomes; 9],
);

/// 铺地表时按方块位置查群系：这个区块加外面一圈四分之一格。
pub(crate) struct BiomeView {
    seed: i64,
    min: [i32; 3],
    height: i32,
    /// 下标 y + (x + z*6)*height。
    biomes: Vec<BiomeKey>,
    possible: Vec<BiomeKey>,
}

impl BiomeView {
    fn new(seed: i64, around: &Neighborhood) -> Self {
        let center = around.0[4];
        let min = [center.min[0] - 1, center.min[1], center.min[2] - 1];
        let height = center.height;
        let mut biomes = Vec::with_capacity(36 * height as usize);
        for z in 0..6 {
            for x in 0..6 {
                let (qx, qz) = (min[0] + x, min[2] + z);
                let chunk = around.0[((x + 3) / 4 + (z + 3) / 4 * 3) as usize];
                let start = ((qx - chunk.min[0]) + (qz - chunk.min[2]) * 4) * height;
                biomes.extend_from_slice(&chunk.biomes[start as usize..(start + height) as usize]);
            }
        }
        let mut possible: Vec<BiomeKey> = Vec::new();
        for b in &biomes {
            if possible.last() != Some(b) && !possible.contains(b) {
                possible.push(*b);
            }
        }
        Self { seed, min, height, biomes, possible }
    }

    /// 到处都是同一个群系。
    fn single(biome: BiomeKey) -> Self {
        Self { seed: 0, min: [0; 3], height: 1, biomes: Vec::new(), possible: vec![biome] }
    }

    /// 方块位置（世界坐标，在这个区块里）的群系。
    pub fn get(&self, x: i32, y: i32, z: i32) -> BiomeKey {
        if let [only] = self.possible[..] {
            return only;
        }
        let [qx, qy, qz] = biome::zoom(self.seed, x, y, z);
        let y = (qy - self.min[1]).clamp(0, self.height - 1);
        self.biomes[(y + ((qx - self.min[0]) + (qz - self.min[2]) * 6) * self.height) as usize]
    }

    /// `biome` 最低能在哪一层出现；没有时是 None。
    fn lowest(&self, biome: BiomeKey) -> Option<i32> {
        if !self.possible.contains(&biome) {
            return None;
        }
        let row = self.biomes.chunks_exact(self.height as usize).filter_map(|c| c.iter().position(|b| *b == biome)).min();
        // 边界的抖动最多往下错一个四分之一格
        Some(row.map_or(i32::MIN, |r| (self.min[1] + r as i32 - 1) * 4))
    }

    /// 查得到的全部群系。
    pub fn possible(&self) -> &[BiomeKey] {
        &self.possible
    }
}

/// 一个种子、一份噪声设置的地形生成器，可以多线程共用。
pub struct ChunkGenerator {
    settings: NoiseGeneratorSettings,
    state: RandomState,
    pub(crate) source: MultiNoiseBiomeSource,
    pub(crate) climate: Vec<Sampler>,
    surface_level: Sampler,
    final_density: Sampler,
    /// 密度的上界，比密度便宜得多；噪声设置不是认识的样子时没有。
    ceiling: Option<Sampler>,
    material: MaterialSystem,
    zoom_seed: i64,
}

impl ChunkGenerator {
    pub fn new(data: &WorldgenData, settings: NoiseGeneratorSettings, biomes: MultiNoiseBiomeSource, seed: i64) -> Result<Self, Error> {
        let state = RandomState::new(data, &settings, seed)?;
        let router = &settings.noise_router;
        let climate = router.climate().iter().map(|f| state.sampler(f)).collect();
        let (surface_level, final_density) = (state.sampler(router.chunk_surface_level()), state.sampler(router.final_density()));
        let ceiling = crate::settings::ceiling(router.final_density()).map(|f| state.sampler(&f));
        let mut known = HashMap::new();
        for (_, key) in biomes.parameters() {
            if !known.contains_key(key) {
                known.insert(*key, data.biome(key.name())?);
            }
        }
        let material = MaterialSystem::new(&state, &settings, known)?;
        Ok(Self { settings, state, source: biomes, climate, surface_level, final_density, ceiling, material, zoom_seed: biome::zoom_seed(seed) })
    }

    pub fn state(&self) -> &RandomState {
        &self.state
    }

    pub fn settings(&self) -> &NoiseGeneratorSettings {
        &self.settings
    }

    /// 出生区块：离原点近、气候合适的地方。
    pub fn origin(&self) -> (i32, i32) {
        crate::spawn::origin(&self.state, &self.settings.spawn_target)
    }

    /// 地形密度，大于 0 的是石头。给 `surface.rs` 用。
    pub(crate) fn sample_density(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        self.final_density.sample_volume(context, output, volume);
    }

    /// 密度的上界：不大于 0 的地方一定是空的。没有就返回 false，`output` 不动。给 `surface.rs` 用。
    pub(crate) fn sample_ceiling(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) -> bool {
        self.ceiling.as_ref().inspect(|c| c.sample_volume(context, output, volume)).is_some()
    }

    /// 预估的地面高度（没算三维噪声），`volume` 只能有一层。给 `surface.rs` 用。
    pub(crate) fn sample_surface_level(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        self.surface_level.sample_volume(context, output, volume);
    }

    /// 四周都是 `biome` 的平地上，(x, y, z) 是最高的实心方块时铺什么。`water` = 上面水面的高度（水面方块的 y 加一）。
    pub(crate) fn surface_block(&self, biome: BiomeKey, x: i32, y: i32, z: i32, water: Option<i32>) -> BlockState {
        self.material.surface_block(&BiomeView::single(biome), [x, y, z], water, &self.surface_level)
    }

    /// 单独查一个四分之一格的群系。和 [`Self::chunk_biomes`] 走的浮点路径不同，极少数边界上结果可能不一样，原版也是。
    pub fn noise_biome(&self, qx: i32, qy: i32, qz: i32) -> BiomeKey {
        let mut context = SamplerContext::uncached();
        let mut target = Target::default();
        for (t, sampler) in target.iter_mut().zip(&self.climate) {
            *t = quantize(sampler.sample_value(&mut context, qx * 4, qy * 4, qz * 4));
        }
        self.source.find(&target, &mut None)
    }

    /// 可能出现的群系（`BiomeSource.possibleBiomes`），不重复，按参数表里第一次出现的先后。
    pub fn possible_biomes(&self) -> Vec<BiomeKey> {
        let mut out: Vec<BiomeKey> = Vec::new();
        for (_, b) in self.source.parameters() {
            if !out.contains(b) {
                out.push(*b);
            }
        }
        out
    }

    pub fn chunk_biomes(&self, cx: i32, cz: i32) -> ChunkBiomes {
        self.biome_sections(cx, cz, 0, self.settings.height / 16)
    }

    /// 同 [`Self::chunk_biomes`]，只算查高度 `y` 的方块（[`Self::biome_with`]）用得到的那一两段。
    /// 只有气候和两个群系一样近的地方，结果才可能和算整个区块的不一样。
    pub fn chunk_biomes_at(&self, cx: i32, cz: i32, y: i32) -> ChunkBiomes {
        // [`biome::zoom`] 取到的是 (y - 2) >> 2 和它上面一层
        let low = ((y - 2) >> 2) - (self.settings.min_y >> 2);
        let last = self.settings.height / 16 - 1;
        let [from, to] = [low, low + 1].map(|q| (q >> 2).clamp(0, last));
        self.biome_sections(cx, cz, from, to - from + 1)
    }

    /// 从下往上第 `from` 段起的 `count` 段（一段 16 格高）。
    fn biome_sections(&self, cx: i32, cz: i32, from: i32, count: i32) -> ChunkBiomes {
        let min = [cx * 4, (self.settings.min_y >> 2) + from * 4, cz * 4];
        let height = count * 4;
        let volume = DensityVolume::new([4, height, 4], min.map(|v| v * 4), [4; 3]);
        let mut context = SamplerContext::cached();
        let size = volume.size();
        let mut values = vec![0.0; size * 6];
        for (out, sampler) in values.chunks_exact_mut(size).zip(&self.climate) {
            sampler.sample_volume(&mut context, out, &volume);
        }
        // 次序照原版：从下往上每 4 层一段，段里 x、y、z。并列时取上一次的结果，所以次序有影响。
        let mut last = None;
        let mut biomes = vec![BiomeKey::of("minecraft:plains"); size];
        let mut previous: Option<(Target, BiomeKey)> = None;
        for section in 0..height / 4 {
            for x in 0..4 {
                for y in 0..4 {
                    for z in 0..4 {
                        let i = volume.index(x, section * 4 + y, z);
                        let target: Target = std::array::from_fn(|d| values.get(i + d * size).map_or(0, |v| quantize(*v)));
                        biomes[i] = match previous {
                            Some((t, b)) if t == target => b,
                            _ => self.source.find(&target, &mut last),
                        };
                        previous = Some((target, biomes[i]));
                    }
                }
            }
        }
        ChunkBiomes { min, height, biomes }
    }

    /// 方块位置的群系：在四分之一格的群系上加了抖动的边界。
    pub fn biome(&self, x: i32, y: i32, z: i32) -> BiomeKey {
        let [qx, qy, qz] = biome::zoom(self.zoom_seed, x, y, z);
        self.chunk_biomes(qx >> 2, qz >> 2).get(qx, qy, qz)
    }

    /// 同 [`Self::biome`]，那个区块的群系由调用方给（留着算过的，不用重算）。
    pub fn biome_with<B: std::ops::Deref<Target = ChunkBiomes>>(&self, x: i32, y: i32, z: i32, chunk: impl FnOnce(i32, i32) -> B) -> BiomeKey {
        let [qx, qy, qz] = biome::zoom(self.zoom_seed, x, y, z);
        chunk(qx >> 2, qz >> 2).get(qx, qy, qz)
    }

    /// 只填石头、水、岩浆、空气。
    pub fn fill(&self, cx: i32, cz: i32) -> Chunk {
        self.fill_range(&mut SamplerContext::cached(), cx, cz, self.settings.min_y, self.settings.height, None)
    }

    /// `beard`：结构对地形的改动，逐方块加在最终密度上。官方预设的最终密度最外层是 `add(…, beardifier)`，
    /// 在插值之后（`NoiseRouterData`）；这里的最终密度把那个节点编成了 0，在这里补上。
    fn fill_range(&self, context: &mut SamplerContext, cx: i32, cz: i32, min_y: i32, height: i32, beard: Option<&Beardifier>) -> Chunk {
        let s = &self.settings;
        let volume = DensityVolume::blocks(16, height, 16, cx * 16, min_y, cz * 16);
        let mut density = context.acquire(volume.size());
        self.final_density.sample_volume(context, &mut density, &volume);
        if let Some(beard) = beard {
            for (i, column) in density.chunks_exact_mut(height as usize).enumerate() {
                let (x, z) = (cx * 16 + i as i32 % 16, cz * 16 + i as i32 / 16);
                for (y, d) in (min_y..).zip(column) {
                    *d += beard.sample(x, y, z);
                }
            }
        }
        let mut chunk = Chunk::empty(cx, cz, min_y, height);
        // 没有含水层时，密度不大于 0 的地方按高度填
        let empty: Vec<BlockState> = (min_y..min_y + height)
            .map(|y| match y {
                _ if y < s.sea_level.min(-54) => BlockState::LAVA,
                _ if y < s.sea_level => s.default_fluid,
                _ => BlockState::AIR,
            })
            .collect();
        let columns = chunk.blocks.chunks_exact_mut(height as usize).zip(density.chunks_exact(height as usize));
        for ((blocks, density), top) in columns.zip(&mut chunk.tops) {
            for ((block, &d), &empty) in blocks.iter_mut().zip(density).zip(&empty) {
                *block = if d > 0.0 { s.default_block } else { empty };
            }
            *top = min_y + blocks.iter().rposition(|b| !b.is_air()).map_or(0, |i| i as i32 + 1);
        }
        context.release(density);
        chunk
    }

    /// 一列的地面高度，不生成区块：（最高的实心方块上面一格，最高的不是空气的方块上面一格），
    /// 即原版 `ChunkGenerator.getBaseHeight` 按 `OCEAN_FLOOR_WG`、`WORLD_SURFACE_WG` 问的。不铺地表、不带结构对地形的改动
    /// （原版算高度时 `Beardifier` 传的是空的），所以结构选址可以用它而不会绕回来。
    pub fn base_heights(&self, context: &mut SamplerContext, x: i32, z: i32) -> (i32, i32) {
        let s = &self.settings;
        let volume = DensityVolume::blocks(1, s.height, 1, x, s.min_y, z);
        let mut density = context.acquire(volume.size());
        self.final_density.sample_volume(context, &mut density, &volume);
        let floor = s.min_y + density.iter().rposition(|&d| d > 0.0).map_or(0, |i| i as i32 + 1);
        context.release(density);
        // 没有含水层：海平面以下密度不大于 0 的地方都是水
        (floor, floor.max(s.sea_level))
    }

    /// 填好并铺上地表。
    pub fn generate(&self, cx: i32, cz: i32) -> Chunk {
        self.around(cx, cz, |around| self.generate_with(cx, cz, around))
    }

    /// 同 [`Self::generate`]，群系由调用方给。
    pub fn generate_with(&self, cx: i32, cz: i32, around: &Neighborhood) -> Chunk {
        let mut context = SamplerContext::cached();
        let mut chunk = self.fill_range(&mut context, cx, cz, self.settings.min_y, self.settings.height, None);
        self.material.build_surface(&mut chunk, &BiomeView::new(self.zoom_seed, around), &self.surface_level, &mut context);
        chunk
    }

    fn around<R>(&self, cx: i32, cz: i32, f: impl FnOnce(&Neighborhood) -> R) -> R {
        let biomes: [ChunkBiomes; 9] = std::array::from_fn(|i| self.chunk_biomes(cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1));
        f(&Neighborhood(biomes.each_ref()))
    }

    /// 铺好地表，但只算地表上下一段，段以下除了基岩和深板岩全是默认方块。给底层取法用：地下是实心的。
    pub fn generate_band(&self, cx: i32, cz: i32) -> Chunk {
        self.around(cx, cz, |around| self.generate_band_with(cx, cz, around))
    }

    /// 同 [`Self::generate_band`]，群系由调用方给。
    pub fn generate_band_with(&self, cx: i32, cz: i32, around: &Neighborhood) -> Chunk {
        self.band(cx, cz, around, None)
    }

    /// 同 [`Self::generate_band_with`]，地形照结构改过（原版 `Beardifier`）。段另外盖住 `beard` 影响得到的高度：
    /// 结构可以把地面以上填起来、把地下挖空。
    pub fn generate_band_bearded(&self, cx: i32, cz: i32, around: &Neighborhood, beard: &Beardifier) -> Chunk {
        self.band(cx, cz, around, Some(beard))
    }

    fn band(&self, cx: i32, cz: i32, around: &Neighborhood, beard: Option<&Beardifier>) -> Chunk {
        let s = &self.settings;
        let biomes = BiomeView::new(self.zoom_seed, around);
        let mut context = SamplerContext::cached();
        let mut levels = context.acquire(256);
        self.surface_level.sample_volume(&mut context, &mut levels, &DensityVolume::blocks(16, 1, 16, cx * 16, 0, cz * 16));
        let (lowest, highest) = levels.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        context.release(levels);

        // 上下界按插值格对齐，采样结果才和整列一样
        let (world_low, world_high) = (s.min_y, s.min_y + s.height);
        let align = |y: i32| world_low + (y - world_low).div_euclid(CELL) * CELL;
        let mut low = align(lowest as i32 - BAND_MARGIN).clamp(world_low, world_high - CELL);
        // 地下的规则（`material_rule/overworld/underground.json`）只有这一种群系会把石头换掉：段要盖住它
        if let Some(y) = biomes.lowest(BiomeKey::of("minecraft:sulfur_caves")) {
            low = low.min(align(y.max(world_low)));
        }
        let mut high = align((highest as i32).max(s.sea_level) + BAND_MARGIN).clamp(low + CELL, world_high);
        if let Some(b) = beard.and_then(|b| b.affected_box()) {
            low = low.min(align(b.min.y).clamp(world_low, world_high - CELL));
            high = high.max(align(b.max.y + CELL).clamp(low + CELL, world_high));
        }
        let mut chunk = loop {
            let chunk = self.fill_range(&mut context, cx, cz, low, high - low, beard);
            let rows = |mut ys: std::ops::Range<i32>, ok: fn(BlockState) -> bool| ys.all(|y| (0..256).all(|i| ok(chunk.get(i % 16, y, i / 16))));
            // 预估的高度没算三维噪声；顶上还有东西、底下还有空的，就再放宽
            let low_ok = low == world_low || rows(low..low + CELL, BlockState::is_solid);
            let high_ok = high == world_high || rows(high - CELL..high, BlockState::is_air);
            if low_ok && high_ok {
                break chunk;
            }
            if !low_ok {
                low = (low - BAND_MARGIN).max(world_low);
            }
            if !high_ok {
                high = (high + BAND_MARGIN).min(world_high);
            }
        };
        chunk.raise(align(self.material.extension_top(biomes.possible()) + CELL).min(world_high));
        self.material.build_surface(&mut chunk, &biomes, &self.surface_level, &mut context);
        chunk
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::density::DensityFunction;

    /// 硫磺洞穴的地下规则会把很深的石头换掉，段要盖住它：段以下只剩石头、深板岩和基岩。
    #[test]
    fn jar_band_covers_sulfur_caves() {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let data = WorldgenData::open(&jar).unwrap();
        let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
        let g = ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), 12345).unwrap();
        let (whole, band) = (g.generate(-142, 26), g.generate_band(-142, 26));
        let mut deep = 0;
        for y in whole.min_y()..band.min_y() + band.height() {
            for i in 0..256 {
                let want = whole.get(i % 16, y, i / 16);
                deep += (y < 40 && want.name() == "minecraft:cinnabar") as u32;
                if y >= band.min_y() {
                    assert_eq!(band.get(i % 16, y, i / 16), want, "{},{y},{}", i % 16, i / 16);
                } else {
                    assert!(["minecraft:stone", "minecraft:deepslate", "minecraft:bedrock"].contains(&want.name()), "段底 {} 以下的 {},{y},{} 是 {}", band.min_y(), i % 16, i / 16, want.name());
                }
            }
        }
        assert!(deep > 0, "前提：这个区块的地下有朱砂");
    }

    fn overworld(seed: i64) -> ChunkGenerator {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let data = WorldgenData::open(&jar).unwrap();
        let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
        ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), seed).unwrap()
    }

    /// 一列的地面高度和整块填出来的（铺地表之前）逐列相同。
    #[test]
    fn jar_base_heights_match_filled_chunk() {
        let g = overworld(12345);
        let mut context = SamplerContext::cached();
        let (mut wet, mut dry) = (0, 0);
        for (cx, cz) in [(0, 0), (-26, -26), (7, 68), (-142, 26), (40, -3), (12, 30)] {
            let chunk = g.fill(cx, cz);
            for i in 0..256usize {
                let column = |ok: fn(BlockState) -> bool| (chunk.min_y()..chunk.min_y() + chunk.height()).rev().find(|&y| ok(chunk.get(i % 16, y, i / 16))).map_or(chunk.min_y(), |y| y + 1);
                let want = (column(BlockState::is_solid), column(|b| !b.is_air()));
                let (x, z) = (cx * 16 + (i % 16) as i32, cz * 16 + (i / 16) as i32);
                assert_eq!(g.base_heights(&mut context, x, z), want, "{x},{z}");
                if want.0 < want.1 { wet += 1 } else { dry += 1 }
            }
        }
        assert!(wet > 0 && dry > 0, "前提：有水下的列也有陆地的列（{wet}，{dry}）");
    }

    /// 结构对地形的改动只出现在它影响得到的列里；片的正下方被填实。
    #[test]
    fn jar_beard_only_changes_columns_it_reaches() {
        use structure::beardifier::Rigid;
        use structure::{BoundingBox, TerrainAdjustment};
        let g = overworld(12345);
        let (cx, cz) = (12, 30);
        let plain = g.generate_band(cx, cz);
        let ground = (0..256).map(|i| plain.tops[i]).max().unwrap();
        // 一片悬在最高的地面上面 6 格，只盖住区块的西北角
        let piece = BoundingBox::new(cx * 16, ground + 6, cz * 16, cx * 16 + 5, ground + 10, cz * 16 + 5);
        let beard = Beardifier::new(vec![Rigid { bounding_box: piece, terrain_adjustment: TerrainAdjustment::BeardThin, ground_level_delta: 0 }], Vec::new(), Some(piece.inflated_by(24)));
        let bearded = g.around(cx, cz, |around| g.generate_band_bearded(cx, cz, around, &beard));
        let ys = |c: &Chunk| c.min_y()..c.min_y() + c.height();
        assert!(ys(&bearded).start <= ys(&plain).start && ys(&bearded).end >= ys(&plain).end && ys(&bearded).end > piece.max.y, "段要盖住结构");
        // 段以下是实心的，段以上是空的
        let solid = |c: &Chunk, i: usize, y: i32| y < c.min_y() || y < c.min_y() + c.height() && c.get(i % 16, y, i / 16).is_solid();
        let (mut changed, mut filled) = (0, 0);
        for i in 0..256usize {
            let (x, z) = (cx * 16 + (i % 16) as i32, cz * 16 + (i / 16) as i32);
            let reached = ys(&bearded).any(|y| beard.sample(x, y, z) != 0.0);
            let differ = ys(&bearded).filter(|&y| solid(&plain, i, y) != solid(&bearded, i, y)).count();
            assert!(reached || differ == 0, "{x},{z} 够不着却变了 {differ} 格");
            changed += differ;
            if i % 16 < 6 && i / 16 < 6 {
                filled += solid(&bearded, i, piece.min.y - 1) as usize;
            }
        }
        assert!(changed >= 20, "只变了 {changed} 格");
        assert!(filled >= 30, "片的正下方 36 格里只有 {filled} 格是实心的");
    }

    /// 预估的地表高度比实际高很多时，段往下放宽到底下全是石头为止，段里的方块和整列一样。
    #[test]
    fn jar_band_goes_down_to_solid_ground() {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let data = WorldgenData::open(&jar).unwrap();
        let mut settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
        settings.noise_router.functions[6] = Arc::new(DensityFunction::Constant(200.0));
        let g = ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), 0).unwrap();
        let (whole, band) = (g.generate(0, 0), g.generate_band(0, 0));
        assert!((0..256).all(|i| band.get(i % 16, band.min_y(), i / 16).is_solid()), "段底 {} 不全是方块", band.min_y());
        for y in band.min_y()..band.min_y() + band.height() {
            for i in 0..256 {
                assert_eq!(band.get(i % 16, y, i / 16), whole.get(i % 16, y, i / 16), "{},{y},{}", i % 16, i / 16);
            }
        }
    }
}
