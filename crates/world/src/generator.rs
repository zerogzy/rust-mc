//! 区块生成器的接口和注册表（openspec 变更 vanilla-terrain，design.md D4）。
//!
//! | 这里 | 照的原件（26.3） |
//! |---|---|
//! | [`ChunkGenerator`] | `net.minecraft.world.level.chunk.ChunkGenerator` |
//! | [`DimensionType`] | `net.minecraft.world.level.dimension.DimensionType`，在 [`crate::dimension`] |
//! | [`LevelStem`] | `net.minecraft.world.level.dimension.LevelStem` |
//! | [`WorldPreset`] | `net.minecraft.world.level.levelgen.presets.WorldPreset`（只有主世界） |
//! | [`Registry`] | `BuiltInRegistries.CHUNK_GENERATOR`、`Registries.WORLD_PRESET` |
//!
//! 引擎自带两个预设：原版、超平坦。模组用 `Registrar::chunk_generator`、`world_preset` 加，真实地球在 `mods/real_earth`。

use crate::biome::{Biomes, Tags};
use crate::climate::Climate;
pub use crate::dimension::DimensionType;
use crate::generated::{Generated, Set};
use crate::lod::{Crown, TopOverrides};
use crate::terrain_gen::{Ground, Terrain, biome};
use crate::trees::Kind;
use crate::{Column, Identifier};
use glam::IVec3;
use levelgen::BiomeKey;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, OnceLock};

/// 生成地形的东西。必须写的只有生成一列和取一片地面，其余有默认实现。
/// 会在好几个后台线程上同时被调用，同一个位置每次都要给一样的结果。
/// 生成器留着的一种中间结果：算过几个、现在留着几个、占多少字节。查有没有反复重算用。
#[derive(Clone, Copy, Debug)]
pub struct Work {
    pub name: &'static str,
    pub made: u64,
    pub held: usize,
    pub bytes: usize,
}

pub trait ChunkGenerator: Send + Sync {
    /// 现在同时在几处加载、各到几列远：留的中间结果照它放大缩小。不影响生成出来的东西。
    fn crowd(&self, _places: usize, _radius: i32) {}

    /// 留着的各种中间结果（[`Work`]）；没有是空的。
    fn work(&self) -> Vec<Work> {
        Vec::new()
    }

    /// 生成一列（区块坐标），高度必须是维度类型的高度。`open` = 已经挖到附近的区段（按位）。None = 数据还没到，过一会儿再来。
    fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Arc<Column>>;

