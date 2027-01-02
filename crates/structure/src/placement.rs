//! 选址：一个区块是不是某个结构集的起点（`StructurePlacement`、`ChunkGeneratorStructureState`），
//! 起点上挑哪个结构（`ChunkGenerator.createStructures`）。

use crate::coded::StructureKind;
use crate::geom::{BlockPos, ChunkPos};
use crate::json::*;
use crate::random::LegacyRandom;
use crate::registry::{StructureData, Tags};
use crate::structure::StructureStart;
use crate::Terrain;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::{Arc, OnceLock};

#[derive(Debug)]
pub struct StructureSet {
    /// (结构, 权重)，次序照文件。写死在代码里的结构也在里面，还不认识的种类 [`StructureData::kind`] 查不到。
    pub structures: Vec<(Arc<str>, i32)>,
    pub placement: StructurePlacement,
}

#[derive(Debug)]
pub enum StructurePlacement {
    RandomSpread { common: Spreading, spacing: i32, separation: i32, triangular: bool },
    ConcentricRings { common: Spreading, distance: i32, spread: i32, count: i32, preferred_biomes: HashSet<Arc<str>> },
    DimensionOrigin,
}

/// `AbstractSpreadingStructurePlacement` 的公共部分。
#[derive(Debug)]
pub struct Spreading {
    /// 定位命令指的位置，相对区块的角。
    pub locate_offset: [i32; 3],
    method: FrequencyReduction,
    frequency: f32,
    salt: i32,
    /// (别的结构集, 几个区块以内有它的起点就不放)
    exclusion_zone: Option<(String, i32)>,
}

/// 频率小于 1 时怎么抽（`FrequencyReductionMethod`）。
#[derive(Clone, Copy, Debug)]
enum FrequencyReduction {
    Default,
    LegacyType1,
    LegacyType2,
    LegacyType3,
}

impl StructureSet {
    pub(crate) fn parse(v: &Value, tags: &Tags, known: impl Fn(&str) -> bool) -> R<StructureSet> {
        let one = |e: &Value| {
            let name = id(field(e, "structure")?)?;
            if !known(&name) {
                return Err(format!("没有结构 {name}"));
            }
            Ok((name.into(), int_in(e, "weight", 1, i32::MAX)?))
        };
        let structures: Vec<(Arc<str>, i32)> = list(v, "structures")?.iter().map(one).collect::<R<_>>()?;
        structures.iter().try_fold(0i32, |a, (_, w)| a.checked_add(*w)).ok_or("权重加起来太大")?;
        Ok(StructureSet { structures, placement: StructurePlacement::parse(field(v, "placement")?, tags)? })
    }
}

impl Spreading {
    fn parse(v: &Value) -> R<Spreading> {
        let mut locate_offset = [0; 3];
        if let Some(o) = opt(v, "locate_offset") {
            let o = o.as_array().filter(|o| o.len() == 3).ok_or("locate_offset 不是三个数")?;
            for (to, n) in locate_offset.iter_mut().zip(o) {
                *to = Some(int(n)?).filter(|n| (-16..=16).contains(n)).ok_or("locate_offset 要在 -16～16")?;
            }
        }
        let method = match opt(v, "frequency_reduction_method").map_or(Ok("default"), text)? {
            "default" => FrequencyReduction::Default,
            "legacy_type_1" => FrequencyReduction::LegacyType1,
            "legacy_type_2" => FrequencyReduction::LegacyType2,
            "legacy_type_3" => FrequencyReduction::LegacyType3,
            other => return Err(format!("没有频率算法 {other}")),
        };
        let frequency = float_or(v, "frequency", 1.0)?;
        if !(0.0..=1.0).contains(&frequency) {
            return Err(format!("frequency 是 {frequency}，要在 0～1"));
        }
        let exclusion_zone = opt(v, "exclusion_zone").map(|z| Ok::<_, String>((id(field(z, "other_set")?)?, int_in(z, "chunk_count", 1, 16)?))).transpose()?;
        Ok(Spreading { locate_offset, method, frequency, salt: int_in(v, "salt", 0, i32::MAX)?, exclusion_zone })
    }

