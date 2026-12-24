//! 自带的一份世界：3×3 个区块，带高度图。游戏里可以换成别的 [`WorldGenLevel`]。

use std::sync::Arc;

use structure::{BlockPos, Heightmap};

use super::blocks::{B, State};
use super::data::FeatureData;
use super::world::WorldGenLevel;
use crate::{BiomeKey, Chunk, Error, RandomSource, biome};

const HEIGHTMAPS: usize = 6;

/// 高度图的下标，和它看方块的哪一种性质（[`FeatureData::heightmap_bits`]）。
fn kind(h: Heightmap) -> (usize, u8) {
    match h {
        Heightmap::WorldSurfaceWg => (0, 1),
        Heightmap::OceanFloorWg => (1, 2),
        Heightmap::WorldSurface => (2, 1),
        Heightmap::OceanFloor => (3, 2),
        Heightmap::MotionBlocking => (4, 4),
        Heightmap::MotionBlockingNoLeaves => (5, 8),
    }
}

/// 装饰时会跟着方块变的高度图；`_WG` 两种停在地形铺好的时候，照原版。
const LIVE: [(usize, u8); 4] = [(2, 1), (3, 2), (4, 4), (5, 8)];

/// 一个区块的方块状态和高度图。
#[derive(Clone)]
pub struct FeatureChunk {
    cx: i32,
    cz: i32,
    min_y: i32,
    height: i32,
    /// 下标 y + (x + z*16)*height。
    blocks: Vec<State>,
    /// 每列第一个空格的 y，下标 高度图*256 + x + z*16。
    heights: Vec<i32>,
}

impl FeatureChunk {
    /// 从铺好地表的地形来。方块表里没有的方块报错。
    pub fn new(data: &FeatureData, chunk: &Chunk) -> Result<Self, Error> {
        let mut known: Vec<(crate::BlockState, State)> = Vec::new();
        let mut last = (crate::BlockState::AIR, State::AIR);
        let mut blocks = Vec::with_capacity(256 * chunk.height() as usize);
        for i in 0..256 {
            for y in chunk.min_y()..chunk.min_y() + chunk.height() {
                let block = chunk.get(i % 16, y, i / 16);
                if block != last.0 {
                    last = match known.iter().find(|k| k.0 == block) {
                        Some(found) => *found,
                        None => {
                            let state = State::from_levelgen(block).ok_or_else(|| Error(format!("方块表里没有 {}", block.name())))?;
                            known.push((block, state));
                            (block, state)
                        }
                    };
                }
                blocks.push(last.1);
            }
        }
        Ok(Self::from_blocks(data, [chunk.cx, chunk.cz], chunk.min_y(), chunk.height(), blocks))
    }

    /// 直接给方块状态：`block(x, y, z)`，x、z 是区块内的 0..16，y 是世界坐标。
    pub fn from_fn(data: &FeatureData, [cx, cz]: [i32; 2], min_y: i32, height: i32, mut block: impl FnMut(i32, i32, i32) -> State) -> Self {
        let mut blocks = Vec::with_capacity(256 * height as usize);
        for i in 0..256 {
            for y in min_y..min_y + height {
                blocks.push(block(i % 16, y, i / 16));
            }
        }
        Self::from_blocks(data, [cx, cz], min_y, height, blocks)
    }

    fn from_blocks(data: &FeatureData, [cx, cz]: [i32; 2], min_y: i32, height: i32, blocks: Vec<State>) -> Self {
        let mut heights = vec![min_y; HEIGHTMAPS * 256];
        for (column, states) in blocks.chunks_exact(height as usize).enumerate() {
            let mut missing = 15;
            for (y, state) in states.iter().enumerate().rev() {
                let found = data.heightmap_bits(*state) & missing;
                if found != 0 {
                    for (i, bit) in [(0, 1), (1, 2)].into_iter().chain(LIVE) {
                        if found & bit != 0 {
                            heights[i * 256 + column] = min_y + y as i32 + 1;
                        }
                    }
                    missing &= !found;
                    if missing == 0 {
                        break;
                    }
                }
            }
        }
        Self { cx, cz, min_y, height, blocks, heights }
    }

    pub fn pos(&self) -> [i32; 2] {
        [self.cx, self.cz]
    }

    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let dy = y - self.min_y;
        (dy >= 0 && dy < self.height).then(|| (dy + ((x & 15) + (z & 15) * 16) * self.height) as usize)
    }

    /// 世界坐标，只看 x、z 的低 4 位。高度范围以外是虚空空气。
    pub fn get(&self, x: i32, y: i32, z: i32) -> State {
        self.index(x, y, z).map_or_else(|| B.void_air.default_state(), |i| self.blocks[i])
    }

    /// 放一个方块，更新高度图。高度范围以外的不放。
    pub fn set(&mut self, data: &FeatureData, x: i32, y: i32, z: i32, state: State) {
        let Some(i) = self.index(x, y, z) else { return };
        self.blocks[i] = state;
        let column = ((x & 15) + (z & 15) * 16) as usize;
        let bits = data.heightmap_bits(state);
        for (map, bit) in LIVE {
            let first = self.heights[map * 256 + column];
            if y <= first - 2 {
                continue;
            }
            if bits & bit != 0 {
                if y >= first {
                    self.heights[map * 256 + column] = y + 1;
                }
            } else if first - 1 == y {
                let states = &self.blocks[column * self.height as usize..][..(y - self.min_y) as usize];
                let top = states.iter().rposition(|s| data.heightmap_bits(*s) & bit != 0);
                self.heights[map * 256 + column] = self.min_y + top.map_or(0, |t| t as i32 + 1);
            }
        }
    }

    pub fn surface(&self, heightmap: Heightmap, x: i32, z: i32) -> i32 {
        self.heights[kind(heightmap).0 * 256 + ((x & 15) + (z & 15) * 16) as usize]
    }
}

