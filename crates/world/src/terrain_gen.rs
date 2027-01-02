//! 地形的入口 [`Terrain`]，和厚平地（原版的主世界在 vanilla.rs，原版的超平坦在 flat.rs，接口在 generator.rs）：
//! y 0 基岩，1..=59 石头，60..=62 泥土，63 草方块（人站在 y = 64 上）。旧存档的超平坦、测试和自测视图用厚平地。
//!
//! 地底整块都是石头的区段全世界共用一份，既省内存，网格化和光照也能一眼跳过。
//! 生成器自带的矿、模组的矿只放进露得出来的区段；共用的那些等挖到附近再放（`Terrain::unearth`）。

use crate::generator::{ChunkGenerator, DimensionType, GeneratorContext, LevelStem, Loading, flat_id};
use crate::*;
use glam::IVec3;
use std::sync::LazyLock;

/// 厚平地最上面那层方块的 y。
pub const SURFACE: i32 = 63;
/// 表层方块下面垫几层。
const FILL: i32 = 3;

/// 全是石头的区段；最底下那个（第 0 层是基岩）。
static STONES: LazyLock<SectionBlocks> = LazyLock::new(|| Arc::new(crate::section::Section::filled(STONE)));
static BOTTOM: LazyLock<SectionBlocks> = LazyLock::new(|| Arc::new(crate::section::Section::from_fn(|i| if i < 256 { BEDROCK } else { STONE })));

/// 这个区段是不是没有动过的实心地底：共用的那两份，或者生成器标过的（原版的基岩层每一列不一样，不能共用）。
#[inline]
pub fn buried(s: &Option<SectionBlocks>) -> bool {
    s.as_ref().is_some_and(|s| Arc::ptr_eq(s, &STONES) || Arc::ptr_eq(s, &BOTTOM) || s.is_buried())
}

/// 全是石头的那份共用区段。
pub(crate) fn stones() -> SectionBlocks {
    STONES.clone()
}

/// 一格地面：最高的实心方块 y、它是什么、下面垫什么、上面的水面（没有 = −1）。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ground {
    pub top: i32,
    pub id: BlockId,
    pub fill: BlockId,
    pub water: i32,
    /// 地面类别的编号，大地图上的地貌名用它（照 ESA WorldCover：10 树林、20 灌木、30 草地、40 农田……）；0 = 不知道。
    pub cover: u8,
    pub sea: bool,
}

impl Ground {
    /// 某个高度原本是什么方块（近处和远景都用它，两边必须一致）。
    #[inline]
    pub fn block_at(&self, y: i32) -> BlockId {
        self.block_from(0, y)
    }

    /// 同上，世界最低一层是 `min_y`。
    #[inline]
    pub(crate) fn block_from(&self, min_y: i32, y: i32) -> BlockId {
        if y <= min_y {
            BEDROCK
        } else if y > self.top {
            if y <= self.water { water() } else { AIR }
        } else if y == self.top {
            self.id
        } else if y >= self.top - FILL {
            self.fill
        } else {
            STONE
        }
    }
}

const FLAT: Ground = Ground { top: SURFACE, id: GRASS, fill: DIRT, water: -1, cover: 0, sea: false };

pub fn water() -> BlockId {
    static WATER: LazyLock<BlockId> = LazyLock::new(|| reg().default_of("water").unwrap_or(STONE));
    *WATER
}

/// 一个世界的地形：从哪个预设来、主世界的维度类型和生成器设置，加上造好的生成器。
pub struct Terrain {
    preset: Identifier,
    stem: LevelStem,
    generator: Box<dyn ChunkGenerator>,
}

