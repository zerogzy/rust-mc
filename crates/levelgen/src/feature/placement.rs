// 照抄原版 26.3 net/minecraft/world/level/levelgen/placement/*.java、feature/CuboidPlacement.java
// 改动：修饰器合成一个枚举；FeaturePlacer 的显式栈换成等价的递归。

use std::sync::{Arc, LazyLock};

use structure::{BlockPos, Direction, Heightmap};

use super::blocks::{B, State};
use super::data::{FeatureData, Loader};
use super::json::Node;
use super::kinds::Feature;
use super::predicate::BlockPredicate;
use super::providers::{HeightContext, HeightProvider, IntProvider};
use super::random::WorldgenRandom;
use super::world::{PosExt, World, WorldGenLevel};
use crate::noise::Noise;
use crate::{Error, RandomSource};

static BIOME_INFO_NOISE: LazyLock<Noise> = LazyLock::new(|| Noise::simplex(&mut RandomSource::legacy(2345), true));

/// 一个地物加一串放置修饰器（`PlacedFeature`）。
pub struct PlacedFeature {
    pub(crate) feature: Arc<dyn Feature>,
    pub(crate) placement: Vec<PlacementModifier>,
    /// 群系检查用的编号；就地写的配置没有，它里面不能有群系检查。
    pub(crate) value: Option<u32>,
}

pub(crate) enum PlacementModifier {
    BlockPredicate(BlockPredicate),
    Rarity(f32),
    SurfaceRelativeThreshold { heightmap: Heightmap, min: i32, max: i32 },
    SurfaceWaterDepth(i32),
    Biome,
    Count(IntProvider),
    NoiseBasedCount { ratio: i32, factor: f64, offset: f64 },
    NoiseThresholdCount { level: f64, below: i32, above: i32 },
    CountOnEveryLayer(IntProvider),
    Cuboid { xz_size: IntProvider, y_size: IntProvider, edges: bool, interior: bool },
    EnvironmentScan { direction: Direction, target: BlockPredicate, allowed: BlockPredicate, steps: i32 },
    Heightmap(Heightmap),
    HeightRange(HeightProvider),
    InSquare,
    Offset(IntProvider, IntProvider, IntProvider),
    RandomlySelected(Vec<PlacementModifier>),
    Fixed(Vec<BlockPos>),
}

/// 一次放置里不变的东西。
#[derive(Clone, Copy)]
struct Context {
    height: HeightContext,
    /// 最外层的放置配置的编号；不查群系时没有。
    top: Option<u32>,
}

impl PlacementModifier {
    pub fn parse(node: Node, l: &Loader) -> Result<Self, Error> {
        let offset = |name: &str| IntProvider::parse_in(node.field(name)?, -16, 16);
        let heightmap = || {
            let n = node.field("heightmap")?;
            Heightmap::by_name(n.str()?).ok_or_else(|| n.wrong("高度图的种类"))
        };
        let flag = |name: &str| node.get(name).map_or(Ok(true), |n| n.bool());
        let predicate = |name: &str| BlockPredicate::parse(node.field(name)?, l);
        Ok(match node.kind()? {
            "block_predicate_filter" => Self::BlockPredicate(predicate("predicate")?),
            "rarity_filter" => Self::Rarity(1.0 / node.field("chance")?.int_in(1, i32::MAX)? as f32),
            "random_chance" => Self::Rarity(node.field("chance")?.float()?),
            "surface_relative_threshold_filter" => Self::SurfaceRelativeThreshold {
                heightmap: heightmap()?,
                min: node.int_or("min_inclusive", i32::MIN)?,
                max: node.int_or("max_inclusive", i32::MAX)?,
            },
            "surface_water_depth_filter" => Self::SurfaceWaterDepth(node.field("max_water_depth")?.int()?),
            "biome" => Self::Biome,
            "count" => Self::Count(IntProvider::parse_in(node.field("count")?, 0, 4096)?),
            "noise_based_count" => Self::NoiseBasedCount {
                ratio: node.field("noise_to_count_ratio")?.int()?,
                factor: node.field("noise_factor")?.double()?,
                offset: node.get("noise_offset").map_or(Ok(0.0), |n| n.double())?,
            },
            "noise_threshold_count" => Self::NoiseThresholdCount {
                level: node.field("noise_level")?.double()?,
                below: node.field("below_noise")?.int()?,
                above: node.field("above_noise")?.int()?,
            },
            "count_on_every_layer" => Self::CountOnEveryLayer(IntProvider::parse_in(node.field("count")?, 0, 256)?),
            "cuboid" => Self::Cuboid {
                xz_size: IntProvider::parse_in(node.field("xz_size")?, 1, 16)?,
                y_size: IntProvider::parse_in(node.field("y_size")?, 1, 16)?,
                edges: flag("include_edges")?,
                interior: flag("include_interior")?,
            },
            "environment_scan" => {
                let direction = node.field("direction_of_search")?.direction()?;
                if Direction::HORIZONTAL.contains(&direction) {
                    return Err(node.error("direction_of_search 只能是 up 或 down"));
                }
                let allowed = node.get("allowed_search_condition").map_or(Ok(BlockPredicate::True), |n| BlockPredicate::parse(n, l))?;
                Self::EnvironmentScan { direction, target: predicate("target_condition")?, allowed, steps: node.field("max_steps")?.int_in(1, 32)? }
            }
            "heightmap" => Self::Heightmap(heightmap()?),
            "height_range" => Self::HeightRange(HeightProvider::parse(node.field("height")?)?),
            "in_square" => Self::InSquare,
            "offset" => Self::Offset(offset("x")?, offset("y")?, offset("z")?),
            "randomly_selected" => {
                let list = node.field("placements")?.list()?.map(|n| Self::parse(n, l)).collect::<Result<Vec<_>, _>>()?;
                if list.is_empty() {
                    return Err(node.error("placements 是空的"));
                }
                Self::RandomlySelected(list)
            }
            "fixed_placement" => Self::Fixed(node.field("positions")?.list()?.map(|n| n.pos()).collect::<Result<_, _>>()?),
            _ => return Err(node.unknown("放置修饰器")),
        })
    }

