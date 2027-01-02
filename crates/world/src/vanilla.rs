//! 原版主世界的地形：`levelgen` 的底层取法（没有洞穴、含水层、矿脉）接成 [`ChunkGenerator`]
//! （openspec 变更 vanilla-terrain，design.md D5～D8），上面长原版地表的地物（openspec 变更 terrain-features）。
//!
//! 数据从本机的官方 jar 读，同一个 jar 一个进程里只读一次。

use crate::biome::{Biomes, Tags};
use crate::biome_edits::{BiomeEdits, Edited};
use crate::climate::Climate;
use crate::generated::Generated;
use crate::generator::{ChunkGenerator, GeneratorContext, Registry, Work};
use crate::height::uncell;
use crate::section::Section;
use crate::terrain_gen::{Ground, biome as ie, buried, stones};
use crate::worldgen::{Grounds, Rules, Zone};
use crate::{AIR, BEDROCK, BlockId, Column, DIRT, GRASS, LevelHeight, SAND, STONE, reg};
use glam::IVec3;
use levelgen::feature::{FeatureChunk, FeatureData, PackedChunk, State};
use levelgen::{BedrockFloor, BiomeKey, BlockState, ChunkBiomes, MultiNoiseBiomeSource, Neighborhood, WorldgenData};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

mod cache;
mod decor;
mod far;
mod locate;
mod plants;
mod start_order;
mod structures;
#[cfg(test)]
mod scenario_feature_borders;

use crate::lod::{Crown, TopOverrides, is_leaf};
use cache::Cache;
pub use decor::{SURFACE_FEATURES, Write, write_all};
use decor::Decor;
pub use plants::Plants;

/// 主世界的噪声设置，也是存档里 `settings` 写的名字。
pub const SETTINGS: &str = "minecraft:overworld";

/// 生成记录的名单里，启用的结构集记成这个前缀加结构集的 id（openspec 变更 terrain-structures，design.md D1）。
pub const STRUCTURE_SET: &str = "structure_set:";

/// 换成别的方块的：深板岩归扩展模组（vanilla-terrain design.md D6）；可疑的沙子引擎里没有，沙漠井底留着沙子
/// （terrain-features design.md D4）。
const INSTEAD: [(&str, BlockId); 2] = [("minecraft:deepslate", STONE), ("minecraft:suspicious_sand", SAND)];

/// `levelgen` 的方块名 → 引擎的方块。引擎没有、表里也没写的写一条警告，当作石头。
pub fn block_for(name: &str) -> BlockId {
    let (block, props) = name.split_once('[').map_or((name, ""), |(n, p)| (n, p.trim_end_matches(']')));
    if let Some(&(_, id)) = INSTEAD.iter().find(|(n, _)| *n == block) {
        return id;
    }
    let r = reg();
    let Some(id) = r.default_of(block) else {
        // 结构的方块先用 known_block 筛过，走不到这里
        crate::log::warn(format!("原版地形用到的方块 {name} 引擎里没有，换成石头"));
        return STONE;
    };
    props.split(',').filter_map(|p| p.split_once('=')).fold(id, |id, (k, v)| r.with(id, k, v))
}

/// [`block_for`] 认不认得这种方块（名字不带属性）。
fn known_block(name: &str) -> bool {
    INSTEAD.iter().any(|(n, _)| *n == name) || reg().default_of(name).is_some()
}

/// 引擎的方块 → 地物认的方块状态，[`block_for`] 反过来。原版没有的（模组方块）当成基岩：地物不会顶掉它。
fn feature_state(id: BlockId) -> State {
    if id == AIR {
        return State::AIR;
    }
    let r = reg();
    let b = r.block(id);
    let name = if b.name.contains(':') { b.name.to_owned() } else { format!("minecraft:{}", b.name) };
    let Some(state) = State::by_name(&name) else { return State::by_name("minecraft:bedrock").expect("原版有基岩") };
    // 引擎多出来的属性不管
    b.props.iter().fold(state, |s, p| r.get(id, p.name).and_then(|v| s.try_with(p.name, v)).unwrap_or(s))
}

/// 从 jar 读出来、和种子无关的东西。
struct Data {
    worldgen: WorldgenData,
    biomes: Arc<Biomes>,
    features: Arc<FeatureData>,
}

static LOADED: Mutex<Option<(PathBuf, Arc<Data>)>> = Mutex::new(None);

/// 原版地形从这个 jar 读过的地物数据；没读过是 None。
fn loaded_features(jar: &Path) -> Option<Arc<FeatureData>> {
    let loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    loaded.as_ref().filter(|(p, _)| p == jar).map(|(_, d)| d.features.clone())
}

/// 同一个 jar 只读一次（约 0.5 秒）。模组的群系标签进程里不变，不进键。
fn data(jar: &Path, tags: &Tags) -> Result<Arc<Data>, String> {
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, d)) = &*loaded
        && p == jar
    {
        return Ok(d.clone());
    }
    // 地形和地物的数据各要读将近半秒，同时读
    let (terrain, features) = std::thread::scope(|s| {
        let features = s.spawn(|| FeatureData::open(jar).map_err(|e| e.0));
        let terrain = || -> Result<_, String> {
            let worldgen = WorldgenData::open(jar).map_err(|e| e.0)?;
            let sea = worldgen.noise_settings(SETTINGS).map_err(|e| e.0)?.sea_level;
            let biomes = Arc::new(Biomes::open(jar, &worldgen, sea, tags)?);
            Ok((worldgen, biomes))
        };
        (terrain(), features.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
    });
    let (worldgen, biomes) = terrain?;
    let d = Arc::new(Data { worldgen, biomes, features: Arc::new(features?) });
    *loaded = Some((jar.to_owned(), d.clone()));
    Ok(d)
}

/// 一个区块的地面，细的远景用。
struct Tops {
    ground: [Ground; 256],
}

