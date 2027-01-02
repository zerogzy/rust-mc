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

/// 写到存着的一段外面时多放大这么多，免得一格一格地长。
const GROW: i32 = 16;

/// 一个区块的方块状态和高度图。只存从 `low` 起的 `rows` 层：再往下到世界底都是石头，再往上到世界顶都是空气。
#[derive(Clone)]
pub struct FeatureChunk {
    cx: i32,
    cz: i32,
    /// 世界的高度范围，不是存着的那一段。
    min_y: i32,
    height: i32,
    low: i32,
    rows: i32,
    /// 下标 (y − low) + (x + z*16)*rows。
    blocks: Vec<State>,
    /// 每列第一个空格的 y，下标 高度图*256 + x + z*16。
    heights: Vec<i32>,
}

/// 压过的 [`FeatureChunk`]，留得多时省内存：一列从下到上多半只有几种方块。
#[derive(Clone)]
pub struct PackedChunk {
    pos: [i32; 2],
    world: [i32; 2],
    band: [i32; 2],
    /// 一格一格往上（再按列），连着几个一样的方块；不跨列，一串最多 u16 个。
    runs: Box<[(State, u16)]>,
    /// 各种高度图用的是 `heights` 里的第几张：没装饰过的地形上好几张是一样的。
    maps: [u8; HEIGHTMAPS],
    heights: Box<[i16]>,
}

impl PackedChunk {
    /// 占多少内存。
    pub fn bytes(&self) -> usize {
        size_of::<Self>() + size_of_val(&*self.runs) + size_of_val(&*self.heights)
    }

    /// 和压之前逐格相同。
    pub fn unpack(&self) -> FeatureChunk {
        let [low, rows] = self.band;
        let mut blocks = Vec::with_capacity(256 * rows as usize);
        for &(state, n) in &self.runs {
            blocks.extend(std::iter::repeat_n(state, n as usize));
        }
        let heights = self.maps.iter().flat_map(|&m| &self.heights[m as usize * 256..][..256]).map(|&y| y as i32).collect();
        FeatureChunk { cx: self.pos[0], cz: self.pos[1], min_y: self.world[0], height: self.world[1], low, rows, blocks, heights }
    }
}

impl FeatureChunk {
    /// 压起来（[`PackedChunk::unpack`] 还原）。
    pub fn pack(&self) -> PackedChunk {
        let mut runs: Vec<(State, u16)> = Vec::new();
        for column in self.blocks.chunks_exact(self.rows as usize) {
            runs.extend(column.chunk_by(|a, b| a == b).map(|r| (r[0], r.len() as u16)));
        }
        let (mut heights, mut maps) = (Vec::<i16>::new(), [0u8; HEIGHTMAPS]);
        for (map, at) in self.heights.chunks_exact(256).zip(&mut maps) {
            // 世界的高度在 ±2032 以内，i16 放得下
            let map: Vec<i16> = map.iter().map(|&y| y as i16).collect();
            let same = heights.chunks_exact(256).position(|m| *m == *map);
            *at = same.unwrap_or(heights.len() / 256) as u8;
            if same.is_none() {
                heights.extend(map);
            }
        }
        PackedChunk { pos: [self.cx, self.cz], world: [self.min_y, self.height], band: [self.low, self.rows], runs: runs.into(), maps, heights: heights.into() }
    }

    /// 从铺好地表的整个区块来。方块表里没有的方块报错。
    pub fn new(data: &FeatureData, chunk: &Chunk) -> Result<Self, Error> {
        Self::from_band(data, chunk, chunk.min_y(), chunk.height())
    }

    /// 从地表上下一段（[`crate::ChunkGenerator::generate_band_with`]）来，世界的高度范围另外给：段以下当作石头，段以上当作空气。
    pub fn from_band(data: &FeatureData, chunk: &Chunk, min_y: i32, height: i32) -> Result<Self, Error> {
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
        Ok(Self::from_blocks(data, [chunk.cx, chunk.cz], [min_y, height], [chunk.min_y(), chunk.height()], blocks))
    }

    /// 直接给方块状态：`block(x, y, z)`，x、z 是区块内的 0..16，y 是世界坐标。
    pub fn from_fn(data: &FeatureData, [cx, cz]: [i32; 2], min_y: i32, height: i32, mut block: impl FnMut(i32, i32, i32) -> State) -> Self {
        let mut blocks = Vec::with_capacity(256 * height as usize);
        for i in 0..256 {
            for y in min_y..min_y + height {
                blocks.push(block(i % 16, y, i / 16));
            }
        }
        Self::from_blocks(data, [cx, cz], [min_y, height], [min_y, height], blocks)
    }