    fn frequency_allows(&self, seed: i64, c: ChunkPos) -> bool {
        if self.frequency >= 1.0 {
            return true;
        }
        match self.method {
            // 原版传参的次序就是 salt、x、z
            FrequencyReduction::Default => LegacyRandom::large_feature_with_salt(seed, self.salt, c.x, c.z).next_float() < self.frequency,
            FrequencyReduction::LegacyType1 => {
                let (x, z) = (c.x >> 4, c.z >> 4);
                let mut r = LegacyRandom::new((x ^ z.wrapping_shl(4)) as i64 ^ seed);
                r.next_int();
                r.next_int_bound((1.0 / self.frequency) as i32) == 0
            }
            FrequencyReduction::LegacyType2 => LegacyRandom::large_feature_with_salt(seed, c.x, c.z, 10387320).next_float() < self.frequency,
            FrequencyReduction::LegacyType3 => LegacyRandom::large_feature(seed, c.x, c.z).next_double() < self.frequency as f64,
        }
    }
}

impl StructurePlacement {
    fn parse(v: &Value, tags: &Tags) -> R<StructurePlacement> {
        Ok(match kind(v, "type")?.as_str() {
            "random_spread" => {
                let (spacing, separation) = (int_in(v, "spacing", 0, 4096)?, int_in(v, "separation", 0, 4096)?);
                if spacing <= separation {
                    return Err("spacing 要大于 separation".into());
                }
                let triangular = match opt(v, "spread_type").map_or(Ok("linear"), text)? {
                    "linear" => false,
                    "triangular" => true,
                    other => return Err(format!("没有散布方式 {other}")),
                };
                StructurePlacement::RandomSpread { common: Spreading::parse(v)?, spacing, separation, triangular }
            }
            "concentric_rings" => StructurePlacement::ConcentricRings {
                common: Spreading::parse(v)?,
                distance: int_in(v, "distance", 0, 1023)?,
                spread: int_in(v, "spread", 0, 1023)?,
                count: int_in(v, "count", 1, 4095)?,
                preferred_biomes: tags.biome_set(field(v, "preferred_biomes")?)?,
            },
            "dimension_origin" => StructurePlacement::DimensionOrigin,
            other => return Err(format!("不认识的选址方式 {other}")),
        })
    }

    pub fn common(&self) -> Option<&Spreading> {
        match self {
            StructurePlacement::RandomSpread { common, .. } | StructurePlacement::ConcentricRings { common, .. } => Some(common),
            StructurePlacement::DimensionOrigin => None,
        }
    }
    /// 排斥区：(别的结构集, 几个区块以内有它的起点就不放)。
    pub fn exclusion_zone(&self) -> Option<(&str, i32)> {
        self.common()?.exclusion_zone()
    }
    /// 定位命令报的位置：区块的角加上 `locate_offset`，y 从 0 算（`StructurePlacement.getLocatePos`）。
    /// `dimension_origin` 没有偏移。
    pub fn locate_pos(&self, chunk: ChunkPos) -> BlockPos {
        let [x, y, z] = self.common().map_or([0; 3], |c| c.locate_offset);
        BlockPos::new(chunk.x << 4, 0, chunk.z << 4).offset(x, y, z)
    }
}

impl Spreading {
    /// 0～1；小于 1 时起点照 `frequency_reduction_method` 的算法再抽一次。
    pub fn frequency(&self) -> f32 {
        self.frequency
    }
    pub fn salt(&self) -> i32 {
        self.salt
    }
    /// (别的结构集, 几个区块以内有它的起点就不放)。
    pub fn exclusion_zone(&self) -> Option<(&str, i32)> {
        self.exclusion_zone.as_ref().map(|(s, n)| (s.as_str(), *n))
    }
}

