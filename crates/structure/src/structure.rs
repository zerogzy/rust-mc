//! 拼图式结构的定义和生成出来的片（`JigsawStructure`、`StructureStart`、`PoolElementStructurePiece`）。

use crate::coded::CodedPiece;
use crate::geom::{BlockPos, BoundingBox, ChunkPos, Mirror, Rotation};
pub use crate::jigsaw::JigsawJunction;
use crate::jigsaw::{Placement, Stub};
use crate::json::*;
use crate::pool::{LiquidSettings, PoolAliasBinding, Projection, SinglePoolElement, StructurePoolElement};
use crate::processor::{StructurePlaceSettings, StructureProcessor, process_block_infos};
use crate::provider::{HeightProvider, VerticalAnchor, WorldGenerationContext};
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

/// `GenerationStep.Decoration` 各项的名字，次序照原版枚举；结构的 `step` 是这里的下标。
pub const GENERATION_STEPS: [&str; 11] = [
    "raw_generation",
    "lakes",
    "local_modifications",
    "underground_structures",
    "surface_structures",
    "strongholds",
    "underground_ores",
    "underground_decoration",
    "fluid_springs",
    "vegetal_decoration",
    "top_layer_modification",
];

/// 在结构的范围里换掉群系的生成名单（26.3 `StructureSpawnOverride`）。
#[derive(Clone, Debug, PartialEq)]
pub struct StructureSpawnOverride {
    /// 生物分类的名字（`MobCategory.getSerializedName`）。
    pub category: String,
    /// `bounding_box`：true 是整个结构的包围盒（`full`），false 是逐片的（`piece`）。
    pub full: bool,
    /// 名单原样，空的就是不许生成。
    pub spawns: Vec<Value>,
}

// 自然生成每个区块、每类试三群，即使一直放不成也最多试 3 × 64 次。
const MAX_SPAWN_COUNT: u32 = 64;

impl StructureSpawnOverride {
    pub(crate) fn parse_all(v: &Value) -> R<Vec<Self>> {
        let map = v.as_object().ok_or("spawn_overrides 不是对象")?;
        let one = |(category, o): (&String, &Value)| {
            let full = match text(field(o, "bounding_box")?)? {
                "full" => true,
                "piece" => false,
                b => return Err(format!("spawn_overrides 的 bounding_box 没有 {b}")),
            };
            let spawns = field(o, "spawns")?.as_array().ok_or("spawn_overrides 的 spawns 不是列表")?;
            let uint = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
            spawns.iter().try_fold(0u32, |total, entry| {
                let count = &entry["count"];
                // 数量的三种写法和使用名单的 SpawnEntry::parse 一样。
                let range = match count["type"].as_str() {
                    None => uint(count).map(|n| (n, n)),
                    Some("minecraft:constant") => uint(&count["value"]).map(|n| (n, n)),
                    Some("minecraft:uniform") => uint(&count["min_inclusive"]).zip(uint(&count["max_inclusive"])),
                    Some(_) => None,
                };
                if !range.is_some_and(|(min, max)| 1 <= min && min <= max && max <= MAX_SPAWN_COUNT) {
                    return Err(format!("spawn_overrides 的 {category} 有无效的 count {count}，须在 1～{MAX_SPAWN_COUNT}"));
                }
                let weight = uint(&entry["weight"]).ok_or_else(|| format!("spawn_overrides 的 {category} 有无效的 weight"))?;
                total.checked_add(weight).ok_or_else(|| format!("spawn_overrides 的 {category} 权重加起来太大"))
            })?;
            Ok(Self { category: category.clone(), full, spawns: spawns.clone() })
        };
        map.iter().map(one).collect()
    }
}

