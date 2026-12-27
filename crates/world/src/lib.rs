//! 世界数据、地形生成、网格化、区块流式加载。
//!
//! 每个区段一份 16³ 的 u16 数组；全空的不存，地底全是石头的大家共用一份（见 terrain_gen），改到才复制。

use std::sync::Arc;

pub mod backpack;
pub mod biome;
pub mod biome_edits;
pub mod blocks;
pub mod chunks;
pub mod branch;
pub mod climate;
pub mod extra;
pub mod farm;
pub mod fast;
pub mod flat;
pub mod furniture;
pub mod generated;
pub mod generator;
pub mod height;
pub mod food;
pub mod tech;
mod pack;
pub mod growing;
pub mod guns;
pub mod id;
mod legacy;
pub mod light;
pub mod lights;
pub mod log;
pub mod lod;
pub mod mesh;
pub mod mesher;
pub mod old;
pub mod section;
pub mod seed;
pub mod sketch;
pub mod terrain_gen;
pub mod tint;
pub mod trees;
pub mod turn;
pub mod vanilla;
pub mod visual;
pub mod wire;
pub mod warborn;
pub mod stream;
pub mod swap;
pub mod worldgen;
pub mod tag;

pub const SECTION: i32 = 16;
/// 一列最多存 128 个区段。每个世界实际从哪到哪看 [`LevelHeight`]，不要拿这两个常量当世界的边界。
pub const SECTIONS_PER_COLUMN: usize = 128;
pub const WORLD_HEIGHT: i32 = SECTION * SECTIONS_PER_COLUMN as i32;

/// 方块状态编号（见 blocks.rs）。
pub type BlockId = u32;
// 地形生成要用的几个固定编号，导出工具保证它们排在最前面。
pub const AIR: BlockId = 0;
pub const STONE: BlockId = 1;
pub const DIRT: BlockId = 2;
pub const GRASS: BlockId = 3;
pub const SAND: BlockId = 5;
pub const BEDROCK: BlockId = 6;

pub use blocks::reg;
pub use height::LevelHeight;
pub use id::{IdError, Identifier};

/// 存档用的名字（`命名空间:路径[属性]`，见 [`blocks::Registry::full_id`]），和它的反查。
pub fn name_of(id: BlockId) -> String {
    reg().full_id(id)
}

pub fn id_of(name: &str) -> Option<BlockId> {
    reg().parse(name)
}

/// 区段内下标：y 最高位，便于按层扫描。
#[inline]
pub fn idx(x: usize, y: usize, z: usize) -> usize {
    (y << 8) | (z << 4) | x
}

pub type SectionBlocks = Arc<section::Section>;

/// 一列区块（16×世界高度×16）。
#[derive(Clone)]
pub struct Column {
    /// 从最低的区段起；下标和区段 y 的换算见 [`LevelHeight::index`]。超出世界高度的那些总是 None。
    pub sections: [Option<SectionBlocks>; SECTIONS_PER_COLUMN],
    /// 世界从哪一层到哪一层。
    pub height: LevelHeight,
    /// 这一列和周围 8 列的地面高度，按离地深度放矿用（[`worldgen::bands::BandOres`]）。None = 地下没有矿。
    pub tops: Option<[i16; 9]>,
    /// 模组的地物：挖开地底时接着放（worldgen）。None = 没有模组加地物。
    pub mods: Option<Arc<worldgen::ColumnMods>>,
    /// 每 4×4×4 格的群系，照种子算的，发给客户端用（wire）；服务端自己照旧问地形，那里有命令改过的。None = 这个世界没有群系。
    pub biomes: Option<Arc<levelgen::ChunkBiomes>>,
}

impl Column {
    /// 0 到 2047 的空列。
    pub fn empty() -> Self {
        Self::with_height(LevelHeight::TALL)
    }

    pub fn with_height(height: LevelHeight) -> Self {
        Self { sections: [const { None }; SECTIONS_PER_COLUMN], height, tops: None, mods: None, biomes: None }
    }

    /// 列内坐标取方块；y 超出范围是空气（26.3 `LevelChunk.getBlockState`）。
    #[inline]
    pub fn get(&self, x: usize, y: i32, z: usize) -> BlockId {
        let Some(i) = self.height.index(y >> 4) else { return AIR };
        match &self.sections[i] {
            Some(s) => s[idx(x, (y & 15) as usize, z)],
            None => AIR,
        }
    }

    /// 改一个方块（列内坐标）；需要时分配区段。超出高度范围什么也不做。
    pub fn set(&mut self, x: usize, y: i32, z: usize, id: BlockId) {
        let Some(i) = self.height.index(y >> 4) else { return };
        let s = &mut self.sections[i];
        if s.is_none() {
            if id == AIR {
                return;
            }
            *s = Some(Arc::new(section::Section::filled(AIR)));
        }
        Arc::make_mut(s.as_mut().unwrap()).set(idx(x, (y & 15) as usize, z), id);
    }

    /// 这一格最高的、远景里看得出来的方块（[`far_visible`]；花草、栅栏这些不算）。
    /// 没有返回最低一层再往下 1 格。
    pub fn top(&self, x: usize, z: usize) -> (i32, BlockId) {
        for (i, s) in self.sections.iter().enumerate().rev() {
            let Some(s) = s else { continue };
            for y in (0..16).rev() {
                let b = s[idx(x, y, z)];
                if b != AIR && far_visible(b) {
                    return (self.height.section_y(i) * 16 + y as i32, b);
                }
            }
        }
        (self.height.min_y() - 1, AIR)
    }
}

/// 远景（一格当一大块画）里要不要算它：整格不透明的、树叶、[`is_roof`]。
#[inline]
pub fn far_visible(id: BlockId) -> bool {
    FAR[id as usize].0
}

/// 常拿来搭屋顶、从上面看盖满一格的：半砖、楼梯、玻璃，不含水的。远景里按不透明的整格画
/// （材质在 [`visual::Visuals::roofs`]，openspec 变更 far-roofs，design.md D1）。
#[inline]
pub fn is_roof(id: BlockId) -> bool {
    FAR[id as usize].1
}

/// 每个状态的 ([`far_visible`], [`is_roof`])。
static FAR: std::sync::LazyLock<Vec<(bool, bool)>> = std::sync::LazyLock::new(|| {
    let r = reg();
    let of: Vec<(bool, bool)> = r.blocks.iter().map(|b| (b.is("LeavesBlock"), ["SlabBlock", "StairBlock", "TransparentBlock"].iter().any(|c| b.is(c)))).collect();
    let one = |s: &blocks::State| {
        let (leaf, roof) = of[s.block as usize];
        let roof = roof && s.fluid == 0;
        (leaf || roof || s.flag(blocks::flag::SOLID_RENDER), roof)
    };
    r.states.iter().map(one).collect()
});