    /// n×n 个格子的地面，每格 step 宽，取格子中间那一点（远景、地图用）。None = 数据还没到。
    fn grounds(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>>;

    /// 同 [`Self::grounds`]，地图的远处用，可以粗一些。
    fn sketch(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        self.grounds(x0, z0, step, n)
    }

    /// 这片格子（同 [`Self::grounds`]，`ground` 是它的结果）地面上长的东西，顺便把盖着雪、结了冰的地面换掉
    /// （openspec 变更 terrain-features，design.md D7）。`step` 是 2 的幂；`overrides` 是玩家改过的地表，砍掉的树不要再给。
    /// None = 什么都不长。
    fn cover(&self, _x0: i32, _z0: i32, _step: i32, _n: usize, _ground: &mut [Ground], _overrides: &TopOverrides) -> Option<Vec<Crown>> {
        None
    }

    /// 地图粗的几级，一格比树宽，不画一棵棵的树冠（[`Self::cover`]），按疏密掺树叶的颜色：这里给有哪几种树林，
    /// 每种是一串按比例出现的树。None = 粗的几级也照 `cover` 画。同一个生成器每次给的要一样。
    fn forests(&self) -> Option<Vec<Vec<Kind>>> {
        None
    }

    /// 这一格是哪种树林（[`Self::forests`] 的下标）、多密（0..1，0 = 没有树）。`forests` 是 None 的不会被调用。
    fn forest(&self, _x: i32, _z: i32, _ground: &Ground) -> (usize, f32) {
        (0, 0.0)
    }

    /// 先去准备这一片（边长 n 格）要用的数据。
    fn prefetch(&self, _x0: i32, _z0: i32, _n: usize) {}

    /// 要下载数据的生成器：现在下得怎么样。别的是 None。
    fn loading(&self) -> Option<Loading> {
        None
    }

    /// 新世界里玩家一开始朝哪边（度，0 = 南，90 = 西）；None = 不管。
    fn spawn_angle(&self) -> Option<f32> {
        None
    }

    /// 这一列（区块坐标）的气候。
    fn climate(&self, _cx: i32, _cz: i32) -> Climate {
        Climate::PLAINS
    }

    /// 沉浸工程矿脉用的群系标签（[`biome`]）。None = 数据还没到。
    fn biomes(&self, _x: i32, _z: i32) -> Option<u16> {
        Some(biome::CLAY_PAN)
    }

    /// 这一列里天然的蜂巢。
    fn nests(&self, _cx: i32, _cz: i32) -> Vec<IVec3> {
        Vec::new()
    }

    /// 这些区段（按位）里还没露出来的地底，把矿放进去。返回实际放了哪些。
    fn unearth(&self, _col: &mut Column, _cx: i32, _cz: i32, _which: u128) -> u128 {
        0
    }

    /// 现在有哪些模组的地物（记进 `generated.json`）。
    fn feature_set(&self) -> Set {
        Vec::new()
    }

    /// 方块位置的群系；按气候带的世界没有。
    fn biome(&self, _x: i32, _y: i32, _z: i32) -> Option<BiomeKey> {
        None
    }

    /// 高度 `y` 上从 (x0, z0) 起 n×n 个点、每点隔 `step` 格的 [`Self::biome`]，先 x 后 z；按气候带的世界没有。
    fn biome_layer(&self, x0: i32, y: i32, z0: i32, step: i32, n: i32) -> Option<Vec<BiomeKey>> {
        (0..n * n).map(|i| self.biome(x0 + i % n * step, y, z0 + i / n * step)).collect()
    }

    /// 四分之一格坐标的群系，不经过方块位置那一层随机偏移（`BiomeManager.getNoiseBiomeAtQuart`）；按气候带的世界没有。
    fn noise_biome(&self, _qx: i32, _qy: i32, _qz: i32) -> Option<BiomeKey> {
        None
    }

    /// 从 (x0, z0) 起 nx×nz 个点、每点隔 step 格（4 的倍数）的地表群系，先 x 后 z；按气候带的世界没有。
    fn surface_biomes(&self, _x0: i32, _z0: i32, _step: i32, _nx: usize, _nz: usize) -> Option<Vec<BiomeKey>> {
        None
    }

    /// `/fillbiome`：方块坐标 `lo..=hi` 盖到的四分之一格里，`filter` 认的都换成 `to`，返回真的变了几格。
    /// 只改查出来的群系，不改生成（openspec 变更 commands-terrain，design.md D1）。
    fn fill_biomes(&self, _lo: [i32; 3], _hi: [i32; 3], _to: &str, _filter: &dyn Fn(BiomeKey) -> bool) -> usize {
        0
    }

    /// 放回存档里改过的群系。
    fn load_biomes(&self, _saved: &crate::biome_edits::BiomeEdits) {}

    /// 改过的群系；没有群系的世界是 None。
    fn edited_biomes(&self) -> Option<&crate::biome_edits::Edited> {
        None
    }

    /// 群系的气温、颜色、标签；按气候带的世界没有。
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        None
    }

    /// 没有群系、草木颜色又跟着地方变的世界：从 `origin` 起 size×size 个点、每点 `texel` 格的草、树叶、水的颜色，
    /// 各三个数（红绿蓝，sRGB 0..255）。None = 到处都是平原的颜色。
    fn climate_tint(&self, _origin: [i32; 2], _texel: i32, _size: usize) -> Option<Vec<[f32; 9]>> {
        None
    }

    /// 这一片的 [`Self::climate_tint`] 问得到了。false = 还没到，过一会儿再来（`climate_tint` 的 None 是「到处一样」）。
    fn tint_ready(&self, _origin: [i32; 2], _texel: i32, _size: usize) -> bool {
        true
    }

    /// 相机周围那张颜色图用 [`Self::climate_tint`] 时，一个点多少格。
    fn tint_texel(&self) -> i32 {
        crate::tint::TEXEL
    }