/// 一个世界（种子加地形）里的选址。
pub struct ChunkGeneratorStructureState<'a> {
    data: &'a StructureData,
    terrain: &'a dyn Terrain,
    seed: i64,
    /// 维度的原点，单位是区块（`getDimensionOrigin`）。
    origin: ChunkPos,
    /// 每个同心环的结构集一份位置，用到才算（要找群系，慢）。
    rings: std::borrow::Cow<'a, Rings>,
}

/// 每个同心环的结构集的全部位置，用到才算。调用方可以自己拿着一份（[`ring_cache`]），给先后建的几个
/// [`ChunkGeneratorStructureState`] 共用（[`ChunkGeneratorStructureState::with_rings`]）：算一次要在很大一片里找群系。
pub type Rings = HashMap<String, OnceLock<(Vec<ChunkPos>, HashSet<ChunkPos>)>>;

/// 空的缓存：每个同心环的结构集一个位置。同一份只能给同一个种子、同一份地形用。
pub fn ring_cache(data: &StructureData) -> Rings {
    let is_ring = |id: &&str| data.structure_set(id).is_some_and(|s| matches!(s.placement, StructurePlacement::ConcentricRings { .. }));
    data.structure_set_ids().into_iter().filter(is_ring).map(|id| (id.to_owned(), OnceLock::new())).collect()
}

impl<'a> ChunkGeneratorStructureState<'a> {
    /// 原点在区块 (0, 0)（`ChunkGenerator.getOrigin` 的默认值 `ChunkPos.ZERO`）。
    pub fn new(data: &'a StructureData, terrain: &'a dyn Terrain, seed: i64) -> Self {
        Self::with_origin(data, terrain, seed, ChunkPos::new(0, 0))
    }

    /// `origin` 是原版 `ChunkGenerator.getOrigin` 给 `ChunkGeneratorStructureState` 的那个 `ChunkPos`，**单位是区块**：
    /// 噪声世界设了 `spawn_target` 时是找到的出生点所在的区块（`NoiseBasedChunkGenerator.getOrigin`），否则是 (0, 0)。
    /// 26.3 里只有 `dimension_origin` 这种选址用它（`DimensionOriginStructurePlacement.isStructureChunk`：区块等于原点）；
    /// 同心环（`generateRingPositions`）不用，环心总在 (0, 0)。
    pub fn with_origin(data: &'a StructureData, terrain: &'a dyn Terrain, seed: i64, origin: ChunkPos) -> Self {
        ChunkGeneratorStructureState { data, terrain, seed, origin, rings: std::borrow::Cow::Owned(ring_cache(data)) }
    }

    /// 同 [`Self::with_origin`]，同心环的位置记在调用方给的 `rings` 里（[`ring_cache`] 建的，同一个种子、同一份地形）。
    pub fn with_rings(data: &'a StructureData, terrain: &'a dyn Terrain, seed: i64, origin: ChunkPos, rings: &'a Rings) -> Self {
        ChunkGeneratorStructureState { data, terrain, seed, origin, rings: std::borrow::Cow::Borrowed(rings) }
    }

    pub fn origin(&self) -> ChunkPos {
        self.origin
    }