/// 原版 `NoiseBasedChunkGenerator`，只有主世界的底层取法。
pub struct NoiseBasedChunkGenerator {
    noise: levelgen::ChunkGenerator,
    floor: BedrockFloor,
    height: LevelHeight,
    sea_level: i32,
    /// 下标是 [`BlockState::index`]。
    blocks: Vec<BlockId>,
    biomes: Arc<Biomes>,
    chunk_biomes: Cache<ChunkBiomes>,
    /// 命令改过的群系。生成不看它（openspec 变更 commands-terrain，design.md D1）。
    edited: Edited,
    /// 没装饰过的地形，只有地表上下一段。
    bare: Cache<FeatureChunk>,
    /// 同 `bare`，压过的：散在很多处加载时 `bare` 装不下，挤掉的从这里还原，不重算（openspec 变更 spread-load）。
    /// 装得下时不留。
    packed: Cache<PackedChunk>,
    /// 一共算过几个区块的地形。
    carved: AtomicU64,
    tops: Cache<Tops>,
    /// 装饰完的地面，细的远景用。
    far: Cache<far::Top>,
    /// 天然的蜂巢，生成一列时记下。游戏刻里要问，那时不能现算一列；很小，比别的多留些。
    nests: Cache<Vec<IVec3>>,
    features: Arc<FeatureData>,
    decor: Decor,
    /// 放不放原版的地物。
    decorate: bool,
    /// 以前生成过的列里，哪些那时候没有原版的地物（design.md D3）。
    past: Generated,
    /// 模组的地物；没有时是 None。
    rules: Option<Arc<Rules>>,
    /// 数据包和模组 jar 里的结构；没有启用的结构集时是 None，那时一列怎么算和以前完全一样。
    structures: Option<structures::Structures>,
    seed: u64,
}

/// 只有一两处在加载时各种中间结果留多少个。
const BIOMES: usize = 4096;
const BARE: usize = 2048;
const NESTS: usize = 32768;
/// 再多的人，压过的地形和清单各最多留这么多：一百个人散开时比以前多占约 250 MB。
const MOST: usize = 24576;

/// 同时在几处加载，一处要留多少。正在铺的那一圈，周围还没铺完的中间结果都还要用；留不下就会反复重算
/// （openspec 变更 spread-load）。
#[derive(Clone, Copy)]
pub(super) struct Need {
    places: usize,
    /// 生成到几列远。
    radius: usize,
}

impl Need {
    /// 一处大约要留的个数：半径 12 列时 324 个（量出来 256 个略有重算，320 个没有）。
    const RING: usize = 27;

    /// `base` = 只有一两处时留的，`times` = 一处要几份，`most` = 再多也只留这么多。
    pub fn keep(self, base: usize, times: usize, most: usize) -> usize {
        (self.places * self.radius * Self::RING * times).clamp(base, most.max(base))
    }
}

