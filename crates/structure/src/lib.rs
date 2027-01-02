//! 原版 26.3 的结构模板和拼图拼接。只算出"放哪些片、每片放哪些方块"，不写世界；地形高度、群系、
//! 世界里原有的方块都由调用方给（[`Terrain`]、[`WorldView`]），还没接进游戏。
//!
//! 命名照原版类名。随机数的取数次序和原版逐次相同，改动任何一处都要重跑 `tests/` 里和原版导出数据的对照。
//! 设计见 `openspec/` 的 structure-jigsaw。

pub mod beardifier;
pub mod block;
pub mod coded;
pub mod geom;
pub mod jigsaw;
mod json;
pub mod ln;
pub mod nbt;
pub mod pack;
pub mod placement;
pub mod pool;
pub mod processor;
pub mod provider;
pub mod random;
pub mod registry;
pub mod structure;
pub mod template;

pub use beardifier::Beardifier;
pub use block::{BlockDef, BlockId, BlockState, BlockTable};
pub use coded::{CodedKind, CodedPiece, CodedStructure, ShipBlocks, ShipPiece, StructureKind};
pub use geom::{BlockPos, BoundingBox,ChunkPos, Direction, Mirror, Rotation};
pub use pack::{Pack, PackAt, PackFiles};
pub use placement::{ChunkGeneratorStructureState, Spreading, StructurePlacement, StructureSet};
pub use pool::Projection;
pub use registry::StructureData;
pub use structure::{
    GENERATION_STEPS, JigsawStructure, PiecePart, PlacedTemplate, PoolElementStructurePiece, StructureSpawnOverride, StructureStart, TerrainAdjustment, generate_jigsaw, place_template, place_template_mirrored,
    template_size,
};
pub use template::{StructureBlockInfo, StructureEntityInfo, StructureTemplate};

use random::LegacyRandom;

/// 高度图的种类（`Heightmap.Types`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Heightmap {
    WorldSurfaceWg,
    WorldSurface,
    OceanFloorWg,
    OceanFloor,
    MotionBlocking,
    MotionBlockingNoLeaves,
}

impl Heightmap {
    pub fn by_name(name: &str) -> Option<Heightmap> {
        Some(match name {
            "WORLD_SURFACE_WG" => Heightmap::WorldSurfaceWg,
            "WORLD_SURFACE" => Heightmap::WorldSurface,
            "OCEAN_FLOOR_WG" => Heightmap::OceanFloorWg,
            "OCEAN_FLOOR" => Heightmap::OceanFloor,
            "MOTION_BLOCKING" => Heightmap::MotionBlocking,
            "MOTION_BLOCKING_NO_LEAVES" => Heightmap::MotionBlockingNoLeaves,
            _ => return None,
        })
    }
}

/// 拼接要知道的地形（原版的 `ChunkGenerator`、`BiomeSource`、`LevelHeightAccessor`）。
/// 同样的参数必须总是给同样的结果，否则片的清单就不确定了。
pub trait Terrain: Sync {
    /// 地面以上第一个空格的 y（`ChunkGenerator.getFirstFreeHeight`）。
    fn first_free_height(&self, x: i32, z: i32, heightmap: Heightmap) -> i32;
    /// 世界最低的方块 y（含）。
    fn min_y(&self) -> i32;
    /// 世界一共多少格高。
    fn height(&self) -> i32;
    /// 生成器的最低 y 和高度，结构的起始高度按它算；一般和世界的一样（原版超平坦的生成器是 0 和 384）。
    fn gen_min_y(&self) -> i32 {
        self.min_y()
    }
    fn gen_depth(&self) -> i32 {
        self.height()
    }
    fn sea_level(&self) -> i32;
    /// 四分之一坐标（方块坐标右移 2 位）处的群系 id。
    fn biome(&self, quart_x: i32, quart_y: i32, quart_z: i32) -> &str;
    /// 在 `radius` 格以内随机找一个 `allowed` 的群系，返回方块坐标 (x, z)（`BiomeSource.findBiomeHorizontal`）。
    /// 只有一种群系的世界原版另有写法（`FixedBiomeSource`），那种世界要自己重写这个函数。
    fn find_biome_horizontal(&self, x: i32, y: i32, z: i32, radius: i32, allowed: &dyn Fn(&str) -> bool, random: &mut LegacyRandom) -> Option<(i32, i32)> {
        let (center_x, center_z, r, quart_y) = (x >> 2, z >> 2, radius >> 2, y >> 2);
        let (mut result, mut found) = (None, 0);
        for dz in -r..=r {
            for dx in -r..=r {
                let (qx, qz) = (center_x + dx, center_z + dz);
                if allowed(self.biome(qx, quart_y, qz)) {
                    if result.is_none() || random.next_int_bound(found + 1) == 0 {
                        result = Some((qx << 2, qz << 2));
                    }
                    found += 1;
                }
            }
        }
        result
    }
}

/// 处理器要读的世界（原版的 `LevelReader`）。
pub trait WorldView: Sync {
    fn block(&self, pos: BlockPos) -> BlockState;
    /// 地面以上第一个空格的 y（`LevelReader.getHeight`）。
    fn height(&self, heightmap: Heightmap, x: i32, z: i32) -> i32;
    fn seed(&self) -> i64;
}