/// 装饰一个区块时的世界：中心区块加周围一圈，都能写。区块写到时才复制，原来的不动。
pub struct Region<'a> {
    data: &'a FeatureData,
    /// 下标 (dx+1) + (dz+1)*3。
    chunks: [Arc<FeatureChunk>; 9],
    before: [Arc<FeatureChunk>; 9],
    seed: i64,
    sea_level: i32,
    zoom_seed: i64,
    /// 四分之一格坐标的群系。
    noise_biome: &'a (dyn Fn(i32, i32, i32) -> BiomeKey + 'a),
    random: RandomSource,
    touched: Vec<BlockPos>,
}

impl<'a> Region<'a> {
    /// `chunks` 的下标是 (dx+1) + (dz+1)*3；`noise_biome` 按四分之一格坐标给群系，y 已经收在世界高度里。
    pub fn new(
        data: &'a FeatureData,
        chunks: [Arc<FeatureChunk>; 9],
        seed: i64,
        sea_level: i32,
        noise_biome: &'a (dyn Fn(i32, i32, i32) -> BiomeKey + 'a),
    ) -> Self {
        let center = &chunks[4];
        for (i, c) in chunks.iter().enumerate() {
            let want = [center.cx + i as i32 % 3 - 1, center.cz + i as i32 / 3 - 1];
            assert_eq!((c.pos(), c.min_y, c.height), (want, center.min_y, center.height), "第 {i} 个区块不对");
        }
        let world = RandomSource::xoroshiro(seed).fork_positional();
        let random = world.from_hash_of("minecraft:worldgen_region_random").fork_positional().at(center.cx * 16, 0, center.cz * 16);
        let zoom_seed = biome::zoom_seed(seed);
        Self { data, before: chunks.clone(), chunks, seed, sea_level, zoom_seed, noise_biome, random, touched: Vec::new() }
    }

    /// 换掉 `level.getRandom()` 的随机数，对照测试用。
    pub fn with_random(mut self, random: RandomSource) -> Self {
        self.random = random;
        self
    }

    fn chunk(&self, x: i32, z: i32) -> Option<usize> {
        let center = &self.chunks[4];
        let (dx, dz) = ((x >> 4) - center.cx + 1, (z >> 4) - center.cz + 1);
        ((0..3).contains(&dx) && (0..3).contains(&dz)).then_some((dx + dz * 3) as usize)
    }

    /// 和开始时不一样的方块，按 x、z、y 排。
    pub fn changes(&self) -> Vec<(BlockPos, State)> {
        let mut touched = self.touched.clone();
        touched.sort_unstable_by_key(|p| (p.x, p.z, p.y));
        touched.dedup();
        let changed = |p: BlockPos| {
            let i = self.chunk(p.x, p.z)?;
            let now = self.chunks[i].get(p.x, p.y, p.z);
            (now != self.before[i].get(p.x, p.y, p.z)).then_some((p, now))
        };
        touched.into_iter().filter_map(changed).collect()
    }

    /// 装饰完的九个区块，次序同 [`Region::new`]。
    pub fn into_chunks(self) -> [Arc<FeatureChunk>; 9] {
        self.chunks
    }
}

impl WorldGenLevel for Region<'_> {
    fn min_y(&self) -> i32 {
        self.chunks[4].min_y
    }

    fn height(&self) -> i32 {
        self.chunks[4].height
    }

    fn sea_level(&self) -> i32 {
        self.sea_level
    }

    fn seed(&self) -> i64 {
        self.seed
    }

    /// 3×3 以外当成空气；原版读到那里会崩溃，正常的地物不会去读。
    fn get_block(&self, p: BlockPos) -> State {
        self.chunk(p.x, p.z).map_or(State::AIR, |i| self.chunks[i].get(p.x, p.y, p.z))
    }

    fn set_block(&mut self, p: BlockPos, state: State) -> bool {
        let Some(i) = self.chunk(p.x, p.z) else { return false };
        if p.y >= self.min_y() && p.y < self.min_y() + self.height() {
            Arc::make_mut(&mut self.chunks[i]).set(self.data, p.x, p.y, p.z, state);
            self.touched.push(p);
        }
        true
    }

    fn surface(&self, heightmap: Heightmap, x: i32, z: i32) -> i32 {
        self.chunk(x, z).map_or(self.min_y(), |i| self.chunks[i].surface(heightmap, x, z))
    }

    fn biome(&self, p: BlockPos) -> BiomeKey {
        let [x, y, z] = biome::zoom(self.zoom_seed, p.x, p.y, p.z);
        let (low, high) = (self.min_y() >> 2, (self.min_y() + self.height() >> 2) - 1);
        (self.noise_biome)(x, y.clamp(low, high), z)
    }

    fn random(&mut self) -> &mut RandomSource {
        &mut self.random
    }
}