#[derive(Debug)]
pub struct JigsawStructure {
    /// 结构的 id；[`generate_jigsaw`] 临时造的那个是空的。
    pub id: Arc<str>,
    pub biomes: HashSet<Arc<str>>,
    /// 在哪个生成阶段放进世界（`Structure.StructureSettings.step`），[`GENERATION_STEPS`] 的下标，0～10。
    pub step: u8,
    pub terrain_adaptation: TerrainAdjustment,
    pub spawn_overrides: Vec<StructureSpawnOverride>,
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
    /// `id`、`start_pool` 由调用方最后填上。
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
        // 原版里是必填的
        let step = text(field(v, "step")?)?;
        let step = GENERATION_STEPS.iter().position(|s| *s == step).ok_or_else(|| format!("没有生成阶段 {step}"))? as u8;
        let structure = JigsawStructure {
            id: "".into(),
            biomes: loader.tags.biome_set(field(v, "biomes")?)?,
            step,
            terrain_adaptation,
            spawn_overrides: opt(v, "spawn_overrides").map_or(Ok(Vec::new()), StructureSpawnOverride::parse_all)?,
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

    /// `Structure.findValidGenerationPoint`：挑好中心片、定下起点，查过起点处的群系，还没往外接。
    fn begin<'a>(&'a self, data: &'a StructureData, terrain: &'a dyn Terrain, seed: i64, chunk: ChunkPos, valid_biome: &dyn Fn(&str) -> bool) -> Option<(Placement<'a>, Stub)> {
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
        valid_biome(terrain.biome(p.x >> 2, p.y >> 2, p.z >> 2)).then_some((placement, stub))
    }

    /// [`Self::generate`] 在这里生成得出来没有，不拼片。
    pub fn check(&self, data: &StructureData, terrain: &dyn Terrain, seed: i64, chunk: ChunkPos, valid_biome: &dyn Fn(&str) -> bool) -> bool {
        // 深度 0 的一片都没有，不算生成出来；别的至少有中心片
        self.max_depth != 0 && self.begin(data, terrain, seed, chunk, valid_biome).is_some()
    }

    /// 在一个区块生成这个结构；生成不出来时 `None`。`valid_biome` 判断起点处的群系，一般是 `|b| self.biomes.contains(b)`。
    pub fn generate(&self, data: &StructureData, terrain: &dyn Terrain, seed: i64, chunk: ChunkPos, valid_biome: &dyn Fn(&str) -> bool) -> Option<StructureStart> {
        let (placement, stub) = self.begin(data, terrain, seed, chunk, valid_biome)?;
        let pieces = placement.finish(stub);
        let bounds = pieces.iter().map(|p| p.bounding_box).reduce(|a, b| a.union(&b))?;
        let bounding_box = if self.terrain_adaptation == TerrainAdjustment::None { bounds } else { bounds.inflated_by(12) };
        Some(StructureStart { structure: self.id.clone(), pieces, coded: None, bounding_box, chunk, terrain_adaptation: self.terrain_adaptation })
    }
}