    /// 这一列里的结构：有结构和没结构差在哪些格子、结构带来哪些生物（openspec 变更 terrain-structures，design.md D1、D2）。
    /// [`Self::column`] 给的是没结构的；一列第一次生成时把这里的差别当改动记下。None = 这一列碰不到结构。
    fn structures(&self, _cx: i32, _cz: i32) -> Option<Baked> {
        None
    }

    /// 碰到这一列、在自己的范围里换掉群系生成名单的结构（openspec 变更 vanilla-biome-spawns，design.md D7）。
    fn spawn_boxes(&self, _cx: i32, _cz: i32) -> Vec<crate::biome::SpawnBox> {
        Vec::new()
    }

    /// 现在启用的结构集（记进 `generated.json`）。
    fn structure_sets(&self) -> Set {
        Vec::new()
    }

    /// 起点在这个区块的结构，照结构集在注册表里的次序（26.3 `ChunkGenerator.createStructures`）。
    fn structure_starts(&self, _cx: i32, _cz: i32) -> Vec<Arc<structure::StructureStart>> {
        Vec::new()
    }

    /// [`Self::structure_starts`] 有哪些结构：只算起点的位置和群系，不拼片。
    fn structure_ids(&self, _cx: i32, _cz: i32) -> Vec<Arc<str>> {
        Vec::new()
    }

    /// 读进来的结构数据（命令要查结构、标签、模板池、模板）；不读结构的生成器没有。
    fn structure_data(&self) -> Option<&structure::StructureData> {
        None
    }

    /// `/locate biome`：离 `from` 最近的、`wanted` 认的群系和它的位置（26.3 `BiomeSource.findClosestBiome3d`，
    /// 半径 6400，水平每 32 格、竖直每 64 格一点）。没有群系的世界是 None。
    fn locate_biome(&self, _wanted: &dyn Fn(BiomeKey) -> bool, _from: [i32; 3]) -> Option<(BiomeKey, [i32; 3])> {
        None
    }

    /// `/locate structure`：离 `from` 最近的 `wanted` 里的结构，(结构 id, 报的位置)；最多找 `radius` 圈
    /// （26.3 `ChunkGenerator.findNearestMapStructure`）。
    fn locate_structure(&self, wanted: &[&str], from: [i32; 3], radius: i32) -> Option<(String, [i32; 3])> {
        self.locate_unclaimed_structure(wanted, from, radius, &|_, _| true).map(|f| (f.id, f.pos))
    }

    /// 同 [`Self::locate_structure`]，碰到一座就问一次 `claim(结构 id, 起点区块)`（`tryAddReference`），假的跳过。
    /// 说了真的不一定是返回的那座：别的结构集在同一圈里可能有更近的。
    fn locate_unclaimed_structure(&self, _wanted: &[&str], _from: [i32; 3], _radius: i32, _claim: &dyn Fn(&str, (i32, i32)) -> bool) -> Option<FoundStructure> {
        None
    }

    /// 包围盒包住这一格的、`wanted` 里的结构：(结构 id, 起点区块)（26.3 `StructureManager.getStructureAt`）。
    fn structure_at(&self, _wanted: &[&str], _pos: [i32; 3]) -> Option<(String, (i32, i32))> {
        None
    }

    /// 有没有这个地物（`/place feature` 的名字，`worldgen/feature`）。
    fn has_feature(&self, _id: &str) -> bool {
        false
    }

    /// `/place feature`：在 `pos` 放地物 `id`，`block` 给现在世界里周围 3×3 个区块的方块。返回放没放成，和要改的方块
    /// （没放成的也可能已经写了几格，原版不退回）。
    fn place_feature(&self, _id: &str, _pos: [i32; 3], _seed: i64, _block: &dyn Fn(i32, i32, i32) -> crate::BlockId) -> (bool, Vec<([i32; 3], crate::BlockId)>) {
        (false, Vec::new())
    }

    /// `/place structure`：在 `pos` 所在的区块拼出结构 `id`。None = 拼不出来。
    fn place_structure(&self, _id: &str, _pos: [i32; 3]) -> Option<Placed> {
        None
    }