    /// 结构集的选址方式；`spacing`、`separation` 在 [`StructurePlacement::RandomSpread`] 里，`locate_offset`、频率、排斥区
    /// 从 [`StructurePlacement::common`] 读。`/locate` 找到候选区块以后用 [`Self::is_structure_chunk`] 判断频率和排斥区。
    pub fn placement(&self, set: &str) -> Option<&'a StructurePlacement> {
        self.data.structure_set(set).map(|s| &s.placement)
    }

    /// 哪些结构集的条目里有这个结构，注册表次序（见 [`StructureData::sets_placing`]）。
    pub fn sets_placing(&self, structure: &str) -> Vec<&'a str> {
        self.data.sets_placing(structure)
    }

    /// 随机分布的结构集在格子 (`grid_x`, `grid_z`) 里的候选区块；格子的边长是 `spacing` 个区块，区块 x 在第
    /// `floorDiv(x, spacing)` 格。不是随机分布的 `None`。频率和排斥区没算，要再问 [`Self::is_structure_chunk`]。
    pub fn spread_chunk(&self, set: &str, grid_x: i32, grid_z: i32) -> Option<ChunkPos> {
        let StructurePlacement::RandomSpread { common, spacing, separation, triangular } = self.placement(set)? else { return None };
        Some(spread_chunk(self.seed, common.salt, *spacing, *separation, *triangular, grid_x, grid_z))
    }

    /// `RandomSpreadStructurePlacement.getPotentialStructureChunk(seed, sourceX, sourceZ)`：区块 `source` 所在的格子里的候选区块。
    /// 原版 `/locate`（`ChunkGenerator.getNearestGeneratedStructure`）传的就是区块坐标：`起点区块 + spacing * 第几圈`。
    pub fn potential_structure_chunk(&self, set: &str, source: ChunkPos) -> Option<ChunkPos> {
        let StructurePlacement::RandomSpread { spacing, .. } = self.placement(set)? else { return None };
        self.spread_chunk(set, source.x.div_euclid(*spacing), source.z.div_euclid(*spacing))
    }

    /// `set` 在这个区块有没有起点。
    pub fn is_structure_chunk(&self, set: &str, chunk: ChunkPos) -> bool {
        let Some(s) = self.data.structure_set(set) else { return false };
        let here = match &s.placement {
            StructurePlacement::RandomSpread { common, spacing, separation, triangular } => {
                spread_chunk(self.seed, common.salt, *spacing, *separation, *triangular, chunk.x.div_euclid(*spacing), chunk.z.div_euclid(*spacing)) == chunk
            }
            StructurePlacement::ConcentricRings { .. } => self.rings(set).is_some_and(|(_, all)| all.contains(&chunk)),
            StructurePlacement::DimensionOrigin => return chunk == self.origin,
        };
        let common = s.placement.common();
        here && common.is_none_or(|c| c.frequency_allows(self.seed, chunk)) && s.placement.exclusion_zone().is_none_or(|(other, range)| !self.has_chunk_in_range(other, chunk, range))
    }

    /// 周围 `range` 个区块以内有没有 `set` 的起点。排斥区不会绕圈，加载时查过。
    pub fn has_chunk_in_range(&self, set: &str, c: ChunkPos, range: i32) -> bool {
        (c.x - range..=c.x + range).any(|x| (c.z - range..=c.z + range).any(|z| self.is_structure_chunk(set, ChunkPos::new(x, z))))
    }

    /// 同心环的全部位置，由近到远；不是同心环的 `None`。
    pub fn ring_positions(&self, set: &str) -> Option<&[ChunkPos]> {
        self.rings(set).map(|(list, _)| &list[..])
    }

    fn rings(&self, set: &str) -> Option<&(Vec<ChunkPos>, HashSet<ChunkPos>)> {
        let StructurePlacement::ConcentricRings { distance, spread, count, preferred_biomes, .. } = &self.data.structure_set(set)?.placement else { return None };
        Some(self.rings.get(set)?.get_or_init(|| {
            let list = ring_positions(self.terrain, self.seed, *distance, *spread, *count, &|b| preferred_biomes.contains(b));
            let all = list.iter().copied().collect();
            (list, all)
        }))
    }

    /// 在起点区块上照权重挑一个能生成的结构；不是起点、或者一个都不行时 `None`。
    /// 原版在这之前先看这个集里的结构有没有哪个已经在这个区块生成过（别的结构集也可能放它），有就跳过；那由调用方查。
    /// 挑中还不认识的种类（[`StructureData::kind`] 查不到）时也是 `None`：它行不行这里不知道，不能接着挑别的。
    pub fn create_structure(&self, set: &str, chunk: ChunkPos) -> Option<(Arc<str>, StructureStart)> {
        self.pick(set, chunk, |s| s.generate(self.data, self.terrain, self.seed, chunk, &|b| s.biomes().contains(b)))
    }

    /// [`Self::create_structure`] 挑中的是哪个结构，不拼片。
    pub fn structure_at(&self, set: &str, chunk: ChunkPos) -> Option<Arc<str>> {
        self.pick(set, chunk, |s| s.check(self.data, self.terrain, self.seed, chunk, &|b| s.biomes().contains(b)).then_some(())).map(|(name, ())| name)
    }

    /// 照权重一个个抽，`generate` 第一个给出结果的算数。
    fn pick<T>(&self, set: &str, chunk: ChunkPos, generate: impl Fn(StructureKind) -> Option<T>) -> Option<(Arc<str>, T)> {
        if !self.is_structure_chunk(set, chunk) {
            return None;
        }
        let mut options = self.data.structure_set(set)?.structures.clone();
        if let [(only, _)] = &options[..] {
            return Some((only.clone(), generate(self.data.kind(only)?)?));
        }
        let mut random = LegacyRandom::large_feature(self.seed, chunk.x, chunk.z);
        let mut total: i32 = options.iter().map(|(_, w)| w).sum();
        while !options.is_empty() {
            let mut n = random.next_int_bound(total);
            let i = options.iter().position(|(_, w)| {
                n -= w;
                n < 0
            })?;
            let (name, weight) = options.remove(i);
            if let Some(found) = generate(self.data.kind(&name)?) {
                return Some((name, found));
            }
            total -= weight;
        }
        None
    }
}