/// 沉浸工程挑矿脉矿种用的生物群系标签（按位）。
/// 黏土盘 = 沙漠、平原、恶地、热带草原、雪原。
pub mod biome {
    pub const OCEAN: u16 = 1;
    pub const RIVER: u16 = 2;
    pub const SWAMP: u16 = 4;
    pub const BEACH: u16 = 8;
    pub const MOUNTAIN: u16 = 16;
    pub const BADLANDS: u16 = 32;
    pub const TAIGA: u16 = 64;
    pub const CLAY_PAN: u16 = 128;
    pub const WARM_OCEAN: u16 = 256;
}

/// 厚平地：以前的超平坦。
struct Flat;

/// 只会生成 0 到 2047 的世界。
pub(crate) fn thick_factory(c: &GeneratorContext) -> Result<Box<dyn ChunkGenerator>, String> {
    if c.dimension.height == LevelHeight::TALL { Ok(Box::new(Flat)) } else { Err(format!("维度类型 {} 的高度不对：这种地形只能是 0 到 2047", c.dimension.id)) }
}

impl ChunkGenerator for Flat {
    fn column(&self, _cx: i32, _cz: i32, _open: u128) -> Option<Arc<Column>> {
        // 每一列都一样，共用一份
        static TEMPLATE: LazyLock<Arc<Column>> = LazyLock::new(|| Arc::new(layered(&[FLAT; 256], SURFACE)));
        Some(TEMPLATE.clone())
    }

    fn grounds(&self, _x0: i32, _z0: i32, _step: i32, n: usize) -> Option<Vec<Ground>> {
        Some(vec![FLAT; n * n])
    }
}

/// 不知道是什么样：什么都说还没到。
struct Unknown;

impl ChunkGenerator for Unknown {
    fn column(&self, _cx: i32, _cz: i32, _open: u128) -> Option<Arc<Column>> {
        None
    }

    fn grounds(&self, _x0: i32, _z0: i32, _step: i32, _n: usize) -> Option<Vec<Ground>> {
        None
    }
}

impl Terrain {
    pub fn new(preset: Identifier, stem: LevelStem, generator: Box<dyn ChunkGenerator>) -> Self {
        Self { preset, stem, generator }
    }

    /// 厚平地，不经过注册表（测试、地图工具、标题画面用）。
    pub fn flat() -> Self {
        Self::new(flat_id(), LevelStem { dimension: DimensionType::tall(), generator: flat_id(), settings: serde_json::json!({}) }, Box::new(Flat))
    }

    /// 连着别的服务器时占位的：高度是服务器说的，自己不生成（[`crate::chunks::ChunkStore::receives`]），问它要什么都是
    /// 「还没到」。地图照样会来问，所以不能拿平地充数。
    pub fn elsewhere(height: LevelHeight) -> Result<Self, String> {
        Self::sketched(height, Box::new(Unknown))
    }

    /// 连接服务器时用实际的维度类型，列仍从网络接收。
    pub fn remote(dimension: DimensionType) -> Self {
        Self::new(flat_id(), LevelStem { dimension, generator: flat_id(), settings: serde_json::json!({}) }, Box::new(Unknown))
    }

    /// 同 [`Self::elsewhere`]，有粗的数据可以答（[`crate::sketch::Sketched`]）。
    pub(crate) fn sketched(height: LevelHeight, generator: Box<dyn ChunkGenerator>) -> Result<Self, String> {
        let dimension = DimensionType::new(flat_id(), height.min_y(), height.height())?;
        Ok(Self::new(flat_id(), LevelStem { dimension, generator: flat_id(), settings: serde_json::json!({}) }, generator))
    }

    /// 见 [`ChunkGenerator::crowd`]。
    pub fn crowd(&self, places: usize, radius: i32) {
        self.generator.crowd(places, radius)
    }

    /// 见 [`ChunkGenerator::work`]。
    pub fn work(&self) -> Vec<crate::generator::Work> {
        self.generator.work()
    }

    /// 从哪个预设建的。
    pub fn preset(&self) -> Identifier {
        self.preset
    }

    /// 主世界的维度类型、生成器类型和设置。
    pub fn stem(&self) -> &LevelStem {
        &self.stem
    }