    fn modify(&self, c: Context, world: &World, random: &mut WorldgenRandom, origin: BlockPos, out: &mut Vec<BlockPos>) {
        let BlockPos { x, y, z } = origin;
        let mut repeat = |count: i32| out.extend(std::iter::repeat_n(origin, count.max(0) as usize));
        match self {
            Self::BlockPredicate(p) => repeat(p.test(world, origin) as i32),
            Self::Rarity(chance) => repeat((random.next_float() < *chance) as i32),
            Self::SurfaceRelativeThreshold { heightmap, min, max } => {
                let surface = world.surface(*heightmap, x, z) as i64;
                repeat((surface + *min as i64 <= y as i64 && y as i64 <= surface + *max as i64) as i32);
            }
            Self::SurfaceWaterDepth(max) => {
                let depth = world.surface(Heightmap::WorldSurface, x, z) - world.surface(Heightmap::OceanFloor, x, z);
                repeat((depth <= *max) as i32);
            }
            // 就地写的配置在原版里查群系会抛异常；解析时没法都查出来，这里当成不通过
            Self::Biome => repeat(c.top.is_some_and(|top| world.data.biome_has(world.level.biome(origin), top)) as i32),
            Self::Count(count) => repeat(count.sample(random)),
            Self::NoiseBasedCount { ratio, factor, offset } => {
                let noise = BIOME_INFO_NOISE.get2(x as f64 / factor, z as f64 / factor) as f64;
                repeat(((noise + offset) * *ratio as f64).ceil() as i32);
            }
            Self::NoiseThresholdCount { level, below, above } => {
                let noise = BIOME_INFO_NOISE.get2(x as f64 / 200.0, z as f64 / 200.0) as f64;
                repeat(if noise < *level { *below } else { *above });
            }
            Self::CountOnEveryLayer(count) => {
                for layer in 0.. {
                    let mut found = false;
                    let mut i = 0;
                    while i < count.sample(random) {
                        let (x, z) = (random.next_int_bounded(16) + x, random.next_int_bounded(16) + z);
                        if let Some(y) = ground_layer(world, x, world.surface(Heightmap::MotionBlocking, x, z), z, layer) {
                            out.push(BlockPos::new(x, y, z));
                            found = true;
                        }
                        i += 1;
                    }
                    if !found {
                        break;
                    }
                }
            }
            Self::Cuboid { xz_size, y_size, edges, interior } => {
                let (height, width, length) = (y_size.sample(random), xz_size.sample(random), xz_size.sample(random));
                // 每个方向实际是尺寸加一格，照原版
                for x in 0..=width {
                    for y in 0..=height {
                        for z in 0..=length {
                            let sides = [(x, width), (y, height), (z, length)].iter().filter(|(v, n)| *v == 0 || v == n).count();
                            if (*edges || sides < 2) && (*interior || sides > 0) {
                                out.push(origin.offset(x, y, z));
                            }
                        }
                    }
                }
            }
            Self::EnvironmentScan { direction, target, allowed, steps } => {
                let mut pos = origin;
                if !allowed.test(world, pos) {
                    return;
                }
                for _ in 0..*steps {
                    if target.test(world, pos) {
                        out.push(pos);
                        return;
                    }
                    pos = pos.relative(*direction);
                    if world.is_outside_height(pos.y) {
                        return;
                    }
                    if !allowed.test(world, pos) {
                        break;
                    }
                }
                if target.test(world, pos) {
                    out.push(pos);
                }
            }
            Self::Heightmap(heightmap) => {
                let height = world.surface(*heightmap, x, z);
                if height > world.level.min_y() {
                    out.push(origin.with_y(height));
                }
            }
            Self::HeightRange(height) => out.push(origin.with_y(height.sample(random, c.height))),
            Self::InSquare => {
                let (dx, dz) = (random.next_int_bounded(16), random.next_int_bounded(16));
                out.push(origin.offset(dx, 0, dz));
            }
            Self::Offset(dx, dy, dz) => {
                let (dx, dy, dz) = (dx.sample(random), dy.sample(random), dz.sample(random));
                out.push(origin.offset(dx, dy, dz));
            }
            Self::RandomlySelected(list) => list[random.next_int_bounded(list.len() as i32) as usize].modify(c, world, random, origin, out),
            Self::Fixed(list) => out.extend(list.iter().filter(|p| p.x >> 4 == x >> 4 && p.z >> 4 == z >> 4)),
        }
    }
}

