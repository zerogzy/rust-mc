// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/{RandomSelectorFeature,WeightedRandomSelectorFeature,SimpleRandomSelectorFeature,
// RandomBooleanSelectorFeature,OverlayFeature,SequenceFeature}.java

use std::sync::Arc;

use structure::BlockPos;

use super::Feature;
use crate::Error;
use crate::feature::data::Loader;
use crate::feature::json::Node;
use crate::feature::placement::PlacedFeature;
use crate::feature::providers::Weighted;
use crate::feature::random::WorldgenRandom;
use crate::feature::world::World;

pub(crate) struct RandomSelector {
    features: Vec<(f32, Arc<PlacedFeature>)>,
    default: Arc<PlacedFeature>,
}

impl RandomSelector {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        let entry = |n: Node<'a>| Ok::<_, Error>((n.field("chance")?.float()?, l.placed(n.field("feature")?)?));
        Ok(Self {
            features: node.field("features")?.list()?.map(entry).collect::<Result<_, _>>()?,
            default: l.placed(node.field("default")?)?,
        })
    }
}

impl Feature for RandomSelector {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let chosen = self.features.iter().find(|(chance, _)| random.next_float() < *chance).map_or(&self.default, |(_, f)| f);
        chosen.place_in(world, random, origin)
    }
}

pub(crate) struct WeightedSelector(Weighted<Arc<PlacedFeature>>);

impl WeightedSelector {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self(Weighted::parse(node.field("features")?, |n| l.placed(n))?))
    }
}

impl Feature for WeightedSelector {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        self.0.pick(random).place_in(world, random, origin)
    }
}

pub(crate) struct SimpleSelector(Vec<Arc<PlacedFeature>>);

impl SimpleSelector {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        let features = l.placed_set(node.field("features")?)?;
        if features.is_empty() { Err(node.error("features 是空的")) } else { Ok(Self(features)) }
    }
}

impl Feature for SimpleSelector {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        self.0[random.next_int_bounded(self.0.len() as i32) as usize].place_in(world, random, origin)
    }
}

pub(crate) struct BooleanSelector {
    when_true: Arc<PlacedFeature>,
    when_false: Arc<PlacedFeature>,
}

impl BooleanSelector {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self { when_true: l.placed(node.field("feature_true")?)?, when_false: l.placed(node.field("feature_false")?)? })
    }
}

impl Feature for BooleanSelector {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let chosen = if random.next_boolean() { &self.when_true } else { &self.when_false };
        chosen.place_in(world, random, origin)
    }
}

/// 全都放一遍。
pub(crate) struct Overlay(Vec<Arc<PlacedFeature>>);

impl Overlay {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self(l.placed_set(node.field("features")?)?))
    }
}

impl Feature for Overlay {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        self.0.iter().fold(false, |placed, f| f.place_in(world, random, origin) | placed)
    }
}

/// 依次放，哪个没放成就停。
pub(crate) struct Sequence(Vec<Arc<PlacedFeature>>);

impl Sequence {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self(l.placed_set(node.field("features")?)?))
    }
}

impl Feature for Sequence {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        self.0.iter().all(|f| f.place_in(world, random, origin))
    }
}