    /// 世界从哪一层到哪一层。
    pub fn height(&self) -> LevelHeight {
        self.stem.dimension.height
    }

    /// 这一列的生物群系标签（`biome`）；None = 数据还在下载。
    pub fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        self.generator.biomes(x, z)
    }

    /// 方块位置的群系；按气候带的世界是 None。
    pub fn biome(&self, x: i32, y: i32, z: i32) -> Option<levelgen::BiomeKey> {
        self.generator.biome(x, y, z)
    }

    /// 见 [`ChunkGenerator::noise_biome`]。
    pub fn noise_biome(&self, qx: i32, qy: i32, qz: i32) -> Option<levelgen::BiomeKey> {
        self.generator.noise_biome(qx, qy, qz)
    }

    /// 见 [`ChunkGenerator::origin`]。
    pub fn origin(&self) -> Option<(i32, i32)> {
        self.generator.origin()
    }

    /// 见 [`ChunkGenerator::edited_biomes`]。
    pub fn edited_biomes(&self) -> Option<&crate::biome_edits::Edited> {
        self.generator.edited_biomes()
    }

    /// 改过几次群系；没改过是 0。查过的气候、颜色拿它看过没过时。
    pub fn biome_version(&self) -> u32 {
        self.edited_biomes().map_or(0, |e| e.version())
    }

    /// 见 [`ChunkGenerator::surface_biomes`]。
    pub fn surface_biomes(&self, x0: i32, z0: i32, step: i32, nx: usize, nz: usize) -> Option<Vec<levelgen::BiomeKey>> {
        self.generator.surface_biomes(x0, z0, step, nx, nz)
    }

    /// 群系的气温、颜色、标签；按气候带的世界是 None。
    pub fn biome_data(&self) -> Option<&Arc<crate::biome::Biomes>> {
        self.generator.biome_data()
    }

    /// 现在有哪些模组的地物（记进 `generated.json`）；没有是空的。
    pub fn feature_set(&self) -> crate::generated::Set {
        self.generator.feature_set()
    }

    /// 这一列里的结构和没结构差在哪（[`ChunkGenerator::structures`]）。
    pub fn structures(&self, cx: i32, cz: i32) -> Option<crate::generator::Baked> {
        self.generator.structures(cx, cz)
    }

    /// 碰到这一列、会换掉生成名单的结构（[`ChunkGenerator::spawn_boxes`]）。
    pub fn spawn_boxes(&self, cx: i32, cz: i32) -> Vec<crate::biome::SpawnBox> {
        self.generator.spawn_boxes(cx, cz)
    }

    /// 现在启用的结构集；没有是空的。
    pub fn structure_sets(&self) -> crate::generated::Set {
        self.generator.structure_sets()
    }

    /// 起点在这个区块的结构。
    pub fn structure_starts(&self, cx: i32, cz: i32) -> Vec<Arc<structure::StructureStart>> {
        self.generator.structure_starts(cx, cz)
    }

    /// 起点在这个区块的有哪些结构，不拼片。
    pub fn structure_ids(&self, cx: i32, cz: i32) -> Vec<Arc<str>> {
        self.generator.structure_ids(cx, cz)
    }

    /// 读进来的结构数据。
    pub fn structure_data(&self) -> Option<&structure::StructureData> {
        self.generator.structure_data()
    }

    /// 结构里没放的东西和次数。
    pub fn structure_skipped(&self) -> Vec<(String, u64)> {
        self.generator.structure_skipped()
    }

    /// 直接用里面的生成器（命令要找结构、放结构，[`ChunkGenerator`] 上那几个函数）。
    pub fn generator(&self) -> &dyn ChunkGenerator {
        &*self.generator
    }

    /// n×n 个格子，每格 step 宽，取格子中间那一点。None = 数据还在下载。
    pub fn grounds(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        self.generator.grounds(x0, z0, step, n)
    }

    /// 见 [`ChunkGenerator::cover`]。
    pub fn cover(&self, x0: i32, z0: i32, step: i32, n: usize, ground: &mut [Ground], overrides: &crate::lod::TopOverrides) -> Option<Vec<crate::lod::Crown>> {
        self.generator.cover(x0, z0, step, n, ground, overrides)
    }

    /// 见 [`ChunkGenerator::forests`]。
    pub fn forests(&self) -> Option<Vec<Vec<crate::trees::Kind>>> {
        self.generator.forests()
    }

    /// 见 [`ChunkGenerator::forest`]。
    pub fn forest(&self, x: i32, z: i32, ground: &Ground) -> (usize, f32) {
        self.generator.forest(x, z, ground)
    }

    /// 见 [`ChunkGenerator::loading`]。
    pub fn loading(&self) -> Option<Loading> {
        self.generator.loading()
    }

    /// 见 [`ChunkGenerator::spawn_angle`]。
    pub fn spawn_angle(&self) -> Option<f32> {
        self.generator.spawn_angle()
    }

    /// 见 [`ChunkGenerator::climate_tint`]。
    pub fn climate_tint(&self, origin: [i32; 2], texel: i32, size: usize) -> Option<Vec<[f32; 9]>> {
        self.generator.climate_tint(origin, texel, size)
    }

    /// 见 [`ChunkGenerator::tint_ready`]。
    pub fn tint_ready(&self, origin: [i32; 2], texel: i32, size: usize) -> bool {
        self.generator.tint_ready(origin, texel, size)
    }

    /// 见 [`ChunkGenerator::tint_texel`]。
    pub fn tint_texel(&self) -> i32 {
        self.generator.tint_texel()
    }

    /// 叫人先去准备这一片完整方块要用的数据（边长 n 格）。
    pub fn prefetch(&self, x0: i32, z0: i32, n: usize) {
        self.generator.prefetch(x0, z0, n);
    }

    /// 同 [`Self::grounds`]，地图的远处用。
    pub fn sketch(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        self.generator.sketch(x0, z0, step, n)
    }

    /// 这一列（区块坐标）的气候。
    pub fn climate(&self, cx: i32, cz: i32) -> crate::climate::Climate {
        self.generator.climate(cx, cz)
    }

    pub fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        self.generator.nests(cx, cz)
    }

    /// 这些区段（按位）里还没动过的实心地底，把矿放进去。返回实际放了哪些。
    pub fn unearth(&self, col: &mut Column, cx: i32, cz: i32, which: u128) -> u128 {
        self.generator.unearth(col, cx, cz, which)
    }

    /// 生成一列。open = 已经挖到附近、要把矿放出来的区段。None = 数据还在下载，过一会儿再来。
    pub fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Arc<Column>> {
        let col = self.generator.column(cx, cz, open)?;
        assert_eq!(col.height, self.height(), "生成器 {} 给的列的高度不是维度类型的高度", self.stem.generator);
        Some(col)
    }
}

/// 照每格的地面堆出一列（0 到 2047，先 x 后 z 256 格）：表层、垫几层、石头、最底下基岩，上面到水面是水。
/// `edge` = 四周贴着的那一圈地面最低多高：比它低得多的整块石头用共用的区段。
pub fn layered(g: &[Ground; 256], edge: i32) -> Column {
    let mut col = Column::empty();
    let low = g.iter().map(|g| g.top).min().unwrap_or(0).min(edge) - FILL;
    let high = g.iter().map(|g| g.top.max(g.water)).max().unwrap_or(0).min(WORLD_HEIGHT - 1);
    for sy in 0..=high >> 4 {
        let y0 = sy * 16;
        col.sections[sy as usize] = Some(if y0 + 16 <= low {
            if sy == 0 { BOTTOM.clone() } else { STONES.clone() }
        } else {
            Arc::new(crate::section::Section::from_fn(|i| g[i & 255].block_at(y0 + (i >> 8) as i32)))
        });
    }
    col
}