/// 这些区块和各自周围一圈，不重复。
fn around(chunks: impl IntoIterator<Item = (i32, i32)>) -> Vec<(i32, i32)> {
    let mut all: Vec<(i32, i32)> = chunks.into_iter().flat_map(|(x, z)| (0..9).map(move |i| (x + i % 3 - 1, z + i / 3 - 1))).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// 这些区段（按位）放开：各自一份，不再算没动过的地底。
fn open_sections(col: &mut Column, which: u128) {
    for (_, s) in col.sections.iter_mut().enumerate().filter(|(i, _)| which >> i & 1 != 0) {
        if buried(s)
            && let Some(s) = s
        {
            *s = Arc::new((**s).clone().open());
        }
    }
}

/// 设置要是主世界的噪声设置，维度类型的高度要和它一样。
pub(crate) fn factory(c: &GeneratorContext, r: &Registry) -> Result<Box<dyn ChunkGenerator>, String> {
    // 没写的当主世界的；写了别的（包括直接写在里面的）不能悄悄换成主世界的
    let named = |v: &serde_json::Value, want| v.as_str().and_then(|s| crate::Identifier::parse(s).ok()).is_some_and(|id| id.as_str() == want);
    if let Some(s) = c.settings.get("settings").filter(|s| !named(s, SETTINGS)) {
        return Err(format!("现在只有主世界的地形设置 {SETTINGS}，没有 {s}"));
    }
    if let Some(s) = c.settings.get("biome_source").filter(|s| !named(&s["type"], "minecraft:multi_noise") || !named(&s["preset"], "minecraft:overworld")) {
        return Err(format!("现在只有主世界的生物群系来源，没有 {s}"));
    }
    let jar = c.jar.ok_or("没找到原版 26.3 的官方 jar，原版地形的数据要从那里读")?;
    let mut g = NoiseBasedChunkGenerator::new(jar, c.seed, c.dimension.height, c.biome_tags)?;
    g.decorate = c.settings["features"].as_bool().unwrap_or(true);
    g.past = c.generated.clone();
    g.rules = c.table.clone().and_then(|t| Rules::by_biome(t, c.generated, &g.biomes, g.height)).map(Arc::new);
    g.structures = structures::load(jar, c.packs, r.structure_sets()).map(structures::Structures::new);
    Ok(Box::new(g))
}

impl NoiseBasedChunkGenerator {
    pub fn new(jar: &Path, seed: i64, height: LevelHeight, tags: &Tags) -> Result<Self, String> {
        let data = data(jar, tags)?;
        let settings = data.worldgen.noise_settings(SETTINGS).and_then(|s| s.without_caves()).map_err(|e| e.0)?;
        if (settings.min_y, settings.height) != (height.min_y(), height.height()) {
            return Err(format!("地形设置的高度是 {} 起 {} 格，维度类型的是 {} 起 {} 格，对不上", settings.min_y, settings.height, height.min_y(), height.height()));
        }
        let sea_level = settings.sea_level;
        let noise = levelgen::ChunkGenerator::new(&data.worldgen, settings, MultiNoiseBiomeSource::overworld(), seed).map_err(|e| e.0)?;
        // 生成器建好以后，它会给的方块名全部登记过了
        let all = BlockState::all();
        if let Some(b) = all.iter().find(|b| State::from_levelgen(**b).is_none()) {
            return Err(format!("原版 26.3 没有地形用到的方块 {}", b.name()));
        }
        let blocks = all.iter().map(|b| block_for(b.name())).collect();
        let floor = BedrockFloor::new(noise.state(), height.min_y());
        Ok(Self {
            noise,
            floor,
            height,
            sea_level,
            blocks,
            biomes: data.biomes.clone(),
            chunk_biomes: Cache::new(BIOMES),
            edited: Edited::default(),
            bare: Cache::new(BARE),
            packed: Cache::new(0),
            carved: Default::default(),
            // 细的两级远景盖住约 14000 个区块；小了，人一动就反复重算
            tops: Cache::new(16384),
            far: Cache::new(16384),
            nests: Cache::new(NESTS),
            features: data.features.clone(),
            decor: Decor::new(&data)?,
            decorate: true,
            past: Generated::default(),
            rules: None,
            structures: None,
            seed: seed as u64,
        })
    }

    fn chunk_biomes(&self, cx: i32, cz: i32) -> Arc<ChunkBiomes> {
        self.chunk_biomes.get(cx, cz, || self.noise.chunk_biomes(cx, cz))
    }

    fn band(&self, cx: i32, cz: i32) -> levelgen::Chunk {
        let around: [Arc<ChunkBiomes>; 9] = std::array::from_fn(|i| self.chunk_biomes(cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1));
        self.noise.generate_band_with(cx, cz, &Neighborhood(std::array::from_fn(|i| &*around[i])))
    }

    /// 同 [`Self::band`]，地形照结构改过。
    fn band_bearded(&self, cx: i32, cz: i32, beard: &structure::Beardifier) -> levelgen::Chunk {
        let around: [Arc<ChunkBiomes>; 9] = std::array::from_fn(|i| self.chunk_biomes(cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1));
        self.noise.generate_band_bearded(cx, cz, &Neighborhood(std::array::from_fn(|i| &*around[i])), beard)
    }

    /// 没装饰过的地形，留着给自己和周围的列共用。
    fn bare(&self, cx: i32, cz: i32) -> Arc<FeatureChunk> {
        self.bare.peek(cx, cz).unwrap_or_else(|| self.bare_many(&[(cx, cz)]).remove(0))
    }

    /// 几个区块没装饰过的地形，次序同 `at`。还没算的，先把它们要的群系备好，再去占地形的位置
    /// （[`Cache::get`] 说的：不占着一个位置去等别的）。
    fn bare_many(&self, at: &[(i32, i32)]) -> Vec<Arc<FeatureChunk>> {
        let missing = at.iter().copied().filter(|&(x, z)| self.bare.peek(x, z).is_none() && self.packed.peek(x, z).is_none());
        let biomes = around(missing);
        let _ready = self.chunk_biomes.get_many(&biomes, |x, z| self.noise.chunk_biomes(x, z));
        self.bare.get_many(at, |x, z| {
            if !self.packed.on() {
                return self.carve(x, z);
            }
            let mut fresh = None;
            let packed = self.packed.get(x, z, || fresh.insert(self.carve(x, z)).pack());
            fresh.unwrap_or_else(|| packed.unpack())
        })
    }

    /// 算一个区块没装饰过的地形。
    fn carve(&self, x: i32, z: i32) -> FeatureChunk {
        self.carved.fetch_add(1, Ordering::Relaxed);
        let band = self.band(x, z);
        FeatureChunk::from_band(&self.features, &band, self.height.min_y(), self.height.height()).expect("建生成器时查过每种方块都有")
    }

    /// 几个区块的群系，次序同 `at`。
    fn chunk_biomes_many(&self, at: &[(i32, i32)]) -> Vec<Arc<ChunkBiomes>> {
        self.chunk_biomes.get_many(at, |x, z| self.noise.chunk_biomes(x, z))
    }

    /// 没装饰过的地形里的一格，世界坐标。
    fn bare_block(&self, chunk: &FeatureChunk, x: i32, y: i32, z: i32) -> BlockId {
        if y <= self.height.min_y() || y < chunk.band()[0] && self.floor.is_bedrock(x, y, z) {
            return BEDROCK;
        }
        if self.height.contains(y) { self.decor.block(chunk.get(x, y, z)) } else { AIR }
    }

    /// 这一列有没有原版的地物：没生成过的有，生成过的看那时候的名单。
    fn grown(&self, cx: i32, cz: i32) -> bool {
        self.decorate && self.past.set_of((cx, cz)).is_none_or(|s| s.iter().any(|n| n == SURFACE_FEATURES))
    }

    fn block(&self, b: BlockState) -> BlockId {
        self.blocks[b.index()]
    }

    fn ground(&self, top: i32, id: BlockId) -> Ground {
        let water = if top < self.sea_level - 1 { self.sea_level - 1 } else { self.height.min_y() - 1 };
        Ground { top, id, fill: if id == GRASS { DIRT } else { id }, water, cover: 0, sea: false }
    }

    /// 放地物之前的一列。
    fn build(&self, cx: i32, cz: i32) -> Column {
        self.build_from(&self.bare(cx, cz), cx, cz)
    }

    /// 把一个区块的地形（没结构的或有结构的）铺成一列。
    fn build_from(&self, bare: &FeatureChunk, cx: i32, cz: i32) -> Column {
        let [low, rows] = bare.band();
        let high = low + rows;
        let mut col = Column::with_height(self.height);
        col.biomes = Some(self.chunk_biomes(cx, cz));
        for i in 0..self.height.sections() {
            let y0 = self.height.section_y(i) * 16;
            if y0 >= high {
                break;
            }
            let solid = |s: Section| Some(Arc::new(s));
            col.sections[i] = if y0 + 16 <= low {
                // 段以下全是石头；最底下几格是基岩，每一列不一样，不能共用
                if i > 0 { Some(stones()) } else { solid(Section::from_fn(|k| self.under(cx, cz, k, y0)).buried()) }
            } else {
                let s = Section::from_fn(|k| {
                    let y = y0 + (k >> 8) as i32;
                    if y < low { self.under(cx, cz, k, y0) } else { self.decor.block(bare.get((k & 15) as i32, y, (k >> 4 & 15) as i32)) }
                });
                if s.uniform() == Some(AIR) { None } else { solid(s) }
            };
        }
        col
    }

    /// 段以下的一格，`k` 是区段内的下标，`y0` 是区段最低一层。
    fn under(&self, cx: i32, cz: i32, k: usize, y0: i32) -> BlockId {
        let (x, y, z) = (cx * 16 + (k & 15) as i32, y0 + (k >> 8) as i32, cz * 16 + (k >> 4 & 15) as i32);
        if self.floor.is_bedrock(x, y, z) { BEDROCK } else { STONE }
    }

    /// 真正生成的一列的地面：最高的实心方块（水不算，冰算）。
    fn tops_of(&self, col: &Column) -> Tops {
        let high = col.sections.iter().rposition(|s| s.is_some()).map_or(self.height.min_y(), |i| self.height.section_y(i) * 16 + 15);
        let at = |i: usize| {
            let (x, z) = (i & 15, i >> 4);
            // 不用 Column::top：它不认冰和细雪
            let mut y = high;
            while y >= self.height.min_y() && matches!(col.get(x, y, z), id if id == AIR || reg().state(id).fluid != 0) {
                y -= 1;
            }
            self.ground(y, col.get(x, y, z))
        };
        Tops { ground: std::array::from_fn(at) }
    }

    fn tops(&self, cx: i32, cz: i32) -> Arc<Tops> {
        self.tops.get(cx, cz, || match self.layer(cx, cz, 0) {
            Some(s) => self.tops_of(&self.build_from(&s.terrain(self, cx, cz), cx, cz)),
            None => self.tops_of(&self.build(cx, cz)),
        })
    }

    /// 细的远景画这一列时用不用有结构的一层：周围 `r` 个区块以内碰得到结构，而且这一列以前没生成过
    /// （生成过的列里的结构在它的改动里，远景照改动画；design.md D6）。
    fn layer(&self, cx: i32, cz: i32, r: i32) -> Option<&structures::Structures> {
        self.structures.as_ref().filter(|s| self.past.set_of((cx, cz)).is_none() && s.near(self, cx, cz, r))
    }

    /// 放模组的矿，跑模组的自定义地物。做法和真实地球的 `Planet::features` 一样，只是按群系挑、高度不换算、没有引擎自带的矿。
    /// 返回自定义地物要写的方块；落在没露出来的地底的记在 `Column::mods` 里，挖到时再放。
    fn mod_features(&self, rules: &Arc<Rules>, col: &mut Column, c: (i32, i32), open: u128) -> Vec<Write> {
        let r = rules.reach();
        let plots: Vec<Arc<Tops>> = (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| (dx, dz))).map(|(dx, dz)| self.tops(c.0 + dx, c.1 + dz)).collect();
        let near = |i: usize| ((i as i32 % 3 - 1), (i as i32 / 3 - 1));
        let tops: [i16; 9] = std::array::from_fn(|i| {
            let (dx, dz) = near(i);
            plots[((dz + r) * (2 * r + 1) + dx + r) as usize].ground.iter().map(|g| g.top).min().unwrap() as i16
        });
        col.tops = Some(tops);
        let chunks: Vec<Arc<FeatureChunk>> = (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| (dx, dz))).map(|(dx, dz)| self.bare(c.0 + dx, c.1 + dz)).collect();
        let block = |i: usize, p: IVec3| self.bare_block(&chunks[i], p.x, p.y, p.z);
        let ground = Grounds { height: col.height, at: c, r, cols: plots.iter().map(|p| &p.ground).collect(), blocks: Some(&block) };
        let zones = std::array::from_fn(|i| {
            let (dx, dz) = near(i);
            Zone::Biome(self.surface_biome((c.0 + dx) * 16 + 8, (c.1 + dz) * 16 + 8))
        });
        let mut mods = rules.column(c, zones);
        let bare = col.sections.iter().enumerate().fold(0, |m, (i, s)| m | ((s.is_some() && !buried(s)) as u128) << i);
        open_sections(col, open);
        mods.ores(col, c, self.seed, bare | open, Some(&ground));
        let (late, now): (Vec<_>, Vec<_>) =
            mods.customs(&tops, c, self.seed, &ground).into_iter().partition(|w| col.height.index(uncell(w.1).1 >> 4).is_some_and(|i| buried(&col.sections[i])));
        mods.keep(late.into_iter().map(|(_, k, id)| (k, id)).collect());
        col.mods = Some(Arc::new(mods));
        now.into_iter().map(|(step, cell, block)| Write { step, cell, block, always: true }).collect()
    }

    /// 放完地物的一列。
    fn decorated(&self, cx: i32, cz: i32, open: u128) -> Column {
        self.decorated_on(cx, cz, open, None)
    }

    /// 放完地物的一列，`on` 给了就是有结构的那一层（模组的地物看的仍是没结构的地形）。
    fn decorated_on(&self, cx: i32, cz: i32, open: u128, on: Option<&structures::Structures>) -> Column {
        let mut col = match on {
            Some(s) => self.build_from(&s.terrain(self, cx, cz), cx, cz),
            None => self.build(cx, cz),
        };
        // 顺手留下地面；只在 `col` 正是 [`Self::tops`] 要的那一层时留
        if self.layer(cx, cz, 0).is_some() == on.is_some_and(|s| s.near(self, cx, cz, 0)) {
            self.tops.get(cx, cz, || self.tops_of(&col));
        }
        let mods = self.rules.as_ref().map(|r| self.mod_features(r, &mut col, (cx, cz), open));
        // 同一步骤里原版的在前
        let grown = |x: i32, z: i32| self.grown(x, z);
        let mut writes = match on {
            // 不要地物的世界，结构里的地物照放
            Some(s) if !self.decorate => s.writes(self, (cx, cz), |_, _| true),
            _ if !self.grown(cx, cz) => Vec::new(),
            Some(s) => s.writes(self, (cx, cz), grown),
            None => self.decor.writes(self, (cx, cz), grown),
        };
        writes.extend(mods.into_iter().flatten());
        write_all(&mut col, &mut writes);
        col
    }

    /// 刚生成的一列里的蜂巢，世界坐标。
    fn nests_in(&self, col: &Column, cx: i32, cz: i32) -> Vec<IVec3> {
        let hive = |id: BlockId| id != AIR && reg().block(id).name == "bee_nest";
        let mut out = Vec::new();
        for (i, s) in col.sections.iter().enumerate() {
            let Some(s) = s.as_ref().filter(|s| s.palette().iter().any(|&id| hive(id))) else { continue };
            let y0 = self.height.section_y(i) * 16;
            out.extend((0..4096usize).filter(|&k| hive(s[k])).map(|k| IVec3::new(cx * 16 + (k & 15) as i32, y0 + (k >> 8) as i32, cz * 16 + (k >> 4 & 15) as i32)));
        }
        out
    }

    /// 地面上的群系，种子算出来的（生成用）。不能用固定的高度问：高山底下是洞穴的群系。
    fn surface_biome(&self, x: i32, z: i32) -> BiomeKey {
        self.noise.surface_biomes(x & !3, z & !3, 4, 1, 1)[0]
    }

    /// 命令把 (x, z) 地面上的群系改成了什么；没改过是 None。地面在水下的看水面。
    fn edited_surface(&self, x: i32, z: i32) -> Option<BiomeKey> {
        let c = (x >> 4, z >> 4);
        let edited = self.edited.get(c)?;
        let ground = self.tops(c.0, c.1).ground[((z & 15) << 4 | x & 15) as usize];
        let q = [x >> 2, ground.top.max(ground.water) >> 2, z >> 2];
        let now = edited.get(q[0], q[1], q[2]);
        // 只改了地下的，地面照旧（地面上那一格算出来的可能是洞穴的群系，不能直接拿来用）
        (now != self.chunk_biomes(c.0, c.1).get(q[0], q[1], q[2])).then_some(now)
    }

    /// 地面上现在的群系。
    fn surface_now(&self, x: i32, z: i32) -> BiomeKey {
        self.edited_surface(x, z).unwrap_or_else(|| self.surface_biome(x, z))
    }

    /// 这个区块现在的群系，每个四分之一格一个。
    fn biomes_now(&self, cx: i32, cz: i32) -> Arc<ChunkBiomes> {
        self.edited.get((cx, cz)).unwrap_or_else(|| self.chunk_biomes(cx, cz))
    }

    /// 直接用的底层生成器（测试和跑分用）。
    pub fn noise(&self) -> &levelgen::ChunkGenerator {
        &self.noise
    }
}

