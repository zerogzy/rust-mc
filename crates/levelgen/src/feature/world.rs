//! 地物读写世界的接口（`WorldGenLevel`），和带着数据的 [`World`]。

use structure::{BlockPos, Direction, Heightmap};

use super::blocks::{BlockId, State};
use super::data::FeatureData;
use crate::{BiomeKey, RandomSource};

/// 装饰时看得到的世界：中心区块和周围一圈。
pub trait WorldGenLevel {
    /// 世界最低的方块 y（含）。
    fn min_y(&self) -> i32;
    /// 世界一共多少格高。
    fn height(&self) -> i32;
    fn sea_level(&self) -> i32;
    fn seed(&self) -> i64;
    /// 高度范围以外是空气。
    fn get_block(&self, pos: BlockPos) -> State;
    /// 不在可写范围里返回 `false`；高度范围以外不放，但返回 `true`，照原版。
    fn set_block(&mut self, pos: BlockPos, state: State) -> bool;
    /// 高度图上这一列第一个空格的 y。
    fn surface(&self, heightmap: Heightmap, x: i32, z: i32) -> i32;
    fn biome(&self, pos: BlockPos) -> BiomeKey;
    /// `level.getRandom()`：少数方块随邻居变化时用，和地物的随机数是两回事。
    fn random(&mut self) -> &mut RandomSource;
    /// 天光和方块光里大的那个。装饰时还没算光照，原版读到的是 15。
    fn raw_brightness(&self, _pos: BlockPos) -> i32 {
        15
    }
    fn block_light(&self, _pos: BlockPos) -> i32 {
        0
    }
    /// 接下来放的是第几个装饰步骤的地物。
    fn begin_step(&mut self, _step: usize) {}
    /// 从这里到 [`WorldGenLevel::end_plant`] 写的方块是同一棵树（或倒木、巨型蘑菇），`base` 是放置给的位置（树干底）。不嵌套。
    fn begin_plant(&mut self, _base: BlockPos) {}
    fn end_plant(&mut self) {}
}

/// 放地物时到处传的东西：世界和读进来的数据。
pub(crate) struct World<'a> {
    pub level: &'a mut dyn WorldGenLevel,
    pub data: &'a FeatureData,
}

impl World<'_> {
    pub fn get(&self, pos: BlockPos) -> State {
        self.level.get_block(pos)
    }

    pub fn set(&mut self, pos: BlockPos, state: State) -> bool {
        self.level.set_block(pos, state)
    }

    pub fn set_default(&mut self, pos: BlockPos, block: BlockId) -> bool {
        self.set(pos, block.default_state())
    }

    pub fn is_empty(&self, pos: BlockPos) -> bool {
        self.get(pos).is_air()
    }

    pub fn is_water_at(&self, pos: BlockPos) -> bool {
        self.get(pos).has_water()
    }

    pub fn surface(&self, heightmap: Heightmap, x: i32, z: i32) -> i32 {
        self.level.surface(heightmap, x, z)
    }

    pub fn is_outside_height(&self, y: i32) -> bool {
        y < self.level.min_y() || y >= self.level.min_y() + self.level.height()
    }
}

pub(crate) trait PosExt {
    fn above(self) -> BlockPos;
    fn below(self) -> BlockPos;
    fn up(self, n: i32) -> BlockPos;
    fn step(self, d: Direction, n: i32) -> BlockPos;
    fn with_y(self, y: i32) -> BlockPos;
}

impl PosExt for BlockPos {
    fn above(self) -> BlockPos {
        self.offset(0, 1, 0)
    }
    fn below(self) -> BlockPos {
        self.offset(0, -1, 0)
    }
    fn up(self, n: i32) -> BlockPos {
        self.offset(0, n, 0)
    }
    fn step(self, d: Direction, n: i32) -> BlockPos {
        let (x, y, z) = d.step();
        self.offset(x * n, y * n, z * n)
    }
    fn with_y(self, y: i32) -> BlockPos {
        BlockPos::new(self.x, y, self.z)
    }
}

/// `BlockPos.betweenClosed`：两头都含，x 最快、再 y、再 z。
pub(crate) fn between(a: BlockPos, b: BlockPos) -> impl Iterator<Item = BlockPos> {
    let range = |a: i32, b: i32| a.min(b)..=a.max(b);
    range(a.z, b.z).flat_map(move |z| range(a.y, b.y).flat_map(move |y| range(a.x, b.x).map(move |x| BlockPos::new(x, y, z))))
}
