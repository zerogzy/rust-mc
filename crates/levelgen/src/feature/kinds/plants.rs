// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/{SimpleBlockFeature,BlockColumnFeature,BambooFeature,VinesFeature,
// VegetationPatchFeature,BlockBlobFeature,BlockPileFeature,DiskFeature}.java
// 改动：不排刻，不登记后处理。

use std::sync::Arc;

use structure::{BlockPos, Direction, Heightmap};

use super::Feature;
use crate::Error;
use crate::feature::block_rules::{Rule, can_survive, place_double_plant, place_mossy_carpet};
use crate::feature::blocks::{B, State};
use crate::feature::data::{BlockSet, Loader};
use crate::feature::java::JavaSet;
use crate::feature::json::Node;
use crate::feature::placement::PlacedFeature;
use crate::feature::predicate::BlockPredicate;
use crate::feature::providers::IntProvider;
use crate::feature::random::WorldgenRandom;
use crate::feature::state_provider::{ALL, StateProvider};
use crate::feature::world::{PosExt, World, between};

pub(crate) struct SimpleBlock(Arc<StateProvider>);

impl SimpleBlock {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self(l.provider(node.field("to_place")?)?))
    }
}

impl Feature for SimpleBlock {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let Some(state) = self.0.get_optional(world, random, origin) else { return false };
        if !can_survive(world, state, origin) {
            return false;
        }
        match state.block().rule() {
            Rule::DoublePlant | Rule::TallSeagrass | Rule::SmallDripleaf => {
                let above = world.get(origin.above());
                if !above.is_air() && (state.fluid() != above.fluid() || !above.can_be_replaced()) {
                    return false;
                }
                place_double_plant(world, state, origin);
            }
            Rule::MossyCarpet => place_mossy_carpet(world, origin),
            _ => {
                world.set(origin, state);
            }
        }
        true
    }
}

pub(crate) struct BlockColumn {
    layers: Vec<(IntProvider, Arc<StateProvider>)>,
    direction: Direction,
    allowed: BlockPredicate,
    prioritize_tip: bool,
}

impl BlockColumn {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        let layer = |n: Node<'a>| Ok::<_, Error>((IntProvider::parse_in(n.field("height")?, 0, i32::MAX)?, l.provider(n.field("provider")?)?));
        Ok(Self {
            layers: node.field("layers")?.list()?.map(layer).collect::<Result<_, _>>()?,
            direction: node.field("direction")?.direction()?,
            allowed: BlockPredicate::parse(node.field("allowed_placement")?, l)?,
            prioritize_tip: node.field("prioritize_tip")?.bool()?,
        })
    }
}

/// 柱子放不下那么高时，从一头开始减掉 `remove` 格。
fn truncate(heights: &mut [i32], mut remove: i32, from_first: bool) {
    let mut cut = |h: &mut i32| {
        let n = remove.min(*h);
        remove -= n;
        *h -= n;
    };
    if from_first { heights.iter_mut().for_each(&mut cut) } else { heights.iter_mut().rev().for_each(&mut cut) }
}

impl Feature for BlockColumn {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let mut heights: Vec<i32> = self.layers.iter().map(|(height, _)| height.sample(random)).collect();
        let total: i32 = heights.iter().sum();
        if total == 0 {
            return false;
        }
        if let Some(y) = (0..total).find(|y| !self.allowed.test(world, origin.step(self.direction, y + 1))) {
            truncate(&mut heights, total - y, self.prioritize_tip);
        }
        let mut pos = origin;
        for (count, (_, provider)) in heights.into_iter().zip(&self.layers) {
            for _ in 0..count {
                let state = provider.get(world, random, pos);
                world.set(pos, state);
                pos = pos.relative(self.direction);
            }
        }
        true
    }
}

pub(crate) struct Bamboo {
    probability: f32,
}

impl Bamboo {
    pub fn parse(node: Node) -> Result<Self, Error> {
        Ok(Self { probability: node.field("probability")?.float()? })
    }
}

