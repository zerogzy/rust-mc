// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/stateproviders/*.java
// 改动：合成一个枚举。

use std::sync::Arc;

use structure::{BlockPos, Direction};

use super::blocks::State;
use super::data::{BlockSet, Loader};
use super::json::Node;
use super::predicate::BlockPredicate;
use super::providers::{IntProvider, Weighted};
use super::random::WorldgenRandom;
use super::world::World;
use crate::noise::{Noise, Normalization, NormalNoise};
use crate::{Error, RandomSource, mth};

pub(crate) enum StateProvider {
    Simple(State),
    Weighted(Weighted<State>),
    CopyProperties(Arc<StateProvider>),
    RandomBlock(BlockSet),
    RandomizedInt { source: Arc<StateProvider>, property: String, values: IntProvider },
    Rotated(Arc<StateProvider>, Option<Direction>),
    RuleBased { fallback: Option<Arc<StateProvider>>, rules: Vec<(BlockPredicate, Arc<StateProvider>)> },
    Noise(NoiseStates),
    DualNoise { fast: NoiseStates, variety: (i32, i32), slow: Noise, slow_scale: f32 },
    NoiseThreshold { noise: ScaledNoise, threshold: f32, high_chance: f32, default: State, low: Vec<State>, high: Vec<State> },
}

pub(crate) struct ScaledNoise {
    noise: Noise,
    scale: f32,
}

impl ScaledNoise {
    fn parse(node: Node) -> Result<Self, Error> {
        Ok(Self { noise: noise(node.field("noise")?, node.field("seed")?.long()?)?, scale: node.field("scale")?.float()? })
    }

    fn get(&self, pos: BlockPos) -> f32 {
        let at = |v: i32| v as f64 * self.scale as f64;
        self.noise.get(at(pos.x), at(pos.y), at(pos.z))
    }
}

pub(crate) struct NoiseStates {
    noise: ScaledNoise,
    states: Vec<State>,
}

impl NoiseStates {
    fn parse(node: Node) -> Result<Self, Error> {
        Ok(Self { noise: ScaledNoise::parse(node)?, states: node.field("states")?.states()? })
    }
}

fn noise(node: Node, seed: i64) -> Result<Noise, Error> {
    let amplitude_modifiers = match node.get("amplitude_modifiers") {
        Some(list) => list.list()?.map(|n| n.double()).collect::<Result<_, _>>()?,
        None => Vec::new(),
    };
    let normalize = match node.get("normalize").map(|n| n.value) {
        None | Some(serde_json::Value::Bool(true)) => Normalization::Enabled,
        Some(serde_json::Value::Bool(false)) => Normalization::Disabled,
        Some(serde_json::Value::String(s)) if s == "legacy" => Normalization::Legacy,
        _ => return Err(node.error("normalize 应该是 true、false 或 \"legacy\"")),
    };
    let noise = NormalNoise {
        name: node.path.to_owned(),
        base_amplitude: node.get("base_amplitude").map_or(Ok(1.0), |n| n.double())?,
        base_octave: node.field("base_octave")?.int()?,
        octave_count: node.get("octave_count").map_or(Ok(1), |n| n.int_in(1, 64))?,
        normalize,
        amplitude_modifiers,
    };
    Ok(noise.create(&mut RandomSource::legacy(seed)))
}

/// `NoiseProvider.getRandomState`：噪声值对到清单里的一个。
fn pick_by_noise(states: &[State], value: f32) -> State {
    states[(mth::clamp((1.0 + value) / 2.0, 0.0, 0.9999) * states.len() as f32) as usize]
}

