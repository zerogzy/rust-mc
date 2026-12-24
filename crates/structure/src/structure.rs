//! 拼图式结构的定义和生成出来的片（`JigsawStructure`、`StructureStart`、`PoolElementStructurePiece`）。

use crate::geom::{BlockPos, BoundingBox, ChunkPos, Rotation};
pub use crate::jigsaw::JigsawJunction;
use crate::jigsaw::Placement;
use crate::json::*;
use crate::pool::{LiquidSettings, PoolAliasBinding, Projection, SinglePoolElement, StructurePoolElement};
use crate::processor::{StructurePlaceSettings, StructureProcessor, process_block_infos};
use crate::provider::{HeightProvider, WorldGenerationContext};
use crate::random::LegacyRandom;
use crate::registry::{Loader, PoolRef, StructureData};
use crate::template::{StructureBlockInfo, StructureEntityInfo};
use crate::{Heightmap, Terrain, WorldView};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// 结构怎么改周围的地形。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TerrainAdjustment {
    None,
    Bury,
    BeardThin,
    BeardBox,
    Encapsulate,
}

impl TerrainAdjustment {
    pub const ALL: [TerrainAdjustment; 5] =
        [TerrainAdjustment::None, TerrainAdjustment::Bury, TerrainAdjustment::BeardThin, TerrainAdjustment::BeardBox, TerrainAdjustment::Encapsulate];

    pub fn name(self) -> &'static str {
        match self {
            TerrainAdjustment::None => "none",
            TerrainAdjustment::Bury => "bury",
            TerrainAdjustment::BeardThin => "beard_thin",
            TerrainAdjustment::BeardBox => "beard_box",
            TerrainAdjustment::Encapsulate => "encapsulate",
        }
    }
}

#[derive(Debug)]
pub struct JigsawStructure {
    pub biomes: HashSet<Arc<str>>,
    pub terrain_adaptation: TerrainAdjustment,
    /// 起始池是第几个池；起始池有名字时先按名字过一遍别名。
    pub(crate) start_pool: usize,
    pub(crate) start_pool_name: Option<String>,
    pub(crate) start_jigsaw_name: Option<String>,
    pub(crate) max_depth: i32,
    start_height: HeightProvider,
    pub(crate) use_expansion_hack: bool,
    pub(crate) project_start_to_heightmap: Option<Heightmap>,
    /// (水平, 垂直)
    pub(crate) max_distance_from_center: (i32, i32),
    pool_aliases: Vec<PoolAliasBinding>,
    /// 离世界的底、顶至少多远。
    pub(crate) dimension_padding: (i32, i32),
    pub(crate) liquid_settings: LiquidSettings,
}

impl JigsawStructure {
    /// `start_pool` 由调用方最后填上。
    pub(crate) fn parse(v: &Value, loader: &mut Loader) -> R<(JigsawStructure, PoolRef)> {
        kind(v, "type")?;
        let start = loader.pool_ref(field(v, "start_pool")?)?;
        let terrain_adaptation = match opt(v, "terrain_adaptation") {
            None => TerrainAdjustment::None,
            Some(t) => TerrainAdjustment::ALL.into_iter().find(|a| Some(a.name()) == t.as_str()).ok_or_else(|| format!("没有改地形的方式 {t}"))?,
        };
        let distance = field(v, "max_distance_from_center")?;
        let max_distance_from_center = if distance.is_number() {
            let d = int_in(v, "max_distance_from_center", 1, 128)?;
            (d, d)
        } else {
            let vertical = if opt(distance, "vertical").is_some() { int_in(distance, "vertical", 1, Y_SIZE)? } else { Y_SIZE };
            (int_in(distance, "horizontal", 1, 128)?, vertical)
        };
        if max_distance_from_center.0 + if terrain_adaptation == TerrainAdjustment::None { 0 } else { 12 } > 128 {
            return Err("水平距离加上改地形的 12 格超过了 128".into());
        }
        let padding = |v: &Value, name: &str| int_in(v, name, 0, i32::MAX);
        let dimension_padding = match opt(v, "dimension_padding") {
            None => (0, 0),
            Some(p) if p.is_number() => padding(v, "dimension_padding").map(|p| (p, p))?,
            // 这两个写错了照原版当没写
            Some(p) => (padding(p, "bottom").unwrap_or(0), padding(p, "top").unwrap_or(0)),
        };
        let structure = JigsawStructure {
            biomes: loader.tags.biome_set(field(v, "biomes")?)?,
            terrain_adaptation,
            start_pool: 0,
            start_pool_name: None,
            start_jigsaw_name: opt(v, "start_jigsaw_name").map(id).transpose()?,
            max_depth: int_in(v, "size", 0, 20)?,
            start_height: HeightProvider::parse(field(v, "start_height")?)?,
            use_expansion_hack: field(v, "use_expansion_hack")?.as_bool().ok_or("use_expansion_hack 不是真假值")?,
            project_start_to_heightmap: opt(v, "project_start_to_heightmap").map(|h| Heightmap::by_name(text(h)?).ok_or_else(|| format!("没有高度图 {h}"))).transpose()?,
            max_distance_from_center,
            pool_aliases: opt(v, "pool_aliases").map_or(Ok(Vec::new()), |a| a.as_array().ok_or("pool_aliases 不是列表")?.iter().map(PoolAliasBinding::parse).collect())?,
            dimension_padding,
            liquid_settings: LiquidSettings::parse(opt(v, "liquid_settings"))?.unwrap_or(LiquidSettings::ApplyWaterlogging),
        };
        Ok((structure, start))
    }

