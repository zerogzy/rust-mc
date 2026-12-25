//! 区块生成器的接口和注册表（openspec 变更 vanilla-terrain，design.md D4）。
//!
//! | 这里 | 照的原件（26.3） |
//! |---|---|
//! | [`ChunkGenerator`] | `net.minecraft.world.level.chunk.ChunkGenerator` |
//! | [`DimensionType`] | `net.minecraft.world.level.dimension.DimensionType`（只有高度那几项） |
//! | [`LevelStem`] | `net.minecraft.world.level.dimension.LevelStem` |
//! | [`WorldPreset`] | `net.minecraft.world.level.levelgen.presets.WorldPreset`（只有主世界） |
//! | [`Registry`] | `BuiltInRegistries.CHUNK_GENERATOR`、`Registries.WORLD_PRESET` |
//!
//! 引擎自带三个预设：真实地球、超平坦、原版。模组用 `Registrar::chunk_generator`、`world_preset` 加。

use crate::biome::{Biomes, Tags};
use crate::climate::Climate;
use crate::generated::{Generated, Set};
use crate::lod::Crown;
use crate::terrain_gen::{Ground, Planet, Terrain, biome};
use crate::{Column, Identifier, LevelHeight};
use glam::IVec3;
use levelgen::BiomeKey;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, OnceLock};

/// 生成地形的东西。必须写的只有生成一列和取一片地面，其余有默认实现。
/// 会在好几个后台线程上同时被调用，同一个位置每次都要给一样的结果。
pub trait ChunkGenerator: Send + Sync {
    /// 生成一列（区块坐标），高度必须是维度类型的高度。`open` = 已经挖到附近的区段（按位）。None = 数据还没到，过一会儿再来。
    fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Arc<Column>>;

    /// n×n 个格子的地面，每格 step 宽，取格子中间那一点（远景、地图用）。None = 数据还没到。
    fn grounds(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>>;

    /// 同 [`Self::grounds`]，地图的远处用，可以粗一些。
    fn sketch(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        self.grounds(x0, z0, step, n)
    }

    /// 这片格子（同 [`Self::grounds`]，`ground` 是它的结果）地面上长的东西，顺便把盖着雪、结了冰的地面换掉
    /// （openspec 变更 terrain-features，design.md D7）。None = 没有自己的一套，由远景按真实地球的植被画。
    fn cover(&self, _x0: i32, _z0: i32, _step: i32, _n: usize, _ground: &mut [Ground]) -> Option<Vec<Crown>> {
        None
    }

    /// 先去准备这一片（边长 n 格）要用的数据。
    fn prefetch(&self, _x0: i32, _z0: i32, _n: usize) {}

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

    /// 从 (x0, z0) 起 nx×nz 个点、每点隔 step 格（4 的倍数）的地表群系，先 x 后 z；按气候带的世界没有。
    fn surface_biomes(&self, _x0: i32, _z0: i32, _step: i32, _nx: usize, _nz: usize) -> Option<Vec<BiomeKey>> {
        None
    }

    /// 群系的气温、颜色、标签；按气候带的世界没有。
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        None
    }

    /// 出生区块（26.3 `ChunkGenerator.getOrigin`），新建世界时绕着它找世界出生点。
    /// None = 没有世界出生点，玩家从原点往外找干地（openspec 变更 vanilla-spawn，design.md D1）。
    fn origin(&self) -> Option<(i32, i32)> {
        None
    }

    /// 真实地球专有的数据（经纬度、比例尺、卫星地表）；别的生成器没有。
    fn planet(&self) -> Option<&Planet> {
        None
    }
}

/// 维度类型：世界从哪一层到哪一层。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DimensionType {
    pub id: Identifier,
    pub height: LevelHeight,
    /// 传送门、紫颂果能到的高度（`logical_height`），现在没有用到它的功能。
    pub logical_height: i32,
}

impl DimensionType {
    /// 高度不对时报错（规矩见 [`LevelHeight::new`]）。
    pub fn new(id: Identifier, min_y: i32, height: i32) -> Result<Self, String> {
        let h = LevelHeight::new(min_y, height).map_err(|e| format!("维度类型 {id}：{e}"))?;
        Ok(Self { id, height: h, logical_height: height })
    }

    /// 原版主世界 `minecraft:overworld`：−64 到 319。
    pub fn overworld() -> Self {
        Self::new(vanilla("overworld"), -64, 384).expect("原版主世界的高度")
    }

    /// 真实地球和超平坦：0 到 2047。
    pub fn tall() -> Self {
        Self::new(rmc("tall"), LevelHeight::TALL.min_y(), LevelHeight::TALL.height()).expect("现有世界的高度")
    }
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
}