    /// `/place jigsaw`：从模板池 `pool` 挑中心片，名字是 `target` 的接口对到 `pos` 上，往外接 `max_depth` 层。
    fn place_jigsaw(&self, _pool: &str, _target: &str, _max_depth: i32, _pos: [i32; 3]) -> Option<Placed> {
        None
    }

    /// 模板没转时的尺寸；没有这个模板时 None。
    fn template_size(&self, _id: &str) -> Option<[i32; 3]> {
        None
    }

    /// `/place template`：先照 `mirror` 翻（0 = 不翻，1 = 沿 z，2 = 沿 x），再顺时针转 `rotation` 个 90°；
    /// `integrity` 小于 1 时照种子随机去掉一些方块。
    fn place_template(&self, _id: &str, _pos: [i32; 3], _mirror: u8, _rotation: u8, _integrity: f32, _seed: i64) -> Option<Placed> {
        None
    }

    /// 结构里没放的东西和次数：引擎没有的方块（方块名）、`list` 里的地物（`地物 <名字>`）。
    fn structure_skipped(&self) -> Vec<(String, u64)> {
        Vec::new()
    }

    /// 出生区块（26.3 `ChunkGenerator.getOrigin`），新建世界时绕着它找世界出生点。
    /// None = 没有世界出生点，玩家从原点往外找干地（openspec 变更 vanilla-spawn，design.md D1）。
    fn origin(&self) -> Option<(i32, i32)> {
        None
    }
}

/// 一列里结构带来的东西（[`ChunkGenerator::structures`]）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Baked {
    /// 和没结构的那一列不一样的格子：列内的位置（[`crate::height::cell`]）和有结构时的方块。
    pub blocks: Vec<(u32, crate::BlockId)>,
    pub mobs: Vec<Mob>,
    /// 模板里的方块实体的数据，照写的先后；位置都在 `blocks` 里。
    pub entities: Vec<BlockData>,
}

/// 结构模板里一个方块实体的数据（openspec 变更 vanilla-extra-villages，design.md D3）。
#[derive(Clone, Debug, PartialEq)]
pub struct BlockData {
    /// 世界坐标。
    pub pos: [i32; 3],
    /// 模板里写的，原样带着。
    pub nbt: Arc<Compound>,
    /// 能记战利品表的容器（`RandomizableContainer`）的 `LootTableSeed`，盖掉 `nbt` 里的；别的方块是 `None`。
    /// `/place structure`、`/place jigsaw` 的（[`Placed`]）是 0，由放的人换成世界的随机数。
    pub loot_seed: Option<i64>,
}

/// 结构模板里的 NBT。
pub use structure::nbt::{Compound, Tag as NbtTag};

/// 找到的一座结构（[`ChunkGenerator::locate_unclaimed_structure`]）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundStructure {
    pub id: String,
    /// 起点在哪个区块。
    pub chunk: (i32, i32),
    /// 报的位置（`StructurePlacement.getLocatePos`）。
    pub pos: [i32; 3],
}

/// 命令要放进世界的一个结构（[`ChunkGenerator::place_structure`] 等）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed {
    /// 占的范围，两头都含；放之前这个范围里的区块都要加载着。
    pub min: [i32; 3],
    pub max: [i32; 3],
    /// 世界坐标，照放的先后（后面的盖前面的）。
    pub blocks: Vec<([i32; 3], crate::BlockId)>,
    pub mobs: Vec<Mob>,
    /// 方块实体的数据，照写的先后。
    pub entities: Vec<BlockData>,
}

/// 结构模板里的一个实体。
#[derive(Clone, Debug, PartialEq)]
pub struct Mob {
    /// 原版的实体 id，比如 `minecraft:cat`。
    pub id: String,
    /// 世界坐标。
    pub pos: [f64; 3],
    /// 跟着模板转好的朝向，0～360。
    pub yaw: f32,
    /// 模板里写的，原样带着（`Pos`、`Rotation` 是存模板时的）。
    pub nbt: Arc<Compound>,
    /// 载入以后还要 `finalizeSpawn`：拼图的片要，`/place template` 的不要（`StructurePlaceSettings.shouldFinalizeEntities`）。
    pub finalize: bool,
}

