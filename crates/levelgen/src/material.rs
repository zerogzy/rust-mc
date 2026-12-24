// 照抄原版 26.3 net/minecraft/world/level/levelgen/material/ 下的 MaterialSystem、MaterialRuleContext 和各条件、规则
// 改动：规则先按种子准备一次（噪声、随机源、高度换成具体的），每个区块再按可能出现的群系裁掉用不到的分支；
//       条件的结果不逐个缓存，只缓存算起来贵的（二维噪声、群系、预估地表高度）。

use std::collections::HashMap;
use std::sync::Arc;

use crate::biome::Biome;
use crate::chunk::{BiomeView, Chunk};
use crate::mth;
use crate::noise::Noise;
use crate::random::{PositionalRandomFactory, RandomSource};
use crate::sampler::{Sampler, SamplerContext};
use crate::settings::NoiseGeneratorSettings;
use crate::state::RandomState;
use crate::volume::DensityVolume;
use crate::{BiomeKey, BlockState, Error};

/// 相对世界上下边或海平面写的高度。
#[derive(Clone, Copy, Debug)]
pub enum Anchor {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
    RelativeToSeaLevel(i32),
}

/// 地表规则，按数据包里写的样子存。
#[derive(Debug)]
pub enum MaterialRule {
    Block(BlockState),
    Bandlands,
    Sequence(Vec<Arc<MaterialRule>>),
    Condition(Arc<MaterialCondition>, Arc<MaterialRule>),
    /// 矿脉还不做，当作什么都不匹配（design.md D8）。
    OreVein,
}

#[derive(Debug)]
pub enum MaterialCondition {
    Biome(Vec<BiomeKey>),
    NoiseThreshold { noise: String, min: f64, max: f64, is_3d: bool },
    VerticalGradient { random_name: String, true_at_and_below: Anchor, false_at_and_above: Anchor },
    YAbove { anchor: Anchor, surface_depth_multiplier: i32, add_stone_depth: bool },
    Water { offset: i32, surface_depth_multiplier: i32, add_stone_depth: bool },
    StoneDepth { offset: i32, add_surface_depth: bool, secondary_depth_range: i32, ceiling: bool },
    Temperature,
    Steep,
    Hole,
    AbovePreliminarySurface,
    Not(Arc<MaterialCondition>),
}

/// 准备好的规则。
#[derive(Clone)]
enum Rule {
    Block(BlockState),
    Bandlands,
    Sequence(Vec<Rule>),
    Condition(Arc<Condition>, Box<Rule>),
}

enum Condition {
    Biome(Vec<BiomeKey>),
    /// 二维噪声的序号。
    Noise2d(usize, f64, f64),
    Noise3d(Arc<Noise>, f64, f64),
    VerticalGradient { random: PositionalRandomFactory, below: i32, above: i32 },
    YAbove { y: i32, surface_depth_multiplier: i32, add_stone_depth: bool },
    Water { offset: i32, surface_depth_multiplier: i32, add_stone_depth: bool },
    StoneDepth { offset: i32, add_surface_depth: bool, secondary_depth_range: i32, ceiling: bool },
    Temperature,
    Steep,
    Hole,
    AbovePreliminarySurface,
    Not(Arc<Condition>),
}

struct Preparer<'a> {
    state: &'a RandomState,
    settings: &'a NoiseGeneratorSettings,
    noises: Vec<(String, Arc<Noise>)>,
}

