// 照抄原版 26.3 net/minecraft/world/level/levelgen/blockpredicates/*.java
// 改动：合成一个枚举；`unobstructed` 只查实体，装饰时没有实体，总是真。

use structure::{BlockPos, Direction};

use super::block_rules::can_survive;
use super::blocks::State;
use super::data::{BlockSet, Loader};
use super::json::Node;
use super::providers::{HeightContext, VerticalAnchor};
use super::world::World;
use crate::{BiomeKey, Error};

#[derive(Debug)]
pub(crate) enum BlockPredicate {
    True,
    MatchingBlocks(BlockPos, BlockSet),
    MatchingFluids(BlockPos, Vec<String>),
    MatchingBiomes(Vec<BiomeKey>),
    HasSturdyFace(BlockPos, Direction),
    Solid(BlockPos),
    Replaceable(BlockPos),
    WouldSurvive(BlockPos, State),
    InsideWorldBounds(BlockPos),
    AnyOf(Vec<BlockPredicate>),
    AllOf(Vec<BlockPredicate>),
    Not(Box<BlockPredicate>),
    HeightRange(VerticalAnchor, VerticalAnchor),
    VolumeMatch { min: BlockPos, max: BlockPos, matches: Box<BlockPredicate> },
}

impl BlockPredicate {
    pub fn parse(node: Node, l: &Loader) -> Result<Self, Error> {
        let list = || node.field("predicates")?.list()?.map(|n| Self::parse(n, l)).collect::<Result<Vec<_>, _>>();
        let inner = |name: &str| Self::parse(node.field(name)?, l).map(Box::new);
        Ok(match node.kind()? {
            "true" | "unobstructed" => Self::True,
            "matching_blocks" => Self::MatchingBlocks(node.offset()?, l.block_set(node.field("blocks")?)?),
            "matching_block_tag" => Self::MatchingBlocks(node.offset()?, l.block_tag(node, node.field("tag")?.str()?)?),
            "matching_fluids" => Self::MatchingFluids(node.offset()?, l.fluid_set(node.field("fluids")?)?),
            "matching_biomes" => Self::MatchingBiomes(l.biome_set(node.field("biomes")?)?),
            "has_sturdy_face" => Self::HasSturdyFace(node.offset()?, node.field("direction")?.direction()?),
            "solid" => Self::Solid(node.offset()?),
            "replaceable" => Self::Replaceable(node.offset()?),
            "would_survive" => Self::WouldSurvive(node.offset()?, node.field("state")?.state()?),
            "inside_world_bounds" => Self::InsideWorldBounds(node.offset()?),
            "any_of" => Self::AnyOf(list()?),
            "all_of" => Self::AllOf(list()?),
            "not" => Self::Not(inner("predicate")?),
            "height_range" => {
                let end = |name: &str| VerticalAnchor::parse(node.field(name)?);
                Self::HeightRange(end("min_inclusive")?, end("max_inclusive")?)
            }
            "volume_match" => {
                let (min, max) = (node.field("min")?.pos()?, node.field("max")?.pos()?);
                if min.x > max.x || min.y > max.y || min.z > max.z {
                    return Err(node.error("volume_match 的 min 比 max 大"));
                }
                Self::VolumeMatch { min, max, matches: inner("match")? }
            }
            _ => return Err(node.unknown("方块谓词")),
        })
    }

    pub fn test(&self, world: &World, pos: BlockPos) -> bool {
        let at = |offset: &BlockPos| world.get(pos.add(*offset));
        match self {
            Self::True => true,
            Self::MatchingBlocks(o, blocks) => blocks.has(at(o)),
            Self::MatchingFluids(o, fluids) => {
                let name = at(o).fluid().name;
                fluids.iter().any(|f| f == name)
            }
            Self::MatchingBiomes(biomes) => biomes.contains(&world.level.biome(pos)),
            Self::HasSturdyFace(o, face) => at(o).is_face_sturdy(*face),
            Self::Solid(o) => at(o).is_solid(),
            Self::Replaceable(o) => at(o).can_be_replaced(),
            Self::WouldSurvive(o, state) => can_survive(world, *state, pos.add(*o)),
            Self::InsideWorldBounds(o) => !world.is_outside_height(pos.add(*o).y),
            Self::AnyOf(list) => list.iter().any(|p| p.test(world, pos)),
            Self::AllOf(list) => list.iter().all(|p| p.test(world, pos)),
            Self::Not(p) => !p.test(world, pos),
            Self::HeightRange(min, max) => {
                let c = HeightContext { min_y: world.level.min_y(), height: world.level.height(), sea_level: world.level.sea_level() };
                (min.resolve(c)..=max.resolve(c)).contains(&pos.y)
            }
            Self::VolumeMatch { min, max, matches } => (min.x..=max.x)
                .all(|x| (min.z..=max.z).all(|z| (min.y..=max.y).all(|y| matches.test(world, pos.offset(x, y, z))))),
        }
    }
}
