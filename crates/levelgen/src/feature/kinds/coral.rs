// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/{CoralTreeFeature,CoralClawFeature}.java

use std::sync::Arc;

use structure::{BlockPos, Direction, Rotation};

use super::Feature;
use crate::Error;
use crate::feature::data::Loader;
use crate::feature::json::Node;
use crate::feature::placement::PlacedFeature;
use crate::feature::random::WorldgenRandom;
use crate::feature::world::{PosExt, World};

/// 一截一截往上长、分几根枝的珊瑚；每一截是一个放置配置。
pub(crate) struct CoralTree(Arc<PlacedFeature>);

/// 朝一边张开的珊瑚。
pub(crate) struct CoralClaw(Arc<PlacedFeature>);

impl CoralTree {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self(l.placed(node.field("feature")?)?))
    }
}

impl CoralClaw {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self(l.placed(node.field("feature")?)?))
    }
}

impl Feature for CoralTree {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let mut top = origin;
        for _ in 0..random.next_int_bounded(3) + 1 {
            if !self.0.place_in(world, random, top) {
                return true;
            }
            top = top.above();
        }
        let branches = random.next_int_bounded(3) + 2;
        let mut directions = Direction::HORIZONTAL;
        random.shuffle(&mut directions);
        for d in directions.into_iter().take(branches as usize) {
            let mut pos = top.relative(d);
            let mut segment = 0;
            for i in 0..random.next_int_bounded(5) + 2 {
                if !self.0.place_in(world, random, pos) {
                    break;
                }
                segment += 1;
                pos = pos.above();
                if i == 0 || segment >= 2 && random.next_float() < 0.25 {
                    pos = pos.relative(d);
                    segment = 0;
                }
            }
        }
        true
    }
}

impl Feature for CoralClaw {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        if !self.0.place_in(world, random, origin) {
            return false;
        }
        let claw = random.horizontal();
        let branches = random.next_int_bounded(2) + 2;
        let mut directions = [claw, claw.rotate(Rotation::Clockwise90), claw.rotate(Rotation::Counterclockwise90)];
        random.shuffle(&mut directions);
        for d in directions.into_iter().take(branches as usize) {
            let sideway = random.next_int_bounded(2) + 1;
            let mut pos = origin.relative(d);
            let (segment, inward) = if d == claw {
                (claw, random.next_int_bounded(3) + 2)
            } else {
                pos = pos.above();
                let segment = random.pick(&[d, Direction::Up]);
                (segment, random.next_int_bounded(3) + 3)
            };
            for _ in 0..sideway {
                if !self.0.place_in(world, random, pos) {
                    break;
                }
                pos = pos.relative(segment);
            }
            pos = pos.relative(segment.opposite()).above();
            for _ in 0..inward {
                pos = pos.relative(claw);
                if !self.0.place_in(world, random, pos) {
                    break;
                }
                if random.next_float() < 0.25 {
                    pos = pos.above();
                }
            }
        }
        true
    }
}