impl Preparer<'_> {
    fn rule(&mut self, rule: &MaterialRule) -> Result<Option<Rule>, Error> {
        Ok(Some(match rule {
            MaterialRule::Block(b) => Rule::Block(*b),
            MaterialRule::Bandlands => Rule::Bandlands,
            MaterialRule::OreVein => return Ok(None),
            MaterialRule::Sequence(rules) => {
                Rule::Sequence(rules.iter().filter_map(|r| self.rule(r).transpose()).collect::<Result<_, _>>()?)
            }
            MaterialRule::Condition(condition, then) => {
                let condition = self.condition(condition)?;
                let Some(then) = self.rule(then)? else { return Ok(None) };
                Rule::Condition(Arc::new(condition), Box::new(then))
            }
        }))
    }

    fn y(&self, anchor: Anchor) -> i32 {
        let s = self.settings;
        match anchor {
            Anchor::Absolute(y) => y,
            Anchor::AboveBottom(offset) => s.min_y + offset,
            Anchor::BelowTop(offset) => s.height - 1 + s.min_y - offset,
            Anchor::RelativeToSeaLevel(offset) => s.sea_level + offset,
        }
    }

    fn condition(&mut self, condition: &MaterialCondition) -> Result<Condition, Error> {
        Ok(match condition {
            MaterialCondition::Biome(biomes) => Condition::Biome(biomes.clone()),
            MaterialCondition::NoiseThreshold { noise, min, max, is_3d: true } => Condition::Noise3d(self.state.noise(noise)?, *min, *max),
            MaterialCondition::NoiseThreshold { noise, min, max, is_3d: false } => {
                let known = self.noises.iter().position(|(n, _)| n == noise);
                let i = match known {
                    Some(i) => i,
                    None => {
                        self.noises.push((noise.clone(), self.state.noise(noise)?));
                        self.noises.len() - 1
                    }
                };
                Condition::Noise2d(i, *min, *max)
            }
            MaterialCondition::VerticalGradient { random_name, true_at_and_below, false_at_and_above } => Condition::VerticalGradient {
                random: self.state.random_factory(random_name),
                below: self.y(*true_at_and_below),
                above: self.y(*false_at_and_above),
            },
            MaterialCondition::YAbove { anchor, surface_depth_multiplier, add_stone_depth } => Condition::YAbove {
                y: self.y(*anchor),
                surface_depth_multiplier: *surface_depth_multiplier,
                add_stone_depth: *add_stone_depth,
            },
            &MaterialCondition::Water { offset, surface_depth_multiplier, add_stone_depth } => {
                Condition::Water { offset, surface_depth_multiplier, add_stone_depth }
            }
            &MaterialCondition::StoneDepth { offset, add_surface_depth, secondary_depth_range, ceiling } => {
                Condition::StoneDepth { offset, add_surface_depth, secondary_depth_range, ceiling }
            }
            MaterialCondition::Temperature => Condition::Temperature,
            MaterialCondition::Steep => Condition::Steep,
            MaterialCondition::Hole => Condition::Hole,
            MaterialCondition::AbovePreliminarySurface => Condition::AbovePreliminarySurface,
            MaterialCondition::Not(target) => Condition::Not(Arc::new(self.condition(target)?)),
        })
    }
}

impl Condition {
    /// 只看这一带可能有哪些群系就能定的，返回结果。
    fn decided(&self, possible: &[BiomeKey]) -> Option<bool> {
        match self {
            Self::Biome(biomes) if !possible.iter().any(|b| biomes.contains(b)) => Some(false),
            Self::Biome(biomes) if possible.iter().all(|b| biomes.contains(b)) => Some(true),
            Self::Not(target) => target.decided(possible).map(|v| !v),
            _ => None,
        }
    }
}

impl Rule {
    /// 裁掉在这些群系里用不到的分支。
    fn pruned(&self, possible: &[BiomeKey]) -> Option<Rule> {
        match self {
            Self::Sequence(rules) => {
                let mut rules: Vec<Rule> = rules.iter().filter_map(|r| r.pruned(possible)).collect();
                if rules.len() < 2 { rules.pop() } else { Some(Self::Sequence(rules)) }
            }
            Self::Condition(condition, then) => match condition.decided(possible) {
                Some(false) => None,
                Some(true) => then.pruned(possible),
                None => Some(Self::Condition(condition.clone(), Box::new(then.pruned(possible)?))),
            },
            Self::Block(_) | Self::Bandlands => Some(self.clone()),
        }
    }
}

const ICE: [&str; 2] = ["minecraft:frozen_ocean", "minecraft:deep_frozen_ocean"];