impl Mob {
    /// 没写 `id` 的给 `None`。
    pub fn of(e: &structure::StructureEntityInfo, finalize: bool) -> Option<Self> {
        Some(Self { id: e.nbt.get("id")?.as_str()?.to_owned(), pos: e.pos, yaw: e.yaw, nbt: e.nbt.clone(), finalize })
    }
}

/// 生成器的下载情况（[`ChunkGenerator::loading`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loading {
    /// 连不上网。
    pub offline: bool,
    /// 还有几个文件没下完。
    pub pending: usize,
}

/// 一个维度：维度类型、生成器类型和它的设置。
#[derive(Clone, Debug, PartialEq)]
pub struct LevelStem {
    pub dimension: DimensionType,
    /// 生成器类型的 id。
    pub generator: Identifier,
    /// 生成器的设置，内容由生成器自己定（真实地球是经纬度和比例尺）。
    pub settings: Value,
}

/// 世界预设：新建世界时选的“地图类型”。
#[derive(Clone, Debug)]
pub struct WorldPreset {
    pub id: Identifier,
    /// 名字的翻译键；没有翻译的直接显示。
    pub name: String,
    pub overworld: LevelStem,
    /// 主世界以外的维度：id 和 `{"type": …, "generator": …}`，写法和数据包的 `dimension` 文件一样（openspec 变更 level-set，design.md D4）。
    pub dimensions: Vec<(Identifier, Value)>,
}

/// 造生成器时能用的东西。
pub struct GeneratorContext<'a> {
    pub seed: i64,
    pub settings: &'a Value,
    pub dimension: &'a DimensionType,
    /// 原版的官方 jar；本机没有时是 None。
    pub jar: Option<&'a Path>,
    /// 不长自然植被的列（加入植被以前的老存档里玩家动过的地方）。
    pub bare: &'a [(i32, i32)],
    /// 哪些列以前生成过，里面只放那时候有的模组地物。
    pub generated: &'a Generated,
    /// 模组的地物表；没有模组加地物时是 None。
    pub table: Option<Arc<crate::worldgen::Table>>,
    /// 模组 jar 里的群系标签。[`Registry::create`] 会换成注册表里的。
    pub biome_tags: &'a Tags,
    /// 数据包和模组 jar（目录、zip、jar），次序是加载的次序，后面的盖掉前面的。原版地形从里面读拼图式结构
    /// （openspec 变更 terrain-structures，design.md D9）；空的就什么都不读。
    pub packs: &'a [std::path::PathBuf],
}

/// 造一个生成器，第二个参数是它登记在的登记处。失败时说明原因，世界就打不开。
pub type GeneratorFactory = fn(&GeneratorContext, &Registry) -> Result<Box<dyn ChunkGenerator>, String>;

fn vanilla(path: &str) -> Identifier {
    Identifier::of("minecraft", path).expect("自带的名字")
}

fn rmc(path: &str) -> Identifier {
    Identifier::of("rmc", path).expect("自带的名字")
}

/// 超平坦的 id，预设和生成器都叫它。
pub fn flat_id() -> Identifier {
    vanilla("flat")
}

/// 厚平地的预设：0 到 2047，草面在 y = 63。截图、自测视图和测试用，不在新建世界界面里列出。
pub fn thick_flat_id() -> Identifier {
    rmc("thick_flat")
}

/// 决定生成结果的源码和数据算成的一个数（`build.rs`，openspec 变更 gen-handshake，design.md D1）。
pub const ENGINE: &str = env!("RMC_GENERATOR_ENGINE");

/// 只凭种子、设置、官方 jar 和数据包就算得出来的生成器。模组的不知道靠什么，都不算（真实地球要下载地图数据）。
pub fn by_seed(id: Identifier) -> bool {
    id == flat_id() || id == vanilla("noise")
}