    fn from_blocks(data: &FeatureData, [cx, cz]: [i32; 2], [min_y, height]: [i32; 2], [low, rows]: [i32; 2], blocks: Vec<State>) -> Self {
        // 一段里全是空的：段以下是石头，第一个空格就是段底
        let mut heights = vec![low; HEIGHTMAPS * 256];
        for (column, states) in blocks.chunks_exact(rows as usize).enumerate() {
            let mut missing = 15;
            for (y, state) in states.iter().enumerate().rev() {
                let found = data.heightmap_bits(*state) & missing;
                if found != 0 {
                    for (i, bit) in [(0, 1), (1, 2)].into_iter().chain(LIVE) {
                        if found & bit != 0 {
                            heights[i * 256 + column] = low + y as i32 + 1;
                        }
                    }
                    missing &= !found;
                    if missing == 0 {
                        break;
                    }
                }
            }
        }
        Self { cx, cz, min_y, height, low, rows, blocks, heights }
    }

    /// 占多少内存。
    pub fn bytes(&self) -> usize {
        size_of::<Self>() + self.blocks.capacity() * size_of::<State>() + self.heights.capacity() * size_of::<i32>()
    }

    pub fn pos(&self) -> [i32; 2] {
        [self.cx, self.cz]
    }

    /// 存着的最低一层和层数。
    pub fn band(&self) -> [i32; 2] {
        [self.low, self.rows]
    }

    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let dy = y - self.low;
        (dy >= 0 && dy < self.rows).then(|| (dy + ((x & 15) + (z & 15) * 16) * self.rows) as usize)
    }

    fn inside(&self, y: i32) -> bool {
        y >= self.min_y && y < self.min_y + self.height
    }

    /// 世界坐标，只看 x、z 的低 4 位。高度范围以外是虚空空气。
    pub fn get(&self, x: i32, y: i32, z: i32) -> State {
        match self.index(x, y, z) {
            Some(i) => self.blocks[i],
            None if !self.inside(y) => B.void_air.default_state(),
            None if y < self.low => B.stone.default_state(),
            None => State::AIR,
        }
    }

    /// 放大存着的一段，盖住 `y`（要在世界的高度范围里）。
    fn grow(&mut self, y: i32) {
        let low = if y < self.low { (y - GROW).max(self.min_y) } else { self.low };
        let high = if y >= self.low + self.rows { (y + 1 + GROW).min(self.min_y + self.height) } else { self.low + self.rows };
        let (rows, below) = (high - low, (self.low - low) as usize);
        let mut blocks = Vec::with_capacity(256 * rows as usize);
        for column in self.blocks.chunks_exact(self.rows as usize) {
            blocks.extend(std::iter::repeat_n(B.stone.default_state(), below));
            blocks.extend_from_slice(column);
            blocks.resize(blocks.len() + rows as usize - below - column.len(), State::AIR);
        }
        (self.low, self.rows, self.blocks) = (low, rows, blocks);
    }

    /// 放一个方块，更新高度图。高度范围以外的不放。
    pub fn set(&mut self, data: &FeatureData, x: i32, y: i32, z: i32, state: State) {
        if !self.inside(y) {
            return;
        }
        if self.index(x, y, z).is_none() {
            self.grow(y);
        }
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
                let states = &self.blocks[column * self.rows as usize..][..(y - self.low) as usize];
                let top = states.iter().rposition(|s| data.heightmap_bits(*s) & bit != 0);
                self.heights[map * 256 + column] = self.low + top.map_or(0, |t| t as i32 + 1);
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
    /// 正在放的是第几个装饰步骤。
    step: u8,
    /// 正在放的是第几棵树（[`Region::plants`] 的下标加一），不在放树时是 0。
    plant: u16,
    /// 每棵树的树干底，按放的先后。
    plants: Vec<BlockPos>,
    /// 写过的格子，按写的先后：位置、步骤、哪棵树。
    touched: Vec<(BlockPos, u8, u16)>,
}