/// `CountOnEveryLayerPlacement.findOnGroundYPosition`：从上往下第 `layer` 层地面。
fn ground_layer(world: &World, x: i32, start: i32, z: i32, layer: i32) -> Option<i32> {
    let is_empty = |s: State| s.is_air() || s.is(B.water) || s.is(B.lava);
    let mut current = world.get(BlockPos::new(x, start, z));
    let mut seen = 0;
    for y in (world.level.min_y() + 1..=start).rev() {
        let below = world.get(BlockPos::new(x, y - 1, z));
        if !is_empty(below) && is_empty(current) && !below.is(B.bedrock) {
            if seen == layer {
                return Some(y);
            }
            seen += 1;
        }
        current = below;
    }
    None
}

impl PlacedFeature {
    /// 不查群系地放一次。任何一处放成了就返回 `true`。
    pub fn place(&self, data: &FeatureData, level: &mut dyn WorldGenLevel, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        self.run(&mut World { level, data }, random, origin, None)
    }

    /// 照群系的地物清单放：修饰器里的群系检查有效。
    pub fn place_with_biome_check(&self, data: &FeatureData, level: &mut dyn WorldGenLevel, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        self.run(&mut World { level, data }, random, origin, self.value)
    }

    /// 只算位置，不放（群系检查有效）。
    pub fn positions(&self, data: &FeatureData, level: &mut dyn WorldGenLevel, random: &mut WorldgenRandom, origin: BlockPos) -> Vec<BlockPos> {
        let mut found = Vec::new();
        self.visit(&mut World { level, data }, random, origin, self.value, &mut |_, _, pos| {
            found.push(pos);
            true
        });
        found
    }

    /// 地物里面嵌套的放置。
    pub(crate) fn place_in(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        self.run(world, random, origin, None)
    }

    fn run(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos, top: Option<u32>) -> bool {
        self.visit(world, random, origin, top, &mut |world, random, pos| self.feature.place(world, random, pos))
    }

    fn visit(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos, top: Option<u32>, place: &mut Place) -> bool {
        let level = &world.level;
        let height = HeightContext { min_y: level.min_y(), height: level.height(), sea_level: level.sea_level() };
        self.step(Context { height, top }, world, random, origin, 0, place)
    }

    /// 从第 `index` 个修饰器往下走，深度优先；最后一个修饰器给出的位置收齐了才依次放。
    fn step(&self, c: Context, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos, index: usize, place: &mut Place) -> bool {
        let Some(modifier) = self.placement.get(index) else { return place(world, random, origin) };
        let mut positions = Vec::new();
        modifier.modify(c, world, random, origin, &mut positions);
        let mut placed = false;
        for pos in positions {
            placed |= self.step(c, world, random, pos, index + 1, place);
        }
        placed
    }
}

type Place<'a> = dyn FnMut(&mut World, &mut WorldgenRandom, BlockPos) -> bool + 'a;