/// 一个种子的地表规则。
pub(crate) struct MaterialSystem {
    default_block: BlockState,
    min_y: i32,
    sea_level: i32,
    rule: Option<Rule>,
    /// 规则里用到的二维噪声。
    noises: Vec<Arc<Noise>>,
    biomes: HashMap<BiomeKey, Biome>,
    random: PositionalRandomFactory,
    clay_bands: [BlockState; 192],
    clay_bands_offset: Arc<Noise>,
    surface: Arc<Noise>,
    surface_secondary: Arc<Noise>,
    /// 恶地石柱、冰山各三个：表面、柱子、顶。
    badlands: [Arc<Noise>; 3],
    iceberg: [Arc<Noise>; 3],
    eroded_badlands: BiomeKey,
    frozen_oceans: [BiomeKey; 2],
    snow_block: BlockState,
    packed_ice: BlockState,
}

impl MaterialSystem {
    pub fn new(state: &RandomState, settings: &NoiseGeneratorSettings, biomes: HashMap<BiomeKey, Biome>) -> Result<Self, Error> {
        let mut preparer = Preparer { state, settings, noises: Vec::new() };
        let rule = preparer.rule(&settings.material_rule)?;
        let noises = preparer.noises.into_iter().map(|(_, n)| n).collect();
        let three = |name: &str| Ok::<_, Error>([state.noise(&format!("{name}_surface"))?, state.noise(&format!("{name}_pillar"))?, state.noise(&format!("{name}_pillar_roof"))?]);
        Ok(Self {
            default_block: settings.default_block,
            min_y: settings.min_y,
            sea_level: settings.sea_level,
            rule,
            noises,
            biomes,
            random: state.random(),
            clay_bands: clay_bands(&mut state.random().from_hash_of("minecraft:clay_bands")),
            clay_bands_offset: state.noise("clay_bands_offset")?,
            surface: state.noise("surface")?,
            surface_secondary: state.noise("surface_secondary")?,
            badlands: three("badlands")?,
            iceberg: three("iceberg")?,
            eroded_badlands: BiomeKey::of("minecraft:eroded_badlands"),
            frozen_oceans: ICE.map(BiomeKey::of),
            snow_block: BlockState::of("minecraft:snow_block"),
            packed_ice: BlockState::of("minecraft:packed_ice"),
        })
    }

    /// 给填好石头的区块铺地表。`context` 要是填石头时用的那个采样环境：预估地表高度会用到里面的缓存。
    ///
    /// 区块只是地表上下一段时，段以下当作全是默认方块。
    pub fn build_surface(&self, chunk: &mut Chunk, biomes: &BiomeView, surface_level: &Sampler, context: &mut SamplerContext) {
        let rule = self.rule.as_ref().and_then(|r| r.pruned(biomes.possible()));
        let mut c = Context {
            system: self,
            biomes,
            surface_level,
            context,
            surface_levels: None,
            min_x: chunk.cx * 16,
            min_z: chunk.cz * 16,
            x: 0,
            z: 0,
            steep: false,
            surface_depth: 0,
            secondary: None,
            min_surface_level: None,
            noises: vec![None; self.noises.len()],
            y: 0,
            depth_above: 0,
            depth_below: 0,
            water: None,
            biome: None,
        };
        for x in 0..16 {
            for z in 0..16 {
                self.column(&mut c, rule.as_ref(), chunk, x, z);
            }
        }
    }

    /// 只算一格：地面最高的那块实心方块换成什么。当作不是陡坡、下面够厚、在预估的地表以上。
    pub fn surface_block(&self, biomes: &BiomeView, [x, y, z]: [i32; 3], water: Option<i32>, surface_level: &Sampler) -> BlockState {
        let mut c = Context {
            system: self,
            biomes,
            surface_level,
            context: &mut SamplerContext::uncached(),
            surface_levels: None,
            min_x: x,
            min_z: z,
            x,
            z,
            steep: false,
            surface_depth: 0,
            secondary: None,
            min_surface_level: None,
            noises: vec![None; self.noises.len()],
            y,
            depth_above: 1,
            depth_below: 0,
            water: None,
            biome: None,
        };
        c.start_column(x, z, false);
        c.min_surface_level = Some(self.min_y);
        c.start_block(y, 1, y - self.min_y + 1, water);
        self.rule.as_ref().and_then(|r| c.apply(r)).unwrap_or(self.default_block)
    }

