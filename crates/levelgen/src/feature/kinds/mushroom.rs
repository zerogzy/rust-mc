// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/{AbstractHugeMushroomFeature,HugeBrownMushroomFeature,HugeRedMushroomFeature}.java
// 改动：两种蘑菇合成一个结构体。

use std::sync::Arc;

use structure::BlockPos;

use super::Feature;
use crate::Error;
use crate::feature::blocks::State;
use crate::feature::data::Loader;
use crate::feature::json::Node;
use crate::feature::predicate::BlockPredicate;
use crate::feature::random::WorldgenRandom;
use crate::feature::state_provider::StateProvider;
use crate::feature::world::{PosExt, World};

pub(crate) struct HugeMushroom {
    red: bool,
    cap: Arc<StateProvider>,
    stem: Arc<StateProvider>,
    radius: i32,
    can_place_on: BlockPredicate,
}

fn put(world: &mut World, pos: BlockPos, state: State) {
    let old = world.get(pos);
    if old.is_air() || world.data.tags.replaceable_by_mushrooms.has(old) {
        world.set(pos, state);
    }
}

/// 伞盖的几个面露不露在外面。原版要求这几个属性都有才设。
fn with_sides(state: State, sides: &[(&str, bool)]) -> State {
    if sides.iter().all(|(name, _)| state.get(name).is_some()) { sides.iter().fold(state, |s, (name, v)| s.with_flag(name, *v)) } else { state }
}

impl HugeMushroom {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>, red: bool) -> Result<Self, Error> {
        Ok(Self {
            red,
            cap: l.provider(node.field("cap_provider")?)?,
            stem: l.provider(node.field("stem_provider")?)?,
            radius: node.int_or("foliage_radius", 2)?,
            can_place_on: BlockPredicate::parse(node.field("can_place_on")?, l)?,
        })
    }

    /// 检查空地时这一层看多宽。
    fn clearance(&self, y: i32) -> i32 {
        match self.red {
            // 原版传进来的高度是 -1，两个分支都走不到，只查中间一列
            true => 0,
            false if y <= 3 => 0,
            false => self.radius,
        }
    }

    fn is_valid(&self, world: &World, origin: BlockPos, height: i32) -> bool {
        let (min, max) = (world.level.min_y(), world.level.min_y() + world.level.height() - 1);
        if origin.y < min + 1 || origin.y + height + 1 > max || !self.can_place_on.test(world, origin.below()) {
            return false;
        }
        (0..=height).all(|y| {
            let r = self.clearance(y);
            (-r..=r).all(|x| {
                (-r..=r).all(|z| {
                    let state = world.get(origin.offset(x, y, z));
                    state.is_air() || world.data.tags.leaves.has(state)
                })
            })
        })
    }

    fn brown_cap(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos, height: i32) {
        let r = self.radius;
        for x in -r..=r {
            for z in -r..=r {
                let (x_edge, z_edge) = (x.abs() == r, z.abs() == r);
                if x_edge && z_edge {
                    continue;
                }
                let state = self.cap.get(world, random, origin);
                let sides = [
                    ("west", x == -r || z_edge && x == 1 - r),
                    ("east", x == r || z_edge && x == r - 1),
                    ("north", z == -r || x_edge && z == 1 - r),
                    ("south", z == r || x_edge && z == r - 1),
                ];
                put(world, origin.offset(x, height, z), with_sides(state, &sides));
            }
        }
    }

    fn red_cap(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos, height: i32) {
        let center = self.radius - 2;
        for y in height - 3..=height {
            let r = if y < height { self.radius } else { self.radius - 1 };
            for x in -r..=r {
                for z in -r..=r {
                    if y < height && (x.abs() == r) == (z.abs() == r) {
                        continue;
                    }
                    let state = self.cap.get(world, random, origin);
                    let sides =
                        [("up", y >= height - 1), ("west", x < -center), ("east", x > center), ("north", z < -center), ("south", z > center)];
                    put(world, origin.offset(x, y, z), with_sides(state, &sides));
                }
            }
        }
    }
}

impl Feature for HugeMushroom {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let mut height = random.next_int_bounded(3) + 4;
        if random.next_int_bounded(12) == 0 {
            height *= 2;
        }
        if !self.is_valid(world, origin, height) {
            return false;
        }
        if self.red { self.red_cap(world, random, origin, height) } else { self.brown_cap(world, random, origin, height) }
        for y in 0..height {
            let state = self.stem.get(world, random, origin);
            put(world, origin.up(y), state);
        }
        true
    }
}