/// 造生成器时能用的东西。
pub struct GeneratorContext<'a> {
    pub seed: i64,
    pub settings: &'a Value,
    pub dimension: &'a DimensionType,
    /// 原版的官方 jar；本机没有时是 None。
    pub jar: Option<&'a Path>,
    /// 不长自然植被的列（只有真实地球的老存档有）。
    pub bare: &'a [(i32, i32)],
    /// 哪些列以前生成过，里面只放那时候有的模组地物。
    pub generated: &'a Generated,
    /// 模组的地物表；没有模组加地物时是 None。
    pub table: Option<Arc<crate::worldgen::Table>>,
    /// 模组 jar 里的群系标签。[`Registry::create`] 会换成注册表里的。
    pub biome_tags: &'a Tags,
}

/// 造一个生成器。失败时说明原因，世界就打不开。
pub type GeneratorFactory = fn(&GeneratorContext) -> Result<Box<dyn ChunkGenerator>, String>;

fn vanilla(path: &str) -> Identifier {
    Identifier::of("minecraft", path).expect("自带的名字")
}

fn rmc(path: &str) -> Identifier {
    Identifier::of("rmc", path).expect("自带的名字")
}

/// 自带预设的 id。
pub fn earth_id() -> Identifier {
    rmc("earth")
}
pub fn flat_id() -> Identifier {
    vanilla("flat")
}

/// 登记的生成器类型和预设，按登记的先后。
#[derive(Clone)]
pub struct Registry {
    generators: Vec<(Identifier, GeneratorFactory)>,
    presets: Vec<WorldPreset>,
    /// 模组 jar 里的群系标签，原版世界的群系要加上它们。
    pub biome_tags: Tags,
}

impl Registry {
    /// 引擎自带的。
    pub fn builtin() -> Self {
        let tall = DimensionType::tall();
        let preset = |id, name: &str, dimension, generator, settings| WorldPreset { id, name: name.into(), overworld: LevelStem { dimension, generator, settings } };
        Self {
            biome_tags: Tags::new(),
            generators: vec![(earth_id(), crate::terrain_gen::earth_factory), (flat_id(), crate::terrain_gen::flat_factory), (vanilla("noise"), crate::vanilla::factory)],
            presets: vec![
                preset(earth_id(), "真实地球", tall, earth_id(), json!({ "lat": 30.9, "lon": 103.6, "scale": 5.0 })),
                preset(flat_id(), "generator.minecraft.flat", tall, flat_id(), json!({})),
                // 形状照 data/minecraft/worldgen/world_preset/normal.json 的主世界
                preset(
                    vanilla("normal"),
                    "generator.minecraft.normal",
                    DimensionType::overworld(),
                    vanilla("noise"),
                    json!({ "settings": crate::vanilla::SETTINGS, "biome_source": { "type": "minecraft:multi_noise", "preset": "minecraft:overworld" } }),
                ),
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
        if self.presets.iter().any(|q| q.id == p.id) {
            return Err(format!("世界预设 {} 登记了两次", p.id));
        }
        self.presets.push(p);
        Ok(())
    }

    /// 全部登记完以后查一遍：每个预设的生成器都登记过。返回全部错误。
    pub fn check(&self) -> Vec<String> {
        let missing = |p: &&WorldPreset| !self.generators.iter().any(|g| g.0 == p.overworld.generator);
        self.presets.iter().filter(missing).map(|p| format!("世界预设 {} 用的生成器类型 {} 没有登记", p.id, p.overworld.generator)).collect()
    }

    /// 全部预设，第一个是默认的。
    pub fn presets(&self) -> &[WorldPreset] {
        &self.presets
    }

    pub fn preset(&self, id: &str) -> Option<&WorldPreset> {
        self.presets.iter().find(|p| p.id.as_str() == id)
    }

    pub fn has_generator(&self, id: Identifier) -> bool {
        self.generators.iter().any(|g| g.0 == id)
    }

    /// 造地形。生成器类型没登记、设置不对、缺数据时报错。
    pub fn create(&self, preset: Identifier, stem: LevelStem, ctx: &GeneratorContext) -> Result<Terrain, String> {
        let Some((_, f)) = self.generators.iter().find(|g| g.0 == stem.generator) else { return Err(missing(stem.generator)) };
        let g = f(&GeneratorContext { settings: &stem.settings, dimension: &stem.dimension, table: ctx.table.clone(), biome_tags: &self.biome_tags, ..*ctx })?;
        Ok(Terrain::new(preset, stem, g))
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

/// 全局的注册表；没装过时只有自带的（不记下来，之后还能装）。
pub fn installed() -> Arc<Registry> {
    GLOBAL.get().cloned().unwrap_or_else(|| Arc::new(Registry::builtin()))
}