/// `/place jigsaw` 用的拼接，照原版 `JigsawPlacement.generateJigsaw(level, pool, target, maxDepth, position, keepJigsaws)`：
/// 从 `pool` 里挑中心片，把它名字是 `target` 的接口对到 `position` 上，再往外接 `max_depth` 层。
///
/// 照原版写死的参数：不给房子里的片预留高度（`doExpansionHack` 是 false）、不投影到高度图、离中心最远 128 格（水平和垂直都是）、
/// 没有池的别名、`DimensionPadding.ZERO`、`LiquidSettings.APPLY_WATERLOGGING`；随机数是 `Structure.GenerationContext` 给的
/// `setLargeFeatureSeed(世界种子, position 所在的区块)`；群系不查（原版传的条件恒真，也不调 `isValidBiome`）。
///
/// 返回的片用 [`PoolElementStructurePiece::parts`] 取方块，`bounds` 传 `None`（原版是 `BoundingBox.infinite()`）；
/// **参照点传 `position`**，不是 [`StructureStart::reference_pos`]（原版 `poolPiece.place(…, position, keepJigsaws)`）。
/// 命令里 `keepJigsaws` 是 false，`parts` 给的正是拼图方块换掉以后的。
///
/// 返回值里 `structure` 是空的（原版这里没有结构，也不登记起点），`chunk` 是 `position` 所在的区块。
/// `pool`、`target` 不是合法的 id、`pool` 不存在、挑中空元素、中心片里没有叫 `target` 的接口时 `None`。
/// `max_depth` 是 0 时原版算成功但一片都不放，这里也给 `None`（命令的参数范围是 1～20，走不到）。
pub fn generate_jigsaw(data: &StructureData, terrain: &dyn Terrain, seed: i64, pool: &str, target: &str, max_depth: i32, position: BlockPos) -> Option<StructureStart> {
    let pool = crate::block::identifier(pool)?;
    let target = crate::block::identifier(target)?;
    let structure = JigsawStructure {
        id: "".into(),
        biomes: HashSet::new(),
        // 这个临时的结构不进注册表，用不到
        step: 0,
        terrain_adaptation: TerrainAdjustment::None,
        spawn_overrides: Vec::new(),
        start_pool: *data.pool_index.get(&pool)?,
        start_pool_name: Some(pool),
        start_jigsaw_name: Some(target),
        max_depth,
        // 高度由 position 给，用不到
        start_height: HeightProvider::Constant(VerticalAnchor::Absolute(0)),
        use_expansion_hack: false,
        project_start_to_heightmap: None,
        max_distance_from_center: (128, 128),
        pool_aliases: Vec::new(),
        dimension_padding: (0, 0),
        liquid_settings: LiquidSettings::ApplyWaterlogging,
    };
    let chunk = ChunkPos::new(position.x >> 4, position.z >> 4);
    let random = LegacyRandom::large_feature(seed, chunk.x, chunk.z);
    let placement = Placement { data, terrain, structure: &structure, aliases: HashMap::new() };
    let stub = placement.start(position, random, &|_| true)?;
    let pieces = placement.finish(stub);
    let bounding_box = pieces.iter().map(|p| p.bounding_box).reduce(|a, b| a.union(&b))?;
    Some(StructureStart { structure: structure.id.clone(), pieces, coded: None, bounding_box, chunk, terrain_adaptation: TerrainAdjustment::None })
}

/// [`place_template`] 的结果。
#[derive(Clone, PartialEq, Debug)]
pub struct PlacedTemplate {
    /// `StructureTemplate.placeInWorld` 的返回值：模板没有调色板、挑中的调色板没有方块而且模板没有实体、或者尺寸有一边不到 1 时是
    /// `false`（命令报"放置失败"），这时下面两个都是空的。方块全被 `integrity` 去掉了仍然是 `true`。
    pub placed: bool,
    /// 世界坐标、状态转好了的方块，次序照模板（放的次序）。
    pub blocks: Vec<StructureBlockInfo>,
    pub entities: Vec<StructureEntityInfo>,
}

/// `/place template` 用的：把一个模板放在 `pos`，照原版 `PlaceCommand.placeTemplate` 里的
/// `StructureTemplate.placeInWorld(level, pos, pos, settings, random, flags)`。只算出要放什么，不写世界。模板不存在、读不了时 `None`。
///
/// - 没有默认的处理器：空气、拼图方块、结构方块、结构空位（`structure_void`）都原样给出——原版 `placeInWorld` 对结构空位没有
///   特别的规则，它只是存模板时不存进去（`fillFromWorld`）。
/// - `integrity < 1.0` 时加一个 `BlockRotProcessor(integrity)`，随机数是 `StructureBlockEntity.createRandom(seed)`
///   设进 `StructurePlaceSettings.setRandom` 的那一个，全程共用：先抽一次调色板（`getRandomPalette`，只有一个调色板也抽），
///   再照模板里方块的次序（`processBlockInfos` 的遍历次序）每个方块抽一次 `nextFloat`，抽到的数大于 `integrity` 的去掉。
///   原版 `seed == 0` 时用当前时间当种子；这里传进来什么就用什么，要这个行为的调用方自己换成时间。
/// - `integrity >= 1.0` 时没有处理器，调色板按位置挑（`getRandom(pos)` 用 `Mth.getSeed(pos)`），和世界生成那条路一样。
/// - 不做镜像（要镜像用 [`place_template_mirrored`]），旋转的轴心在 `pos`。实体也给出（`ignoreEntities` 默认是 false）。
/// - 默认的含水设置是 `APPLY_WATERLOGGING`：原来有水的地方，放下去的方块能含水的要含水，由调用方做。
/// - 带战利品表的容器，原版放的时候用**另一个** `createRandom(seed)` 逐个抽 `nextLong` 写进 `LootTableSeed`，由调用方做。
///
/// `world` 现在用不到（`BlockRotProcessor` 不读世界），留着是为了以后加别的处理器时签名不变。
pub fn place_template(data: &StructureData, _world: &dyn WorldView, id: &str, pos: BlockPos, rotation: Rotation, integrity: f32, seed: i64) -> Option<PlacedTemplate> {
    place_template_mirrored(data, id, pos, Mirror::None, rotation, integrity, seed)
}