    /// 在一个区块生成这个结构；生成不出来时 `None`。`valid_biome` 判断起点处的群系，一般是 `|b| self.biomes.contains(b)`。
    pub fn generate(&self, data: &StructureData, terrain: &dyn Terrain, seed: i64, chunk: ChunkPos, valid_biome: &dyn Fn(&str) -> bool) -> Option<StructureStart> {
        let mut random = LegacyRandom::large_feature(seed, chunk.x, chunk.z);
        let context = WorldGenerationContext {
            min_y: terrain.min_y().max(terrain.gen_min_y()),
            depth: terrain.height().min(terrain.gen_depth()),
            sea_level: terrain.sea_level(),
        };
        let height = self.start_height.sample(&mut random, context);
        let position = BlockPos::new(chunk.x << 4, height, chunk.z << 4);
        let mut aliases = HashMap::new();
        if !self.pool_aliases.is_empty() {
            let mut random = LegacyRandom::new(seed).fork_at(position.x, position.y, position.z);
            self.pool_aliases.iter().for_each(|b| b.resolve(&mut random, &mut aliases));
        }
        let placement = Placement { data, terrain, structure: self, aliases };
        let stub = placement.start(position, random, valid_biome)?;
        let p = stub.position;
        if !valid_biome(terrain.biome(p.x >> 2, p.y >> 2, p.z >> 2)) {
            return None;
        }
        let pieces = placement.finish(stub);
        let bounds = pieces.iter().map(|p| p.bounding_box).reduce(|a, b| a.union(&b))?;
        let bounding_box = if self.terrain_adaptation == TerrainAdjustment::None { bounds } else { bounds.inflated_by(12) };
        Some(StructureStart { pieces, bounding_box, chunk, terrain_adaptation: self.terrain_adaptation })
    }
}

/// 一个生成出来的结构，至少有一片。
#[derive(Clone, Debug)]
pub struct StructureStart {
    pub pieces: Vec<PoolElementStructurePiece>,
    /// 全部片的范围；要改地形的往外扩 12 格。
    pub bounding_box: BoundingBox,
    pub chunk: ChunkPos,
    pub terrain_adaptation: TerrainAdjustment,
}

impl StructureStart {
    /// 处理器里按距离算概率时的参照点：第一片的中心、底面。
    pub fn reference_pos(&self) -> BlockPos {
        let b = &self.pieces[0].bounding_box;
        BlockPos { y: b.min.y, ..b.center() }
    }
}

/// 一片：一个模板池元素放在哪、怎么转。
#[derive(Clone, Debug)]
pub struct PoolElementStructurePiece {
    pub element: Arc<StructurePoolElement>,
    pub position: BlockPos,
    pub ground_level_delta: i32,
    pub rotation: Rotation,
    pub bounding_box: BoundingBox,
    pub junctions: Vec<JigsawJunction>,
    liquid_settings: LiquidSettings,
}

/// 一片里要放的东西。
#[derive(Clone, PartialEq, Debug)]
pub enum PiecePart {
    /// 一个模板的方块和实体，都是世界坐标，状态转好了。
    Template {
        /// 原来有水的地方要不要含水。
        waterlogging: bool,
        blocks: Vec<StructureBlockInfo>,
        entities: Vec<StructureEntityInfo>,
    },
    /// 放一个地物（`placed_feature`）。
    Feature { id: Arc<str>, pos: BlockPos },
}