/// `RandomSpreadStructurePlacement.getPotentialStructureChunk` 取完 `floorDiv` 以后的部分：格子 (gx, gz) 里，起点在哪个区块。
fn spread_chunk(seed: i64, salt: i32, spacing: i32, separation: i32, triangular: bool, gx: i32, gz: i32) -> ChunkPos {
    let mut r = LegacyRandom::large_feature_with_salt(seed, gx, gz, salt);
    let limit = spacing - separation;
    let mut next = || if triangular { (r.next_int_bound(limit) + r.next_int_bound(limit)) / 2 } else { r.next_int_bound(limit) };
    let (x, z) = (next(), next());
    // 调用方可以传任意格子，照 Java 溢出回绕
    ChunkPos::new(gx.wrapping_mul(spacing).wrapping_add(x), gz.wrapping_mul(spacing).wrapping_add(z))
}

/// `ChunkGeneratorStructureState.generateRingPositions`。
fn ring_positions(terrain: &dyn Terrain, seed: i64, distance: i32, mut spread: i32, count: i32, preferred: &dyn Fn(&str) -> bool) -> Vec<ChunkPos> {
    let mut random = LegacyRandom::new(seed);
    let mut angle = random.next_double() * PI * 2.0;
    let (mut in_circle, mut circle) = (0, 0);
    let mut out = Vec::with_capacity(count as usize);
    // Math.round
    let round = |v: f64| (v + 0.5).floor() as i64 as i32;
    for i in 0..count {
        let dist = (4 * distance + distance * circle * 6) as f64 + (random.next_double() - 0.5) * (distance as f64 * 2.5);
        let (x, z) = (round(libm::cos(angle) * dist), round(libm::sin(angle) * dist));
        let mut search = random.fork();
        let found = terrain.find_biome_horizontal(x * 16 + 8, 0, z * 16 + 8, 112, preferred, &mut search);
        out.push(found.map_or(ChunkPos::new(x, z), |(x, z)| ChunkPos::new(x >> 4, z >> 4)));
        angle += PI * 2.0 / spread as f64;
        in_circle += 1;
        if in_circle == spread {
            circle += 1;
            in_circle = 0;
            spread += 2 * spread / (circle + 1);
            spread = spread.min(count - i);
            angle += random.next_double() * PI * 2.0;
        }
    }
    out
}