/// 同 [`place_template`]，先镜像、再旋转，轴心都在 `pos`（`PlaceCommand` 不做位置修正，镜像后的模板长在 `pos` 的另一边）。
pub fn place_template_mirrored(data: &StructureData, id: &str, pos: BlockPos, mirror: Mirror, rotation: Rotation, integrity: f32, seed: i64) -> Option<PlacedTemplate> {
    let template = data.template(&crate::block::identifier(id)?)?;
    let failed = PlacedTemplate { placed: false, blocks: Vec::new(), entities: Vec::new() };
    let mut shared = (integrity < 1.0).then(|| LegacyRandom::new(seed));
    let palette = match &mut shared {
        _ if template.palettes.is_empty() => return Some(failed),
        Some(random) => random.next_int_bound(template.palettes.len() as i32) as usize,
        None => template.palette_at(pos)?,
    };
    let list = &template.palettes[palette];
    if (list.is_empty() && template.entities.is_empty()) || template.size.x < 1 || template.size.y < 1 || template.size.z < 1 {
        return Some(failed);
    }
    let mut blocks = Vec::with_capacity(list.len());
    for b in list {
        // BlockRotProcessor.processBlock：`!(random.nextFloat() <= integrity)` 的去掉
        if let Some(random) = &mut shared
            && !(random.next_float() <= integrity)
        {
            continue;
        }
        let state = data.blocks().rotate(data.blocks().mirror(b.state, mirror), rotation);
        blocks.push(StructureBlockInfo { pos: mirror.pos(b.pos).rotate(rotation).add(pos), state, nbt: b.nbt.clone() });
    }
    // 生物的坐标翻的是 1 − z、1 − x（`transform(Vec3, …)`）
    let flip = |e: &StructureEntityInfo| {
        let [x, y, z] = e.pos;
        let at = match mirror {
            Mirror::None => e.pos,
            Mirror::LeftRight => [x, y, 1.0 - z],
            Mirror::FrontBack => [1.0 - x, y, z],
        };
        // Entity.mirror
        let yaw = match mirror {
            Mirror::None => e.yaw,
            Mirror::LeftRight => 180.0 - e.yaw,
            Mirror::FrontBack => -e.yaw,
        };
        StructureEntityInfo { pos: at, block_pos: mirror.pos(e.block_pos), yaw, nbt: e.nbt.clone() }
    };
    Some(PlacedTemplate { placed: true, blocks, entities: template.entities.iter().filter_map(|e| place_entity(&flip(e), pos, rotation, None)).collect() })
}

/// 模板转了 `rotation` 以后的尺寸 (x, y, z)（`StructureTemplate.getSize(Rotation)`：转 90° 时 x、z 对调）；模板不存在时 `None`。
/// 原版 `PlaceCommand.placeTemplate` 查区块加载用的是没转的尺寸（`pos` 到 `pos.offset(getSize())`），转了以后模板实际占的地方
/// 可能在这个范围外面；照原版就传 `Rotation::None`，调用方自己定。
pub fn template_size(data: &StructureData, id: &str, rotation: Rotation) -> Option<(i32, i32, i32)> {
    let size = data.template(&crate::block::identifier(id)?)?.size;
    Some(match rotation {
        Rotation::Clockwise90 | Rotation::Counterclockwise90 => (size.z, size.y, size.x),
        Rotation::None | Rotation::Clockwise180 => (size.x, size.y, size.z),
    })
}