    /// 这些群系里，石柱、冰山最高能长到哪（不含）；都没有时是世界底。顶噪声的绝对值按不超过 2 算。
    pub fn extension_top(&self, possible: &[BiomeKey]) -> i32 {
        let mut top = self.min_y;
        if possible.contains(&self.eroded_badlands) {
            top = top.max(64 + 150 + 24 + 1);
        }
        if possible.iter().any(|b| self.frozen_oceans.contains(b)) {
            top = top.max(self.sea_level + 120 + 14 + 2);
        }
        top
    }

    fn column(&self, c: &mut Context, rule: Option<&Rule>, chunk: &mut Chunk, x: usize, z: usize) {
        let (bx, bz) = (c.min_x + x as i32, c.min_z + z as i32);
        let start = chunk.top(x, z);
        let surface_biome = c.biomes.get(bx, start, bz);
        if surface_biome == self.eroded_badlands {
            self.eroded_badlands_extension(chunk, x, z, bx, bz, start);
        }
        let gradient_x = chunk.top((x + 1).min(15), z) - chunk.top(x.saturating_sub(1), z);
        let gradient_z = chunk.top(x, (z + 1).min(15)) - chunk.top(x, z.saturating_sub(1));
        c.start_column(bx, bz, gradient_x <= -4 || gradient_z >= 4);

        let bottom = chunk.min_y();
        let mut water: Option<i32> = None;
        let mut depth_above = 0;
        let mut ceiling = i32::MAX;
        for y in (bottom..chunk.top(x, z)).rev() {
            let old = chunk.get(x, y, z);
            if old.is_air() {
                depth_above = 0;
                water = None;
            } else if old.is_fluid() {
                water.get_or_insert(y + 1);
            } else {
                if ceiling >= y {
                    let below = (bottom..y).rev().find(|&y| !chunk.get(x, y, z).is_solid());
                    ceiling = below.map_or(self.min_y, |y| y + 1);
                }
                depth_above += 1;
                c.start_block(y, depth_above, y - ceiling + 1, water);
                if let Some(state) = rule.and_then(|r| c.apply(r)) {
                    chunk.set(x, y, z, state);
                }
            }
        }
        if self.frozen_oceans.contains(&surface_biome) {
            let lowest = c.min_surface_level();
            self.frozen_ocean_extension(chunk, x, z, bx, bz, lowest, &self.biomes[&surface_biome], start);
        }
    }

    /// 风蚀恶地的石柱。
    fn eroded_badlands_extension(&self, chunk: &mut Chunk, x: usize, z: usize, bx: i32, bz: i32, height: i32) {
        let [surface, pillar, roof] = &self.badlands;
        let (fx, fz) = (bx as f64, bz as f64);
        let buffer = (surface.get(fx, 0.0, fz) as f64 * 8.25).abs().min((pillar.get(fx * 0.2, 0.0, fz * 0.2) * 15.0) as f64);
        if buffer <= 0.0 {
            return;
        }
        let roof = (roof.get(fx * 0.75, 0.0, fz * 0.75) as f64 * 1.5).abs();
        let top = mth::floor(64.0 + (buffer * buffer * 2.5).min((roof * 50.0).ceil() + 24.0));
        if height > top {
            return;
        }
        let bottom = chunk.min_y();
        for y in (bottom..=top).rev() {
            let old = chunk.get(x, y, z);
            if old == self.default_block {
                break;
            }
            if old == BlockState::WATER {
                return;
            }
        }
        for y in (bottom..=top).rev() {
            if !chunk.get(x, y, z).is_air() {
                break;
            }
            chunk.set(x, y, z, self.default_block);
        }
    }