/// 登记的生成器类型和预设，按登记的先后。
#[derive(Clone)]
pub struct Registry {
    generators: Vec<(Identifier, GeneratorFactory)>,
    presets: Vec<WorldPreset>,
    /// 按名字找得到、但不在新建世界界面里列出的预设（照原版不进 `#minecraft:normal`、`#minecraft:extended` 标签的预设）。
    hidden: Vec<WorldPreset>,
    generator_aliases: Aliases,
    preset_aliases: Aliases,
    /// 模组 jar 里的群系标签，原版世界的群系要加上它们。
    pub biome_tags: Tags,
    /// 模组点名启用的官方结构集（[`Self::enable_structure_set`]）。
    structure_sets: BTreeSet<Identifier>,
}

/// 别名 → 名字。规矩照 NeoForge `BaseMappedRegistry` 的 `addAlias`、`resolve`（openspec 变更 earth-mod，design.md D2）。
#[derive(Clone, Default)]
struct Aliases(HashMap<Identifier, Identifier>);

impl Aliases {
    fn add(&mut self, from: Identifier, to: Identifier) -> Result<(), String> {
        if from == to {
            return Ok(());
        }
        if let Some(old) = self.0.get(&from).filter(|old| **old != to) {
            return Err(format!("别名 {from} 已经指向 {old}，不能再指向 {to}"));
        }
        // 只看别名、不看名字登记过没有：和登记的先后无关
        if self.resolve(to, |_| false) == from {
            return Err(format!("别名绕成了圈：{from} 指向 {to}，{to} 又指回 {from}"));
        }
        self.0.insert(from, to);
        Ok(())
    }

    /// 登记过的名字就是它自己，没有才看别名，可以接好几层。
    fn resolve(&self, mut name: Identifier, known: impl Fn(Identifier) -> bool) -> Identifier {
        while !known(name)
            && let Some(to) = self.0.get(&name)
        {
            name = *to;
        }
        name
    }
}

impl Registry {
    /// 引擎自带的。
    pub fn builtin() -> Self {
        let preset = |id, name: &str, dimension, generator, settings| WorldPreset { id, name: name.into(), overworld: LevelStem { dimension, generator, settings }, dimensions: Vec::new() };
        Self {
            generator_aliases: Default::default(),
            preset_aliases: Default::default(),
            biome_tags: Tags::new(),
            structure_sets: BTreeSet::new(),
            generators: vec![(flat_id(), crate::flat::factory), (vanilla("noise"), crate::vanilla::factory)],
            hidden: vec![preset(thick_flat_id(), "generator.minecraft.flat", DimensionType::tall(), flat_id(), json!({}))],
            presets: vec![
                // 形状照 data/minecraft/worldgen/world_preset/normal.json 的主世界
                preset(
                    vanilla("normal"),
                    "generator.minecraft.normal",
                    DimensionType::overworld(),
                    vanilla("noise"),
                    json!({ "settings": crate::vanilla::SETTINGS, "biome_source": { "type": "minecraft:multi_noise", "preset": "minecraft:overworld" } }),
                ),
                // 形状照 data/minecraft/worldgen/world_preset/flat.json 的主世界
                preset(flat_id(), "generator.minecraft.flat", DimensionType::overworld(), flat_id(), crate::flat::default_settings()),
            ],
        }
    }

    /// 登记一个生成器类型。同一个 id 登记两次报错。
    pub fn add_generator(&mut self, id: Identifier, f: GeneratorFactory) -> Result<(), String> {
        if self.generators.iter().any(|g| g.0 == id) {
            return Err(format!("生成器类型 {id} 登记了两次"));
        }
        self.generators.push((id, f));
        Ok(())
    }

    /// 登记一个预设。同一个 id 登记两次报错。
    pub fn add_preset(&mut self, p: WorldPreset) -> Result<(), String> {
        if self.every_preset().any(|q| q.id == p.id) {
            return Err(format!("世界预设 {} 登记了两次", p.id));
        }
        self.presets.push(p);
        Ok(())
    }

    /// 启用官方 jar 里的一个结构集（openspec 变更 vanilla-extra-villages，design.md D1）。没点名的官方结构集不生成；
    /// 数据包和模组 jar 里的一直启用，不用点名。几个模组点同一个只算一次。
    pub fn enable_structure_set(&mut self, id: Identifier) {
        self.structure_sets.insert(id);
    }

    /// 点名启用的官方结构集。
    pub fn structure_sets(&self) -> &BTreeSet<Identifier> {
        &self.structure_sets
    }