impl ChunkGenerator for NoiseBasedChunkGenerator {
    fn crowd(&self, places: usize, radius: i32) {
        let need = Need { places, radius: radius.max(1) as usize };
        // `bare` 自己装得下就不用再留一份压过的（一个约 5 KB）
        self.packed.set_keep(if need.keep(0, 1, usize::MAX) <= BARE { 0 } else { need.keep(0, 1, MOST) });
        // 加载着的列自己也拿着群系，这里多半不另占内存
        self.chunk_biomes.set_keep(need.keep(BIOMES, 2, 2 * MOST));
        self.decor.crowd(need);
        // 加载着的列都要留：半径 12 时约 600 列；没有蜂巢的几乎不占
        self.nests.set_keep(need.keep(NESTS, 2, 4 * MOST));
    }

    fn work(&self) -> Vec<Work> {
        let mut all = vec![
            Work { made: self.carved.load(Ordering::Relaxed), ..self.packed.work("terrain", PackedChunk::bytes) },
            self.chunk_biomes.work("biomes", |b| b.cells().len() * 2),
            self.bare.work("bare", |b| b.bytes()),
            self.decor.work(),
            self.tops.work("tops", |_| size_of::<Tops>()),
            self.nests.work("nests", |n| n.len() * size_of::<IVec3>()),
        ];
        all.extend(self.structures.iter().flat_map(|s| s.work()));
        all
    }

    fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Arc<Column>> {
        profile::zone!("vanilla_column");
        let col = self.decorated(cx, cz, open);
        self.nests.get(cx, cz, || self.nests_in(&col, cx, cz));
        Some(Arc::new(col))
    }

    fn unearth(&self, col: &mut Column, cx: i32, cz: i32, which: u128) -> u128 {
        let which = col.sections.iter().enumerate().fold(0, |m, (i, s)| m | (which >> i & 1 & buried(s) as u128) << i);
        if let Some(m) = col.mods.clone() {
            open_sections(col, which);
            m.ores(col, (cx, cz), self.seed, which, None);
            m.unbury(col, which);
        }
        which
    }

    fn feature_set(&self) -> crate::generated::Set {
        let mut set = self.rules.as_ref().map(|r| r.set()).unwrap_or_default();
        if self.decorate {
            set.push(SURFACE_FEATURES.into());
        }
        // 启用的结构集也记着：以后要知道一列生成的时候有没有某个结构集（design.md D1）
        set.extend(self.structure_sets().iter().map(|s| format!("{STRUCTURE_SET}{s}")));
        set.sort();
        set
    }

    fn structures(&self, cx: i32, cz: i32) -> Option<crate::generator::Baked> {
        self.structures.as_ref()?.baked(self, cx, cz)
    }