    /// 冰冻海洋的冰山。取随机数的次序和是否短路都照原版。
    #[allow(clippy::too_many_arguments)]
    fn frozen_ocean_extension(&self, chunk: &mut Chunk, x: usize, z: usize, bx: i32, bz: i32, lowest: i32, biome: &Biome, height: i32) {
        let [surface, pillar, roof] = &self.iceberg;
        let (fx, fz) = (bx as f64, bz as f64);
        let iceberg = (surface.get(fx, 0.0, fz) as f64 * 8.25).abs().min((pillar.get(fx * 1.28, 0.0, fz * 1.28) * 15.0) as f64);
        if iceberg <= 1.8 {
            return;
        }
        let roof = (roof.get(fx * 1.17, 0.0, fz * 1.17) as f64 * 1.5).abs();
        let mut top = (iceberg * iceberg * 1.2).min((roof * 40.0).ceil() + 14.0);
        if biome.melts_icebergs_slightly(bx, bz, self.sea_level) {
            top -= 2.0;
        }
        if top <= 2.0 {
            return;
        }
        let sea = self.sea_level;
        let bottom = (sea as f64 - top - 7.0) as i32;
        let top = (top + sea as f64) as i32;
        let mut random = self.random.at(bx, 0, bz);
        let max_snow = 2 + random.next_int_bounded(4);
        let min_snow_height = sea + 18 + random.next_int_bounded(10);
        let mut snow = 0;
        for y in (lowest..=height.max(top + 1)).rev() {
            let old = chunk.get(x, y, z);
            if old.is_air() && y < top && random.next_double() > 0.01 || old == BlockState::WATER && y > bottom && y < sea && random.next_double() > 0.15 {
                if snow <= max_snow && y > min_snow_height {
                    chunk.set(x, y, z, self.snow_block);
                    snow += 1;
                } else {
                    chunk.set(x, y, z, self.packed_ice);
                }
            }
        }
    }

    fn band(&self, x: i32, y: i32, z: i32) -> BlockState {
        let offset = mth::round(self.clay_bands_offset.get(x as f64, 0.0, z as f64) * 4.0);
        self.clay_bands[((y + offset + 192) % 192) as usize]
    }
}

/// 恶地陶瓦的条纹。
fn clay_bands(random: &mut RandomSource) -> [BlockState; 192] {
    let [plain, orange, yellow, brown, red, white, light_gray] =
        ["", "orange_", "yellow_", "brown_", "red_", "white_", "light_gray_"].map(|c| BlockState::of(&format!("minecraft:{c}terracotta")));
    let mut bands = [plain; 192];
    let mut i = 0;
    while i < 192 {
        i += random.next_int_bounded(5) as usize + 1;
        if i < 192 {
            bands[i] = orange;
        }
        i += 1;
    }
    for (base_width, state) in [(1, yellow), (2, brown), (1, red)] {
        for _ in 0..random.next_int_between_inclusive(6, 15) {
            let width = base_width + random.next_int_bounded(3) as usize;
            let start = random.next_int_bounded(192) as usize;
            bands[start..(start + width).min(192)].fill(state);
        }
    }
    let count = random.next_int_between_inclusive(9, 15);
    let (mut made, mut start) = (0, 0);
    while made < count && start < 192 {
        bands[start] = white;
        if start > 1 && random.next_boolean() {
            bands[start - 1] = light_gray;
        }
        if start + 1 < 192 && random.next_boolean() {
            bands[start + 1] = light_gray;
        }
        made += 1;
        start += random.next_int_bounded(16) as usize + 4;
    }
    bands
}

/// 铺一个区块时的状态：先是整个区块的，再是这一列的，最后是这一格的。
struct Context<'a> {
    system: &'a MaterialSystem,
    biomes: &'a BiomeView,
    surface_level: &'a Sampler,
    context: &'a mut SamplerContext,
    /// 预估地表高度，用到了才采。
    surface_levels: Option<Vec<f32>>,
    min_x: i32,
    min_z: i32,

    x: i32,
    z: i32,
    steep: bool,
    surface_depth: i32,
    secondary: Option<f64>,
    min_surface_level: Option<i32>,
    noises: Vec<Option<f64>>,

    y: i32,
    depth_above: i32,
    depth_below: i32,
    water: Option<i32>,
    biome: Option<BiomeKey>,
}