impl Feature for Bamboo {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        if !world.is_empty(origin) {
            return false;
        }
        if !can_survive(world, B.bamboo.default_state(), origin) {
            // 原版也算放成了
            return true;
        }
        let height = random.next_int_bounded(12) + 5;
        if random.next_float() < self.probability {
            let r = random.next_int_bounded(4) + 1;
            for x in -r..=r {
                for z in (-r..=r).filter(|z| x * x + z * z <= r * r) {
                    let (x, z) = (origin.x + x, origin.z + z);
                    let pos = BlockPos::new(x, world.surface(Heightmap::WorldSurface, x, z) - 1, z);
                    if world.data.tags.beneath_bamboo_podzol_replaceable.has(world.get(pos)) {
                        world.set_default(pos, B.podzol);
                    }
                }
            }
        }
        let trunk = B.bamboo.default_state().with("age", "1").with("leaves", "none").with("stage", "0");
        let mut pos = origin;
        for _ in 0..height {
            if !world.is_empty(pos) {
                break;
            }
            world.set(pos, trunk);
            pos = pos.above();
        }
        if pos.y - origin.y >= 3 {
            world.set(pos, trunk.with("leaves", "large").with("stage", "1"));
            world.set(pos.below(), trunk.with("leaves", "large"));
            world.set(pos.up(-2), trunk.with("leaves", "small"));
        }
        true
    }
}

pub(crate) struct Vines;

impl Feature for Vines {
    fn place(&self, world: &mut World, _: &mut WorldgenRandom, origin: BlockPos) -> bool {
        if !world.is_empty(origin) {
            return false;
        }
        let Some(d) = ALL.into_iter().find(|d| *d != Direction::Down && world.get(origin.relative(*d)).can_attach(*d)) else { return false };
        world.set(origin, B.vine.default_state().with(d.name(), "true"));
        true
    }
}

pub(crate) struct VegetationPatch {
    replaceable: BlockSet,
    ground: Arc<StateProvider>,
    vegetation: Arc<PlacedFeature>,
    /// 从空处指向地面（或洞顶）的方向。
    inwards: Direction,
    depth: IntProvider,
    extra_bottom_block_chance: f32,
    vertical_range: i32,
    vegetation_chance: f32,
    xz_radius: IntProvider,
    extra_edge_column_chance: f32,
}

impl VegetationPatch {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        let surface = node.field("surface")?;
        Ok(Self {
            replaceable: l.block_set(node.field("replaceable")?)?,
            ground: l.provider(node.field("ground_state")?)?,
            vegetation: l.placed(node.field("vegetation_feature")?)?,
            inwards: match surface.str()? {
                "floor" => Direction::Down,
                "ceiling" => Direction::Up,
                _ => return Err(surface.wrong("floor 或 ceiling")),
            },
            depth: IntProvider::parse_in(node.field("depth")?, 1, 128)?,
            extra_bottom_block_chance: node.field("extra_bottom_block_chance")?.float()?,
            vertical_range: node.field("vertical_range")?.int_in(1, 256)?,
            vegetation_chance: node.field("vegetation_chance")?.float()?,
            xz_radius: IntProvider::parse(node.field("xz_radius")?)?,
            extra_edge_column_chance: node.field("extra_edge_column_chance")?.float()?,
        })
    }

    fn place_ground(&self, world: &mut World, random: &mut WorldgenRandom, mut pos: BlockPos, depth: i32) -> bool {
        for i in 0..depth {
            let state = self.ground.get(world, random, pos);
            let old = world.get(pos);
            if !state.is(old.block()) {
                if !self.replaceable.has(old) {
                    return i != 0;
                }
                world.set(pos, state);
                pos = pos.relative(self.inwards);
            }
        }
        true
    }

    fn place_patch(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos, x_radius: i32, z_radius: i32) -> JavaSet {
        let (inwards, outwards) = (self.inwards, self.inwards.opposite());
        let mut surface = JavaSet::default();
        for dx in -x_radius..=x_radius {
            for dz in -z_radius..=z_radius {
                let edges = (dx.abs() == x_radius) as i32 + (dz.abs() == z_radius) as i32;
                let chance = self.extra_edge_column_chance;
                if edges == 2 || edges == 1 && (chance == 0.0 || random.next_float() > chance) {
                    continue;
                }
                let mut pos = origin.offset(dx, 0, dz);
                for _ in 0..self.vertical_range {
                    if !world.is_empty(pos) {
                        break;
                    }
                    pos = pos.relative(inwards);
                }
                for _ in 0..self.vertical_range {
                    if world.is_empty(pos) {
                        break;
                    }
                    pos = pos.relative(outwards);
                }
                let ground = pos.relative(inwards);
                if world.is_empty(pos) && world.get(ground).is_face_sturdy(outwards) {
                    let extra = self.extra_bottom_block_chance;
                    let depth = self.depth.sample(random) + (extra > 0.0 && random.next_float() < extra) as i32;
                    if self.place_ground(world, random, ground, depth) {
                        surface.insert(ground);
                    }
                }
            }
        }
        surface
    }
}