impl PoolElementStructurePiece {
    pub(crate) fn new(element: Arc<StructurePoolElement>, position: BlockPos, ground_level_delta: i32, rotation: Rotation, bounding_box: BoundingBox, liquid_settings: LiquidSettings) -> Self {
        PoolElementStructurePiece { element, position, ground_level_delta, rotation, bounding_box, junctions: Vec::new(), liquid_settings }
    }

    /// 这片要放的东西，方块和实体只要 `bounds` 里的（`None` 是整片）。只对和 `bounding_box` 相交的区块调用。`reference` 是 [`StructureStart::reference_pos`]。
    pub fn parts(&self, data: &StructureData, world: &dyn WorldView, reference: BlockPos, bounds: Option<BoundingBox>) -> Vec<PiecePart> {
        let mut out = Vec::new();
        self.add_parts(&self.element, data, world, reference, bounds, &mut out);
        out
    }

    /// 返回 `false` 时 `list` 里后面的都不放（`ListPoolElement.place`）。
    fn add_parts(&self, element: &StructurePoolElement, data: &StructureData, world: &dyn WorldView, reference: BlockPos, bounds: Option<BoundingBox>, out: &mut Vec<PiecePart>) -> bool {
        match element {
            StructurePoolElement::Empty => true,
            StructurePoolElement::Feature { feature, .. } => {
                // 不看范围：`list` 里的地物，片碰到几个区块原版就放几次
                out.push(PiecePart::Feature { id: feature.clone(), pos: self.position });
                true
            }
            StructurePoolElement::List { elements, .. } => elements.iter().all(|e| self.add_parts(e, data, world, reference, bounds, out)),
            StructurePoolElement::Single(s) => self.add_template(s, data, world, reference, bounds, out),
        }
    }

    fn add_template(&self, s: &SinglePoolElement, data: &StructureData, world: &dyn WorldView, reference: BlockPos, bounds: Option<BoundingBox>, out: &mut Vec<PiecePart>) -> bool {
        let template = data.template_at(s.template);
        let nothing = template.palettes.first().is_none_or(|p| p.is_empty() && template.entities.is_empty());
        if nothing || template.size.x < 1 || template.size.y < 1 || template.size.z < 1 {
            return false;
        }
        let builtin = &data.builtin;
        let mut processors: Vec<&StructureProcessor> = Vec::with_capacity(s.processors.len() + 3);
        if !s.legacy {
            processors.push(&builtin.ignore_structure_block);
        }
        processors.push(&builtin.jigsaw_replacement);
        processors.extend(s.processors.iter());
        if s.projection == Projection::TerrainMatching {
            processors.push(&builtin.gravity);
        }
        if s.legacy {
            processors.push(&builtin.ignore_structure_and_air);
        }
        let settings = StructurePlaceSettings { rotation: self.rotation, bounding_box: bounds, processors };
        let mut blocks = process_block_infos(data, world, template, self.position, reference, &settings);
        if let Some(b) = bounds {
            blocks.retain(|i| b.contains(i.pos));
        }
        for b in &mut blocks {
            b.state = data.blocks().rotate(b.state, self.rotation);
        }
        let place = |e: &StructureEntityInfo| {
            let block_pos = e.block_pos.rotate(self.rotation).add(self.position);
            bounds.is_none_or(|b| b.contains(block_pos)).then(|| {
                let [x, y, z] = e.pos;
                let (x, z) = match self.rotation {
                    Rotation::None => (x, z),
                    Rotation::Clockwise90 => (1.0 - z, x),
                    Rotation::Clockwise180 => (1.0 - x, 1.0 - z),
                    Rotation::Counterclockwise90 => (z, 1.0 - x),
                };
                let p = self.position;
                StructureEntityInfo { pos: [x + p.x as f64, y + p.y as f64, z + p.z as f64], block_pos, nbt: e.nbt.clone() }
            })
        };
        out.push(PiecePart::Template {
            waterlogging: s.override_liquid_settings.unwrap_or(self.liquid_settings) == LiquidSettings::ApplyWaterlogging,
            blocks,
            entities: template.entities.iter().filter_map(place).collect(),
        });
        true
    }
}