    fn spawn_boxes(&self, cx: i32, cz: i32) -> Vec<crate::biome::SpawnBox> {
        self.structures.as_ref().map(|s| s.spawn_boxes(self, cx, cz)).unwrap_or_default()
    }

    fn structure_sets(&self) -> crate::generated::Set {
        self.structures.as_ref().map(|s| s.sets().to_vec()).unwrap_or_default()
    }

    fn structure_starts(&self, cx: i32, cz: i32) -> Vec<Arc<structure::StructureStart>> {
        self.structures.as_ref().map(|s| s.starts_at(self, cx, cz)).unwrap_or_default()
    }

    fn structure_ids(&self, cx: i32, cz: i32) -> Vec<Arc<str>> {
        self.structures.as_ref().map(|s| s.ids_at(self, cx, cz)).unwrap_or_default()
    }

    fn structure_data(&self) -> Option<&structure::StructureData> {
        self.structures.as_ref().map(|s| s.data())
    }

    fn structure_skipped(&self) -> Vec<(String, u64)> {
        self.structures.as_ref().map(|s| s.skipped()).unwrap_or_default()
    }

    fn locate_biome(&self, wanted: &dyn Fn(BiomeKey) -> bool, [x, y, z]: [i32; 3]) -> Option<(BiomeKey, [i32; 3])> {
        // `LocateCommand` 的 MAX_BIOME_SEARCH_RADIUS、BIOME_SAMPLE_RESOLUTION_HORIZONTAL、_VERTICAL
        const RADIUS: i32 = 6400;
        const STEP: i32 = 32;
        const STEP_Y: i32 = 64;
        let wanted: Vec<BiomeKey> = self.noise.possible_biomes().into_iter().filter(|b| wanted(*b)).collect();
        if wanted.is_empty() {
            return None;
        }
        let ys = locate::out_from_origin(y, self.height.min_y() + 1, self.height.end(), STEP_Y);
        let columns: Vec<(i32, i32)> = locate::spiral(RADIUS / STEP).into_iter().map(|(dx, dz)| (x + dx * STEP, z + dz * STEP)).collect();
        locate::closest(&columns, &ys, &wanted, |x, y, z| self.noise.noise_biome(x >> 2, y >> 2, z >> 2))
    }

    fn locate_unclaimed_structure(&self, wanted: &[&str], [x, y, z]: [i32; 3], radius: i32, claim: &dyn Fn(&str, (i32, i32)) -> bool) -> Option<crate::generator::FoundStructure> {
        self.structures.as_ref()?.locate(self, wanted, structure::BlockPos::new(x, y, z), radius, claim)
    }

    fn structure_at(&self, wanted: &[&str], [x, y, z]: [i32; 3]) -> Option<(String, (i32, i32))> {
        self.structures.as_ref()?.at(self, wanted, structure::BlockPos::new(x, y, z))
    }

    fn place_structure(&self, id: &str, [x, y, z]: [i32; 3]) -> Option<crate::generator::Placed> {
        self.structures.as_ref()?.place_structure(self, id, structure::BlockPos::new(x, y, z))
    }

    fn place_jigsaw(&self, pool: &str, target: &str, max_depth: i32, [x, y, z]: [i32; 3]) -> Option<crate::generator::Placed> {
        self.structures.as_ref()?.place_jigsaw(self, pool, target, max_depth, structure::BlockPos::new(x, y, z))
    }

    fn template_size(&self, id: &str) -> Option<[i32; 3]> {
        let (x, y, z) = structure::template_size(self.structures.as_ref()?.data(), id, structure::Rotation::None)?;
        Some([x, y, z])
    }

    fn place_template(&self, id: &str, [x, y, z]: [i32; 3], mirror: u8, rotation: u8, integrity: f32, seed: i64) -> Option<crate::generator::Placed> {
        self.structures.as_ref()?.place_template(self, id, structure::BlockPos::new(x, y, z), mirror, rotation, integrity, seed)
    }

    fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        if !self.grown(cx, cz) {
            return Vec::new();
        }
        self.nests.get(cx, cz, || self.nests_in(&self.decorated(cx, cz, 0), cx, cz)).to_vec()
    }

    /// 一格不到 4 格宽时取真正生成的列；再宽的只问格点上的密度（design.md D8）。
    fn grounds(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        profile::zone!("vanilla_grounds");
        let at = |i: usize| (x0 + (i % n) as i32 * step + step / 2, z0 + (i / n) as i32 * step + step / 2);
        if step < 4 {
            let mut last: Option<((i32, i32), Arc<Tops>)> = None;
            return Some((0..n * n).map(|i| {
                let (x, z) = at(i);
                let c = (x >> 4, z >> 4);
                if last.as_ref().is_none_or(|l| l.0 != c) {
                    last = Some((c, self.tops(c.0, c.1)));
                }
                last.as_ref().unwrap().1.ground[((z & 15) << 4 | x & 15) as usize]
            }).collect());
        }
        // 每一格的中间，往下取到密度的插值格点上
        let (x, z) = at(0);
        Some(self.noise.surface_points(x & !3, z & !3, step, n).iter().map(|p| self.ground(p.top, self.block(p.block))).collect())
    }

    fn cover(&self, x0: i32, z0: i32, step: i32, n: usize, ground: &mut [Ground], overrides: &TopOverrides) -> Option<Vec<Crown>> {
        if !self.decorate {
            return None;
        }
        let mut crowns = self.cover_of(x0, z0, step, n, ground);
        // 玩家改过、现在最高的不是树叶：原来的树没了
        if !overrides.is_empty() {
            for (k, c) in crowns.iter_mut().enumerate() {
                let at = (x0 + (k % n) as i32 * step + step / 2, z0 + (k / n) as i32 * step + step / 2);
                if overrides.get(&at).is_some_and(|o| !is_leaf(o.1)) {
                    *c = Crown::NONE;
                }
            }
        }
        Some(crowns)
    }

    fn climate(&self, cx: i32, cz: i32) -> Climate {
        let (x, z) = (cx * 16 + 8, cz * 16 + 8);
        self.biomes.climate(self.surface_now(x, z), x, z)
    }

    /// 照群系标签和名字对到沉浸工程要的那几种。
    fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        let b = self.surface_now(x, z);
        let of = |names: &[&str], bit| if names.iter().any(|n| self.biomes.is(b, n)) { bit } else { 0 };
        Some(of(&["#is_ocean"], ie::OCEAN)
            | of(&["#is_river"], ie::RIVER)
            | of(&["swamp", "mangrove_swamp"], ie::SWAMP)
            | of(&["#is_beach"], ie::BEACH)
            | of(&["#is_mountain"], ie::MOUNTAIN)
            | of(&["#is_badlands"], ie::BADLANDS)
            | of(&["#is_taiga"], ie::TAIGA)
            | of(&["desert", "plains", "sunflower_plains", "snowy_plains", "#is_badlands", "#is_savanna"], ie::CLAY_PAN)
            | of(&["warm_ocean", "lukewarm_ocean", "deep_lukewarm_ocean"], ie::WARM_OCEAN))
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> Option<BiomeKey> {
        Some(self.noise.biome_with(x, y, z, |cx, cz| self.biomes_now(cx, cz)))
    }

    /// 没算过的区块只算这一层用得到的那两段，算出来的也不留。
    fn biome_layer(&self, x0: i32, y: i32, z0: i32, step: i32, n: i32) -> Option<Vec<BiomeKey>> {
        profile::zone!("vanilla_biome_layer");
        let mut seen: HashMap<(i32, i32), Arc<ChunkBiomes>> = HashMap::new();
        let known = |c: (i32, i32)| self.edited.get(c).or_else(|| self.chunk_biomes.peek(c.0, c.1));
        let mut chunk = |cx, cz| seen.entry((cx, cz)).or_insert_with(|| known((cx, cz)).unwrap_or_else(|| Arc::new(self.noise.chunk_biomes_at(cx, cz, y)))).clone();
        Some((0..n * n).map(|i| self.noise.biome_with(x0 + i % n * step, y, z0 + i / n * step, &mut chunk)).collect())
    }

    fn noise_biome(&self, qx: i32, qy: i32, qz: i32) -> Option<BiomeKey> {
        Some(self.biomes_now(qx >> 2, qz >> 2).get(qx, qy, qz))
    }

    fn surface_biomes(&self, x0: i32, z0: i32, step: i32, nx: usize, nz: usize) -> Option<Vec<BiomeKey>> {
        let (x0, z0) = (x0 & !3, z0 & !3);
        let mut out = self.noise.surface_biomes(x0, z0, step, nx, nz);
        for (cx, cz) in self.edited.chunks() {
            // 落在这个区块里的点
            let points = |origin: i32, c: i32, n: usize| {
                let first = |edge: i32| (edge - origin + step - 1).div_euclid(step).clamp(0, n as i32);
                first(c * 16)..first(c * 16 + 16)
            };
            for j in points(z0, cz, nz) {
                for i in points(x0, cx, nx) {
                    if let Some(b) = self.edited_surface(x0 + i * step, z0 + j * step) {
                        out[j as usize * nx + i as usize] = b;
                    }
                }
            }
        }
        Some(out)
    }

    fn has_feature(&self, id: &str) -> bool {
        self.features.feature_names().iter().any(|n| n == id)
    }

    fn place_feature(&self, id: &str, pos: [i32; 3], seed: i64, block: &dyn Fn(i32, i32, i32) -> BlockId) -> (bool, Vec<([i32; 3], BlockId)>) {
        let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
        // 放大以后最多往外查一格，取最近的
        let biome = |qx: i32, qy: i32, qz: i32| {
            let (qx, qz) = (qx.clamp(cx * 4 - 4, cx * 4 + 7), qz.clamp(cz * 4 - 4, cz * 4 + 7));
            self.biomes_now(qx >> 2, qz >> 2).get(qx, qy, qz)
        };
        let around = plants::Around { seed: self.seed as i64, sea_level: self.sea_level, height: self.height, biome: &biome, block, to_block: &|s| self.decor.block(s) };
        plants::place(&self.features, id, pos, seed, &around)
    }

    fn fill_biomes(&self, lo: [i32; 3], hi: [i32; 3], to: &str, filter: &dyn Fn(BiomeKey) -> bool) -> usize {
        let to = BiomeKey::of(to);
        let (q0, q1) = (lo.map(|v| v >> 2), hi.map(|v| v >> 2));
        let (mut count, mut chunks) = (0, Vec::new());
        for cz in q0[2] >> 2..=q1[2] >> 2 {
            for cx in q0[0] >> 2..=q1[0] >> 2 {
                let mut b = ChunkBiomes::clone(&self.biomes_now(cx, cz));
                let changed = b.replace(q0, q1, |now| if filter(now) { to } else { now });
                if changed > 0 {
                    count += changed;
                    chunks.push(((cx, cz), b));
                }
            }
        }
        self.edited.put(chunks, true);
        count
    }

    fn load_biomes(&self, saved: &BiomeEdits) {
        let mut chunks = Vec::new();
        for ((cx, cz), names) in saved.chunks() {
            let mut b = ChunkBiomes::clone(&self.chunk_biomes(cx, cz));
            let names: Vec<&str> = names.collect();
            if names.len() != b.cells().len() {
                crate::log::warn(format!("改过的群系：区块 ({cx}, {cz}) 有 {} 格，应该是 {} 格，不用它", names.len(), b.cells().len()));
                continue;
            }
            // 没有的群系（换了数据）那一格照种子算
            for (cell, name) in b.cells_mut().iter_mut().zip(names).filter(|(_, n)| self.biomes.knows(n)) {
                *cell = BiomeKey::of(name);
            }
            chunks.push(((cx, cz), b));
        }
        self.edited.put(chunks, false);
    }

    fn edited_biomes(&self) -> Option<&Edited> {
        Some(&self.edited)
    }

    fn origin(&self) -> Option<(i32, i32)> {
        Some(self.noise.origin())
    }

    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        Some(&self.biomes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{DimensionType, Registry};
    use crate::terrain_gen::Terrain;

    /// 不放地物：这里的测试说的是地形本身。
    fn terrain(seed: i64) -> Terrain {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let r = Registry::builtin();
        let mut p = r.preset("minecraft:normal").unwrap().clone();
        p.overworld.settings["features"] = false.into();
        r.create(p.id, p.overworld.clone(), &GeneratorContext { seed, settings: &p.overworld.settings, dimension: &DimensionType::overworld(), jar: Some(&jar), bare: &[], generated: &Default::default(), table: None, biome_tags: &Tags::new(), packs: &[] }).unwrap()
    }

    /// 细远景的地面就是真正生成的列的地面；粗远景的高度差平均不超过 2 格。
    #[test]
    fn jar_grounds_match_columns() {
        let t = terrain(12345);
        let fine = t.grounds(-32, 48, 2, 16).unwrap();
        for (i, g) in fine.iter().enumerate() {
            let (x, z) = (-32 + (i % 16) as i32 * 2 + 1, 48 + (i / 16) as i32 * 2 + 1);
            let col = t.column(x >> 4, z >> 4, 0).unwrap();
            assert_eq!(g.id, col.get((x & 15) as usize, g.top, (z & 15) as usize), "({x}, {z})");
        }
        let (mut off, mut n) = (0, 0);
        for (x0, z0) in [(0, 0), (4096, 0), (0, 4096), (-4096, -4096)] {
            let (fine, coarse) = (t.grounds(x0, z0, 1, 64).unwrap(), t.grounds(x0, z0, 4, 16).unwrap());
            for (i, c) in coarse.iter().enumerate() {
                let f = fine[(i / 16 * 4 + 2) * 64 + i % 16 * 4 + 2];
                off += (c.top - f.top).abs();
                n += 1;
            }
        }
        assert!(off <= 2 * n, "{n} 点共差 {off} 格");
    }

    // spread-loading / 留多少跟着人散在几处 / 装得下时不多留、留到上限为止
    #[test]
    fn jar_kept_results_follow_the_crowd() {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let g = NoiseBasedChunkGenerator::new(&jar, 12345, DimensionType::overworld().height, &Tags::new()).unwrap();
        g.crowd(1, 12);
        g.column(0, 0, 0).unwrap();
        assert_eq!((g.packed.on(), g.packed.work("", |_| 0).held), (false, 0), "一处装得下，不另留压过的");
        g.crowd(100, 12);
        g.column(50, 0, 0).unwrap();
        assert!(g.packed.on() && g.packed.work("", |_| 0).held > 0, "一百处要留");
        g.crowd(1, 12);
        assert_eq!((g.packed.on(), g.packed.work("", |_| 0).held), (false, 0), "缩回去要放掉");
        let all = Need { places: 1000, radius: 12 };
        assert_eq!([all.keep(0, 1, MOST), all.keep(BIOMES, 2, 2 * MOST)], [24576, 49152]);
        assert_eq!(Need { places: 1, radius: 12 }.keep(BIOMES, 2, 2 * MOST), BIOMES);
    }

    /// 放开的区段不再算没动过的地底（不然光照和网格会跳过它），方块不变，没点名的不动。
    #[test]
    fn jar_nests_are_kept_with_the_column() {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let g = NoiseBasedChunkGenerator::new(&jar, 12345, DimensionType::overworld().height, &Tags::new()).unwrap();
        g.column(3, -7, 0).unwrap();
        // 游戏刻里问的时候别的缓存可能早就挤掉了，这里要是现算就会卡住画面
        g.nests.get(3, -7, || panic!("生成过的一列，蜂巢应该已经记下了"));
    }

    #[test]
    fn opened_sections_are_not_buried() {
        let mut col = Column::with_height(DimensionType::overworld().height);
        col.sections[0] = Some(Arc::new(Section::from_fn(|k| if k < 256 { BEDROCK } else { STONE }).buried()));
        col.sections[1] = Some(stones());
        col.sections[2] = Some(stones());
        assert!(col.sections[..3].iter().all(buried), "前提：三段都是没动过的地底");
        open_sections(&mut col, 0b101);
        assert_eq!([0, 1, 2].map(|i| buried(&col.sections[i])), [false, true, false]);
        assert_eq!([-64, -63, -48, -32].map(|y| col.get(5, y, 5)), [BEDROCK, STONE, STONE, STONE]);
    }

    /// 最底下的区段标成没有动过的地底，改过就不是了。
    #[test]
    fn jar_bedrock_section_is_buried_until_changed() {
        let t = terrain(1);
        let mut col = (*t.column(0, 0, 0).unwrap()).clone();
        assert!(crate::terrain_gen::buried(&col.sections[0]));
        col.set(3, -60, 3, AIR);
        assert!(!crate::terrain_gen::buried(&col.sections[0]));
    }
}