    /// 给生成器类型登记别名，`from` 能是任何命名空间。已经指向别的名字、绕成圈时报错。
    pub fn add_generator_alias(&mut self, from: Identifier, to: Identifier) -> Result<(), String> {
        self.generator_aliases.add(from, to).map_err(|e| format!("生成器类型的{e}"))
    }

    /// 给预设登记别名，同 [`Self::add_generator_alias`]。
    pub fn add_preset_alias(&mut self, from: Identifier, to: Identifier) -> Result<(), String> {
        self.preset_aliases.add(from, to).map_err(|e| format!("世界预设的{e}"))
    }

    /// 别名换成登记的名字；没有别名的原样返回。
    pub fn resolve_generator(&self, id: Identifier) -> Identifier {
        self.generator_aliases.resolve(id, |n| self.generators.iter().any(|g| g.0 == n))
    }

    pub fn resolve_preset(&self, id: Identifier) -> Identifier {
        self.preset_aliases.resolve(id, |n| self.every_preset().any(|p| p.id == n))
    }

    /// 全部登记完以后查一遍：每个预设的生成器都登记过。返回全部错误。
    pub fn check(&self) -> Vec<String> {
        let missing = |p: &&WorldPreset| !self.has_generator(p.overworld.generator);
        self.presets.iter().filter(missing).map(|p| format!("世界预设 {} 用的生成器类型 {} 没有登记", p.id, p.overworld.generator)).collect()
    }

    /// 新建世界时能选的预设，第一个是默认的。
    pub fn presets(&self) -> &[WorldPreset] {
        &self.presets
    }

    /// 连不列出的也算上。
    fn every_preset(&self) -> impl Iterator<Item = &WorldPreset> {
        self.presets.iter().chain(&self.hidden)
    }

    /// 按名字或别名找。
    pub fn preset(&self, id: &str) -> Option<&WorldPreset> {
        let id = self.resolve_preset(Identifier::parse(id).ok()?);
        self.every_preset().find(|p| p.id == id)
    }

    /// 名字或别名登记过没有。
    pub fn has_generator(&self, id: Identifier) -> bool {
        let id = self.resolve_generator(id);
        self.generators.iter().any(|g| g.0 == id)
    }

    /// 造地形，名字可以是别名，地形记的是登记的名字。生成器类型没登记、设置不对、缺数据时报错。
    pub fn create(&self, preset: Identifier, stem: LevelStem, ctx: &GeneratorContext) -> Result<Terrain, String> {
        let stem = LevelStem { generator: self.resolve_generator(stem.generator), ..stem };
        let Some((_, f)) = self.generators.iter().find(|g| g.0 == stem.generator) else { return Err(missing(stem.generator)) };
        let g = f(&GeneratorContext { settings: &stem.settings, dimension: &stem.dimension, table: ctx.table.clone(), biome_tags: &self.biome_tags, ..*ctx }, self)?;
        Ok(Terrain::new(self.resolve_preset(preset), stem, g))
    }
}

/// 生成器类型没有登记时的说明。
pub fn missing(id: Identifier) -> String {
    format!("没有这个世界用的生成器类型 {id}（加它的模组没装？）")
}

static GLOBAL: OnceLock<Arc<Registry>> = OnceLock::new();

/// 装上全局的注册表，只能一次。
pub fn install(r: Registry) -> Result<(), String> {
    GLOBAL.set(Arc::new(r)).map_err(|_| "生成器注册表已经装过一次，冻结了".to_string())
}

thread_local! {
    static THREAD: RefCell<Option<Arc<Registry>>> = const { RefCell::new(None) };
}

/// 测试用：本线程的 [`installed`] 改成返回它，None = 恢复。一个进程里有的测试装模组、有的不装。
#[doc(hidden)]
pub fn set_for_thread(r: Option<Arc<Registry>>) {
    THREAD.set(r);
}

/// 全局的注册表；没装过时只有自带的（不记下来，之后还能装）。
pub fn installed() -> Arc<Registry> {
    if let Some(r) = THREAD.with_borrow(Clone::clone) {
        return r;
    }
    GLOBAL.get().cloned().unwrap_or_else(|| Arc::new(Registry::builtin()))
}