impl Feature for VegetationPatch {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let (x_radius, z_radius) = (self.xz_radius.sample(random) + 1, self.xz_radius.sample(random) + 1);
        let surface = self.place_patch(world, random, origin, x_radius, z_radius);
        for pos in surface.iter() {
            if self.vegetation_chance > 0.0 && random.next_float() < self.vegetation_chance {
                self.vegetation.place_in(world, random, pos.relative(self.inwards.opposite()));
            }
        }
        !surface.is_empty()
    }
}

pub(crate) struct BlockBlob {
    state: State,
    can_place_on: BlockPredicate,
}

impl BlockBlob {
    pub fn parse(node: Node, l: &Loader) -> Result<Self, Error> {
        Ok(Self { state: node.field("state")?.state()?, can_place_on: BlockPredicate::parse(node.field("can_place_on")?, l)? })
    }
}

pub(crate) fn dist_sqr(a: BlockPos, b: BlockPos) -> i32 {
    let d = a.sub(b);
    d.x * d.x + d.y * d.y + d.z * d.z
}

impl Feature for BlockBlob {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, mut origin: BlockPos) -> bool {
        let bottom = world.level.min_y() + 3;
        while origin.y > bottom && !self.can_place_on.test(world, origin.below()) {
            origin = origin.below();
        }
        if origin.y <= bottom {
            return false;
        }
        for _ in 0..3 {
            let (x, y, z) = (random.next_int_bounded(2), random.next_int_bounded(2), random.next_int_bounded(2));
            let r = (x + y + z) as f32 * 0.333 + 0.5;
            for pos in between(origin.offset(-x, -y, -z), origin.offset(x, y, z)) {
                if dist_sqr(pos, origin) as f64 <= (r * r) as f64 {
                    world.set(pos, self.state);
                }
            }
            let (x, y, z) = (random.next_int_bounded(2), random.next_int_bounded(2), random.next_int_bounded(2));
            origin = origin.offset(x - 1, -y, z - 1);
        }
        true
    }
}

/// 村庄路边的干草堆、南瓜堆、雪堆这些。
pub(crate) struct BlockPile(Arc<StateProvider>);

impl BlockPile {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self(l.provider(node.field("state_provider")?)?))
    }

    fn try_place(&self, world: &mut World, random: &mut WorldgenRandom, pos: BlockPos) {
        if !world.get(pos).is_air() {
            return;
        }
        let below = world.get(pos.below());
        if if below.is(B.dirt_path) { random.next_boolean() } else { below.is_face_sturdy(Direction::Up) } {
            let state = self.0.get(world, random, pos);
            world.set(pos, state);
        }
    }
}

impl Feature for BlockPile {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        if origin.y < world.level.min_y() + 5 {
            return false;
        }
        let (xr, zr) = (2 + random.next_int_bounded(2), 2 + random.next_int_bounded(2));
        for pos in between(origin.offset(-xr, 0, -zr), origin.offset(xr, 1, zr)) {
            let (xd, zd) = (origin.x - pos.x, origin.z - pos.z);
            let reach = random.next_float() * 10.0 - random.next_float() * 6.0;
            if (xd * xd + zd * zd) as f32 <= reach || random.next_float() < 0.031 {
                self.try_place(world, random, pos);
            }
        }
        true
    }
}

pub(crate) struct Disk {
    state: Arc<StateProvider>,
    target: BlockPredicate,
    radius: IntProvider,
    half_height: i32,
}

impl Disk {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self {
            state: l.provider(node.field("state_provider")?)?,
            target: BlockPredicate::parse(node.field("target")?, l)?,
            radius: IntProvider::parse_in(node.field("radius")?, 0, 8)?,
            half_height: node.field("half_height")?.int_in(0, 4)?,
        })
    }
}

impl Feature for Disk {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let r = self.radius.sample(random);
        let mut placed = false;
        for column in between(origin.offset(-r, 0, -r), origin.offset(r, 0, r)) {
            if dist_sqr(column, origin) > r * r {
                continue;
            }
            for y in (origin.y - self.half_height..=origin.y + self.half_height).rev() {
                let pos = column.with_y(y);
                if self.target.test(world, pos)
                    && let Some(state) = self.state.get_optional(world, random, pos)
                {
                    world.set(pos, state);
                    placed = true;
                }
            }
        }
        placed
    }
}