/// 装饰时改动的一格。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub pos: BlockPos,
    pub state: State,
    /// 最后改它的是第几个装饰步骤（`GenerationStep.Decoration` 的序号）。
    pub step: u8,
    /// 最后改它的是哪棵树（[`Region::plants`] 的下标加一）；不是树、倒木、巨型蘑菇写的是 0。
    pub plant: u16,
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
        Self { data, before: chunks.clone(), chunks, seed, sea_level, zoom_seed, noise_biome, random, step: 0, plant: 0, plants: Vec::new(), touched: Vec::new() }
    }

    /// 延迟放模板时，装饰从模板之前开始，但输出列已经包含模板。中心区块的改动要与输出列比较。
    pub fn set_center_baseline(&mut self, chunk: Arc<FeatureChunk>) {
        let center = &self.chunks[4];
        assert_eq!((chunk.pos(), chunk.min_y, chunk.height), (center.pos(), center.min_y, center.height));
        self.before[4] = chunk;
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

    /// 重放用的中心区块写入。原地写回相同状态也要保留，才能覆盖其他区块后来伸进来的方块。
    /// 同一格写过多次时都给最终状态，调用方只关心这一批写完的结果。
    pub fn center_writes(&self) -> impl Iterator<Item = (BlockPos, State)> + '_ {
        let center = &self.chunks[4];
        self.touched.iter().map(|t| t.0).filter(move |p| [p.x >> 4, p.z >> 4] == center.pos())
            .map(move |p| (p, center.get(p.x, p.y, p.z)))
    }

    /// 和开始时不一样的方块，按 x、z、y 排。
    pub fn changes(&self) -> Vec<(BlockPos, State)> {
        self.changes_by_step().into_iter().map(|c| (c.pos, c.state)).collect()
    }

    /// 同 [`Region::changes`]，带上最后是哪个步骤、哪棵树改的。
    pub fn changes_by_step(&self) -> Vec<Change> {
        let mut touched: Vec<(BlockPos, u32)> = self.touched.iter().enumerate().map(|(i, t)| (t.0, i as u32)).collect();
        // 同一格最后一次改的排在最前面留下
        touched.sort_unstable_by_key(|&(p, i)| (p.x, p.z, p.y, std::cmp::Reverse(i)));
        touched.dedup_by_key(|t| t.0);
        let changed = |(pos, i): (BlockPos, u32)| {
            let (_, step, plant) = self.touched[i as usize];
            let i = self.chunk(pos.x, pos.z)?;
            let state = self.chunks[i].get(pos.x, pos.y, pos.z);
            (state != self.before[i].get(pos.x, pos.y, pos.z)).then_some(Change { pos, state, step, plant })
        };
        touched.into_iter().filter_map(changed).collect()
    }

    /// 装饰时放的每棵树（含倒木、巨型蘑菇）的树干底，[`Change::plant`] 减一是这里的下标。没放成的也在。
    pub fn plants(&self) -> &[BlockPos] {
        &self.plants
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
            self.touched.push((p, self.step, self.plant));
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

    fn begin_step(&mut self, step: usize) {
        self.step = step as u8;
    }

    fn begin_plant(&mut self, base: BlockPos) {
        self.plants.push(base);
        // 一个区块里的树到不了六万棵；真到了就不再分组
        self.plant = u16::try_from(self.plants.len()).unwrap_or(0);
    }

    fn end_plant(&mut self) {
        self.plant = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> FeatureData {
        let tag = |list: &str| format!(r#"{{"values":[{list}]}}"#).into_bytes();
        let (solid, leaves) = (tag(r#""minecraft:stone","minecraft:oak_log""#), tag(r#""minecraft:stone","minecraft:oak_log","minecraft:oak_leaves""#));
        FeatureData::from_files([
            ("data/minecraft/tags/block/blocks_motion_in_heightmap_no_leaves.json", &solid[..]),
            ("data/minecraft/tags/block/blocks_motion_in_heightmap.json", &leaves[..]),
        ])
        .unwrap()
    }

    fn state(name: &str) -> State {
        State::by_name(name).unwrap()
    }

    /// 只存一段的区块，读写的结果和存整列的一样，写到段外面也一样。
    #[test]
    fn band_behaves_like_the_whole_chunk() {
        let data = data();
        let ground = |x: i32, z: i32| 60 + (x * 3 + z * 5) % 11;
        let block = |x: i32, y: i32, z: i32| if y <= ground(x, z) { state("minecraft:stone") } else { State::AIR };
        let mut whole = FeatureChunk::from_fn(&data, [2, -1], -64, 384, block);
        let mut blocks = Vec::new();
        for i in 0..256 {
            blocks.extend((48..80).map(|y| block(i % 16, y, i / 16)));
        }
        let mut band = FeatureChunk::from_blocks(&data, [2, -1], [-64, 384], [48, 32], blocks);
        let same = |a: &FeatureChunk, b: &FeatureChunk, when: &str| {
            for i in 0..256 {
                let (x, z) = (i % 16, i / 16);
                assert!((-70..330).all(|y| a.get(x, y, z) == b.get(x, y, z)), "{when}：({x}, {z}) 的方块");
            }
            assert!(a.heights == b.heights, "{when}：高度图");
        };
        same(&band, &whole, "刚建好");
        let writes = [
            (3, 70, 4, "minecraft:oak_log"),
            (3, 90, 4, "minecraft:oak_leaves"),  // 段上面
            (3, 319, 4, "minecraft:oak_leaves"), // 世界最高一层
            (3, 320, 4, "minecraft:stone"),      // 世界外面，不写
            (3, 319, 4, "minecraft:air"),
            (5, 20, 6, "minecraft:water"), // 段下面
            (5, -64, 6, "minecraft:air"),
            (5, -65, 6, "minecraft:stone"),
        ];
        for (x, y, z, name) in writes {
            whole.set(&data, x, y, z, state(name));
            band.set(&data, x, y, z, state(name));
            same(&band, &whole, &format!("写了 ({x}, {y}, {z}) {name}"));
            let back = band.pack().unpack();
            same(&back, &band, &format!("写了 ({x}, {y}, {z}) {name}，压过再还原"));
            assert_eq!((back.pos(), back.band(), back.min_y, back.height), (band.pos(), band.band(), band.min_y, band.height));
        }
        // 一列从上往下挖空到段底以下，第一个空格跟着往下走
        for y in (30..=ground(0, 0)).rev() {
            whole.set(&data, 0, y, 0, State::AIR);
            band.set(&data, 0, y, 0, State::AIR);
        }
        same(&band, &whole, "挖穿段底");
        assert_eq!(band.surface(Heightmap::MotionBlocking, 0, 0), 30);
    }

    /// 改动带着步骤；同一格改了几次记最后一次的，改回原样的不算。
    #[test]
    fn changes_know_their_step() {
        let data = data();
        let chunks = std::array::from_fn(|i| {
            let at = [i as i32 % 3 - 1, i as i32 / 3 - 1];
            Arc::new(FeatureChunk::from_fn(&data, at, 0, 32, |_, y, _| if y < 8 { state("minecraft:stone") } else { State::AIR }))
        });
        let biome = |_: i32, _: i32, _: i32| BiomeKey::of("minecraft:plains");
        let mut r = Region::new(&data, chunks, 0, 63, &biome);
        let (log, leaves) = (state("minecraft:oak_log"), state("minecraft:oak_leaves"));
        let (a, b, c) = (BlockPos::new(1, 8, 1), BlockPos::new(-3, 9, 2), BlockPos::new(2, 8, 2));
        r.set_block(a, log);
        r.begin_step(4);
        r.set_block(b, log);
        r.set_block(c, log);
        r.begin_step(9);
        r.set_block(a, leaves);
        r.set_block(c, State::AIR);
        assert_eq!(r.changes_by_step(), [Change { pos: b, state: log, step: 4, plant: 0 }, Change { pos: a, state: leaves, step: 9, plant: 0 }]);
        assert_eq!(r.changes(), [(b, log), (a, leaves)]);
    }

    /// 一棵树从头到尾写的格子带着它的编号；同一格后来被别的改了，算后来的。
    #[test]
    fn changes_know_their_plant() {
        let data = data();
        let chunks = std::array::from_fn(|i| {
            let at = [i as i32 % 3 - 1, i as i32 / 3 - 1];
            Arc::new(FeatureChunk::from_fn(&data, at, 0, 32, |_, y, _| if y < 8 { state("minecraft:stone") } else { State::AIR }))
        });
        let biome = |_: i32, _: i32, _: i32| BiomeKey::of("minecraft:plains");
        let mut r = Region::new(&data, chunks, 0, 63, &biome);
        let (log, leaves) = (state("minecraft:oak_log"), state("minecraft:oak_leaves"));
        let (base, above, other) = (BlockPos::new(1, 8, 1), BlockPos::new(1, 9, 1), BlockPos::new(5, 8, 5));
        r.begin_step(8);
        r.set_block(BlockPos::new(9, 8, 9), log);
        r.begin_plant(base);
        r.set_block(base, log);
        r.set_block(above, leaves);
        r.set_block(BlockPos::new(-1, 9, 1), leaves);
        r.end_plant();
        r.begin_plant(other);
        r.set_block(other, log);
        r.set_block(above, log);
        r.end_plant();
        r.set_block(BlockPos::new(-1, 9, 1), log);
        assert_eq!(r.plants(), [base, other]);
        let plant_at = |p: BlockPos| r.changes_by_step().into_iter().find(|c| c.pos == p).unwrap().plant;
        assert_eq!([base, other, above, BlockPos::new(-1, 9, 1), BlockPos::new(9, 8, 9)].map(plant_at), [1, 2, 2, 0, 0]);
    }
}