/// `StructureTemplate.placeEntities` 里一个实体放到哪：模板放在 `position`、转了 `rotation`；不在 `bounds` 里的 `None`。
pub(crate) fn place_entity(e: &StructureEntityInfo, position: BlockPos, rotation: Rotation, bounds: Option<BoundingBox>) -> Option<StructureEntityInfo> {
    let block_pos = e.block_pos.rotate(rotation).add(position);
    bounds.is_none_or(|b| b.contains(block_pos)).then(|| {
        let [x, y, z] = e.pos;
        // 朝向照 Entity.rotate
        let (x, z, turn) = match rotation {
            Rotation::None => (x, z, 0.0),
            Rotation::Clockwise90 => (1.0 - z, x, 90.0),
            Rotation::Clockwise180 => (1.0 - x, 1.0 - z, 180.0),
            Rotation::Counterclockwise90 => (z, 1.0 - x, 270.0),
        };
        StructureEntityInfo { pos: [x + position.x as f64, y + position.y as f64, z + position.z as f64], block_pos, yaw: (e.yaw + turn).rem_euclid(360.0), nbt: e.nbt.clone() }
    })
}

/// 一个生成出来的结构：拼图式的至少有一片 `pieces`，写死的只有一片 `coded`。
#[derive(Clone, Debug)]
pub struct StructureStart {
    /// 结构的 id；[`generate_jigsaw`] 给的是空的。
    pub structure: Arc<str>,
    pub pieces: Vec<PoolElementStructurePiece>,
    pub coded: Option<CodedPiece>,
    /// 全部片的范围；要改地形的往外扩 12 格。
    pub bounding_box: BoundingBox,
    pub chunk: ChunkPos,
    pub terrain_adaptation: TerrainAdjustment,
}

impl StructureStart {
    /// 处理器里按距离算概率时的参照点：第一片的中心、底面。
    pub fn reference_pos(&self) -> BlockPos {
        let b = self.pieces.first().map_or(&self.bounding_box, |p| &p.bounding_box);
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
        let place = |e: &StructureEntityInfo| place_entity(e, self.position, self.rotation, bounds);
        out.push(PiecePart::Template {
            waterlogging: s.override_liquid_settings.unwrap_or(self.liquid_settings) == LiquidSettings::ApplyWaterlogging,
            blocks,
            entities: template.entities.iter().filter_map(place).collect(),
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn spawn_override_counts_are_bounded() {
        let parse = |count| {
            StructureSpawnOverride::parse_all(&json!({
                "monster": {"bounding_box": "full", "spawns": [{"type": "minecraft:zombie", "weight": 1, "count": count}]}
            }))
        };
        for count in [
            json!(1),
            json!({"type": "minecraft:constant", "value": MAX_SPAWN_COUNT}),
            json!({"type": "minecraft:uniform", "min_inclusive": 1, "max_inclusive": MAX_SPAWN_COUNT}),
        ] {
            let parsed = parse(count.clone()).unwrap();
            assert_eq!(parsed[0].spawns[0]["count"], count);
        }
        for count in [
            json!(0),
            json!(-1),
            json!(1.5),
            json!(u32::MAX),
            json!({"type": "minecraft:constant", "value": MAX_SPAWN_COUNT + 1}),
            json!({"type": "minecraft:uniform", "min_inclusive": 1, "max_inclusive": MAX_SPAWN_COUNT + 1}),
            json!({"type": "minecraft:uniform", "min_inclusive": 0, "max_inclusive": 1}),
            json!({"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 1}),
        ] {
            assert!(parse(count.clone()).unwrap_err().contains("count"), "应当拒绝 {count}");
        }
    }

    #[test]
    fn spawn_override_weights_are_summed_per_category() {
        let entry = |weight| json!({"type": "minecraft:zombie", "weight": weight, "count": 1});
        let parse = |second_weight| {
            StructureSpawnOverride::parse_all(&json!({
                "creature": {"bounding_box": "full", "spawns": [entry(1)]},
                "monster": {"bounding_box": "piece", "spawns": [entry(u32::MAX - 1), entry(second_weight)]},
                "ambient": {"bounding_box": "full", "spawns": []}
            }))
        };
        let parsed = parse(1).unwrap();
        assert!(parsed.iter().find(|o| o.category == "ambient").unwrap().spawns.is_empty());
        assert!(parse(2).unwrap_err().contains("权重加起来太大"));
    }
}