impl Context<'_> {
    fn start_column(&mut self, x: i32, z: i32, steep: bool) {
        (self.x, self.z, self.steep) = (x, z, steep);
        let s = self.system;
        let noise = s.surface.get(x as f64, 0.0, z as f64) as f64;
        self.surface_depth = (noise * 2.75 + 3.0 + s.random.at(x, 0, z).next_double() * 0.25) as i32;
        self.secondary = None;
        self.min_surface_level = None;
        self.noises.fill(None);
    }

    fn start_block(&mut self, y: i32, depth_above: i32, depth_below: i32, water: Option<i32>) {
        (self.y, self.depth_above, self.depth_below, self.water, self.biome) = (y, depth_above, depth_below, water, None);
    }

    fn biome(&mut self) -> BiomeKey {
        *self.biome.get_or_insert_with(|| self.biomes.get(self.x, self.y, self.z))
    }

    fn min_surface_level(&mut self) -> i32 {
        if let Some(y) = self.min_surface_level {
            return y;
        }
        let levels = self.surface_levels.get_or_insert_with(|| {
            let mut levels = vec![0.0; 256];
            self.surface_level.sample_volume(self.context, &mut levels, &DensityVolume::blocks(16, 1, 16, self.min_x, 0, self.min_z));
            levels
        });
        let level = levels[((self.x - self.min_x) + (self.z - self.min_z) * 16) as usize];
        *self.min_surface_level.insert(mth::floor(level as f64) + self.surface_depth - 8)
    }

    fn apply(&mut self, rule: &Rule) -> Option<BlockState> {
        match rule {
            Rule::Block(b) => Some(*b),
            Rule::Bandlands => Some(self.system.band(self.x, self.y, self.z)),
            Rule::Sequence(rules) => rules.iter().find_map(|r| self.apply(r)),
            Rule::Condition(condition, then) => if self.test(condition) { self.apply(then) } else { None },
        }
    }

    fn test(&mut self, condition: &Condition) -> bool {
        match condition {
            Condition::Biome(biomes) => biomes.contains(&self.biome()),
            Condition::Noise2d(i, min, max) => {
                let v = *self.noises[*i].get_or_insert_with(|| self.system.noises[*i].get(self.x as f64, 0.0, self.z as f64) as f64);
                v >= *min && v <= *max
            }
            Condition::Noise3d(noise, min, max) => {
                let v = noise.get(self.x as f64, self.y as f64, self.z as f64) as f64;
                v >= *min && v <= *max
            }
            Condition::VerticalGradient { random, below, above } => {
                if self.y <= *below {
                    return true;
                }
                if self.y >= *above {
                    return false;
                }
                let probability = mth::map(self.y as f64, *below as f64, *above as f64, 1.0, 0.0);
                (random.at(self.x, self.y, self.z).next_float() as f64) < probability
            }
            Condition::YAbove { y, surface_depth_multiplier, add_stone_depth } => {
                self.y + if *add_stone_depth { self.depth_above } else { 0 } >= y + self.surface_depth * surface_depth_multiplier
            }
            Condition::Water { offset, surface_depth_multiplier, add_stone_depth } => self.water.is_none_or(|water| {
                self.y + if *add_stone_depth { self.depth_above } else { 0 } >= water + offset + self.surface_depth * surface_depth_multiplier
            }),
            Condition::StoneDepth { offset, add_surface_depth, secondary_depth_range, ceiling } => {
                let depth = if *ceiling { self.depth_below } else { self.depth_above };
                let surface_depth = if *add_surface_depth { self.surface_depth } else { 0 };
                let secondary = if *secondary_depth_range == 0 {
                    0
                } else {
                    let v = *self.secondary.get_or_insert_with(|| self.system.surface_secondary.get(self.x as f64, 0.0, self.z as f64) as f64);
                    mth::map(v, -1.0, 1.0, 0.0, *secondary_depth_range as f64) as i32
                };
                depth <= 1 + offset + surface_depth + secondary
            }
            Condition::Temperature => {
                let biome = self.biome();
                self.system.biomes[&biome].cold_enough_to_snow(self.x, self.y, self.z, self.system.sea_level)
            }
            Condition::Steep => self.steep,
            Condition::Hole => self.surface_depth <= 0,
            Condition::AbovePreliminarySurface => self.y >= self.min_surface_level(),
            Condition::Not(target) => !self.test(target),
        }
    }
}