impl StateProvider {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        if node.value.is_string() || node.get("type").is_none() {
            return Ok(Self::Simple(node.state()?));
        }
        let provider = |name: &str| l.provider(node.field(name)?);
        Ok(match node.kind()? {
            "simple" => Self::Simple(node.field("state")?.state()?),
            "weighted" => Self::Weighted(Weighted::parse(node.field("entries")?, |n| n.state())?),
            "copy_properties" => Self::CopyProperties(provider("source")?),
            "random_block" => Self::RandomBlock(l.block_set(node.field("blocks")?)?),
            "randomized_int" => Self::RandomizedInt {
                source: provider("source")?,
                property: node.field("property")?.str()?.to_owned(),
                values: IntProvider::parse(node.field("values")?)?,
            },
            "rotated" => Self::Rotated(provider("state")?, node.get("direction").map(|n| n.direction()).transpose()?),
            "rule_based" => {
                let rule = |n: Node<'a>| Ok::<_, Error>((BlockPredicate::parse(n.field("if_true")?, l)?, l.provider(n.field("then")?)?));
                Self::RuleBased {
                    fallback: node.get("fallback").map(|n| l.provider(n)).transpose()?,
                    rules: node.field("rules")?.list()?.map(rule).collect::<Result<_, _>>()?,
                }
            }
            "noise" => Self::Noise(NoiseStates::parse(node)?),
            "dual_noise" => {
                let variety = node.field("variety")?;
                let variety = match variety.value.as_object() {
                    Some(_) => (variety.field("min_inclusive")?.int()?, variety.field("max_inclusive")?.int()?),
                    None => match variety.list()?.map(|n| n.int()).collect::<Result<Vec<_>, _>>()?[..] {
                        [min, max] => (min, max),
                        _ => return Err(variety.wrong("两个整数")),
                    },
                };
                if variety.0 < 1 || variety.1 > 64 || variety.0 > variety.1 {
                    return Err(node.error("variety 要在 1 到 64 之间"));
                }
                Self::DualNoise {
                    fast: NoiseStates::parse(node)?,
                    variety,
                    slow: noise(node.field("slow_noise")?, node.field("seed")?.long()?)?,
                    slow_scale: node.field("slow_scale")?.float()?,
                }
            }
            "noise_threshold" => Self::NoiseThreshold {
                noise: ScaledNoise::parse(node)?,
                threshold: node.field("threshold")?.float()?,
                high_chance: node.field("high_chance")?.float()?,
                default: node.field("default_state")?.state()?,
                low: node.field("low_states")?.states()?,
                high: node.field("high_states")?.states()?,
            },
            _ => return Err(node.unknown("方块状态提供器")),
        })
    }

    pub fn get(&self, world: &World, random: &mut WorldgenRandom, pos: BlockPos) -> State {
        match self {
            Self::CopyProperties(source) => source.get(world, random, pos).with_properties_of(world.get(pos)),
            Self::RandomizedInt { source, property, values } => {
                let state = source.get(world, random, pos);
                if state.int(property).is_none() {
                    return state;
                }
                state.with_int(property, values.sample(random))
            }
            Self::Rotated(source, direction) => {
                let d = direction.unwrap_or_else(|| random.pick(&ALL));
                let axis = match d {
                    Direction::Down | Direction::Up => "y",
                    Direction::North | Direction::South => "z",
                    Direction::West | Direction::East => "x",
                };
                source.get(world, random, pos).with("axis", axis).with("facing", d.name())
            }
            _ => self.get_optional(world, random, pos).unwrap_or_else(|| world.get(pos)),
        }
    }

    /// 没有合适的状态时是 `None`（`getOptionalState`）。
    pub fn get_optional(&self, world: &World, random: &mut WorldgenRandom, pos: BlockPos) -> Option<State> {
        Some(match self {
            Self::Simple(state) => *state,
            Self::Weighted(list) => *list.pick(random),
            Self::RandomBlock(blocks) if blocks.list.is_empty() => return None,
            Self::RandomBlock(blocks) => random.pick(&blocks.list).default_state(),
            Self::RuleBased { fallback, rules } => {
                for (condition, then) in rules {
                    if condition.test(world, pos)
                        && let Some(state) = then.get_optional(world, random, pos)
                    {
                        return Some(state);
                    }
                }
                return fallback.as_ref()?.get_optional(world, random, pos);
            }
            Self::Noise(n) => pick_by_noise(&n.states, n.noise.get(pos)),
            Self::DualNoise { fast, variety, slow, slow_scale } => {
                let slow_at = |p: BlockPos| {
                    let at = |v: i32| (v as f32 * slow_scale) as f64;
                    slow.get(at(p.x), at(p.y), at(p.z))
                };
                let (low, high) = (variety.0 as f64, (variety.1 + 1) as f64);
                let t = (slow_at(pos) as f64 + 1.0) / 2.0;
                let count = if t < 0.0 { low } else if t > 1.0 { high } else { low + t * (high - low) } as i32;
                let states: Vec<State> = (0..count).map(|i| pick_by_noise(&fast.states, slow_at(pos.offset(i * 54545, 0, i * 34234)))).collect();
                pick_by_noise(&states, fast.noise.get(pos))
            }
            Self::NoiseThreshold { noise, threshold, high_chance, default, low, high } => {
                if noise.get(pos) < *threshold {
                    random.pick(low)
                } else if random.next_float() < *high_chance {
                    random.pick(high)
                } else {
                    *default
                }
            }
            Self::CopyProperties(_) | Self::RandomizedInt { .. } | Self::Rotated(..) => self.get(world, random, pos),
        })
    }
}

/// `Direction.values()`。
pub(crate) const ALL: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];
