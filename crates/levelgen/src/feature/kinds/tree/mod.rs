// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/{TreeFeature,FallenTreeFeature}.java、featuresize/*.java、rootplacers/*.java
// 改动：不登记后处理。

mod decorators;
mod foliage;
mod trunk;

use std::sync::Arc;

use structure::{BlockPos, BoundingBox, Direction};

use self::decorators::{Decorator, decorate};
use self::foliage::Foliage;
use self::trunk::Trunk;
use super::Feature;
use crate::Error;
use crate::feature::blocks::{B, State};
use crate::feature::data::{BlockSet, Loader};
use crate::feature::edge::{Shape, update_shape_at_edge};
use crate::feature::java::JavaSet;
use crate::feature::json::Node;
use crate::feature::providers::IntProvider;
use crate::feature::random::WorldgenRandom;
use crate::feature::state_provider::{ALL, StateProvider};
use crate::feature::world::{PosExt, World};

pub(crate) struct Tree {
    trunk_provider: Arc<StateProvider>,
    trunk: Trunk,
    foliage_provider: Arc<StateProvider>,
    foliage: Foliage,
    roots: Option<MangroveRoots>,
    size: Size,
    decorators: Vec<Decorator>,
    ignore_vines: bool,
    below_trunk_provider: Arc<StateProvider>,
}

/// 一棵正在长的树：世界、随机数和放过的位置。
struct Growing<'t, 'w, 'd> {
    tree: &'t Tree,
    world: &'w mut World<'d>,
    random: &'w mut WorldgenRandom,
    roots: JavaSet,
    trunks: JavaSet,
    foliage: JavaSet,
}

/// 树叶围着哪里长（`FoliageAttachment`）；`foliageHeightOffset` 在原版里总是 0。
#[derive(Clone, Copy)]
struct Attachment {
    pos: BlockPos,
    radius_offset: i32,
    double_trunk: bool,
}

impl Attachment {
    fn new(pos: BlockPos) -> Self {
        Self { pos, radius_offset: 0, double_trunk: false }
    }
}

fn valid_tree_pos(world: &World, pos: BlockPos) -> bool {
    let state = world.get(pos);
    state.is_air() || world.data.tags.replaceable_by_trees.has(state)
}

fn along_axis(state: State, d: Direction) -> State {
    let axis = match d {
        Direction::Down | Direction::Up => "y",
        Direction::North | Direction::South => "z",
        Direction::West | Direction::East => "x",
    };
    state.try_with("axis", axis).unwrap_or(state)
}

impl Growing<'_, '_, '_> {
    /// `TrunkPlacer.validTreePos`：有的树干还能穿过别的方块。
    fn valid_for_log(&self, pos: BlockPos) -> bool {
        valid_tree_pos(self.world, pos) || self.tree.trunk.can_grow_through(self.world.get(pos))
    }

    fn is_free(&self, pos: BlockPos) -> bool {
        self.valid_for_log(pos) || self.world.data.tags.logs.has(self.world.get(pos))
    }

    fn place_log_with(&mut self, pos: BlockPos, change: impl FnOnce(State) -> State) -> bool {
        if !self.valid_for_log(pos) {
            return false;
        }
        let state = change(self.tree.trunk_provider.get(self.world, self.random, pos));
        self.trunks.insert(pos);
        self.world.set(pos, state);
        true
    }

    fn place_log(&mut self, pos: BlockPos) -> bool {
        self.place_log_with(pos, |s| s)
    }

    fn place_below_trunk(&mut self, pos: BlockPos) {
        if let Some(state) = self.tree.below_trunk_provider.get_optional(self.world, self.random, pos) {
            self.trunks.insert(pos);
            self.world.set(pos, state);
        }
    }

    fn set_foliage(&mut self, pos: BlockPos, state: State) {
        self.foliage.insert(pos);
        self.world.set(pos, state);
    }

    fn try_place_leaf(&mut self, pos: BlockPos) -> bool {
        if self.world.get(pos).flag("persistent") || !valid_tree_pos(self.world, pos) {
            return false;
        }
        let state = self.tree.foliage_provider.get(self.world, self.random, pos);
        let fluid = self.world.get(pos).fluid();
        self.set_foliage(pos, waterlogged(state, fluid.water && fluid.source));
        true
    }

    /// `doPlace`：树根、树干、树叶。
    fn grow(&mut self, origin: BlockPos) -> bool {
        let tree = self.tree;
        let height = tree.trunk.height(self.random);
        let foliage_height = tree.foliage.height(self.random, height);
        let radius = tree.foliage.radius(self.random, height - foliage_height);
        let trunk_origin = tree.roots.as_ref().map_or(origin, |r| origin.up(r.trunk_offset_y.sample(self.random)));
        let bottom = origin.y.min(trunk_origin.y);
        let top = origin.y.max(trunk_origin.y) + height + 1;
        let (min_y, max_y) = (self.world.level.min_y(), self.world.level.min_y() + self.world.level.height() - 1);
        if bottom < min_y + 1 || top > max_y + 1 {
            return false;
        }
        let clipped = self.max_free_height(height, trunk_origin);
        if clipped < height && tree.size.min_clipped.is_none_or(|min| clipped < min) {
            return false;
        }
        if let Some(roots) = &tree.roots
            && !roots.place(self, origin, trunk_origin)
        {
            return false;
        }
        for attachment in tree.trunk.place(self, clipped, trunk_origin) {
            tree.foliage.place(self, attachment, foliage_height, radius);
        }
        true
    }

    fn max_free_height(&self, height: i32, pos: BlockPos) -> i32 {
        for y in 0..=height + 1 {
            let r = self.tree.size.at(height, y);
            for x in -r..=r {
                for z in -r..=r {
                    let p = pos.offset(x, y, z);
                    if !self.is_free(p) || !self.tree.ignore_vines && self.world.get(p).is(B.vine) {
                        return y - 2;
                    }
                }
            }
        }
        height
    }
}

fn waterlogged(state: State, water: bool) -> State {
    if state.get("waterlogged").is_some() { state.with_flag("waterlogged", water) } else { state }
}

/// 从下往上每一层要空出多宽（`FeatureSize`）。两层的当成 `upper_limit` 是 0 的三层。
struct Size {
    min_clipped: Option<i32>,
    limit: i32,
    upper_limit: i32,
    lower: i32,
    middle: i32,
    upper: i32,
}

impl Size {
    fn parse(node: Node) -> Result<Self, Error> {
        let min_clipped = node.get("min_clipped_height").map(|n| n.int_in(0, 80)).transpose()?;
        let size = |name: &str, default: i32| match node.get(name) {
            Some(n) => n.int_in(0, 16),
            None => Ok(default),
        };
        let limit = |name: &str| node.get(name).map_or(Ok(1), |n| n.int_in(0, 81));
        Ok(match node.kind()? {
            "two_layers_feature_size" => {
                let upper = size("upper_size", 1)?;
                Self { min_clipped, limit: limit("limit")?, upper_limit: 0, lower: size("lower_size", 0)?, middle: upper, upper }
            }
            "three_layers_feature_size" => Self {
                min_clipped,
                limit: limit("limit")?,
                upper_limit: limit("upper_limit")?,
                lower: size("lower_size", 0)?,
                middle: size("middle_size", 1)?,
                upper: size("upper_size", 1)?,
            },
            _ => return Err(node.unknown("树的大小")),
        })
    }

    fn at(&self, height: i32, y: i32) -> i32 {
        if y < self.limit {
            self.lower
        } else if y >= height - self.upper_limit {
            self.upper
        } else {
            self.middle
        }
    }
}

/// 红树的根（`MangroveRootPlacer`）。
struct MangroveRoots {
    trunk_offset_y: IntProvider,
    provider: Arc<StateProvider>,
    above: Option<(Arc<StateProvider>, f32)>,
    can_grow_through: BlockSet,
    muddy_in: BlockSet,
    muddy_provider: Arc<StateProvider>,
    max_width: i32,
    max_length: i32,
    skew_chance: f32,
}

impl MangroveRoots {
    fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        if node.kind()? != "mangrove_root_placer" {
            return Err(node.unknown("树根"));
        }
        let above = match node.get("above_root_placement") {
            Some(n) => Some((l.provider(n.field("above_root_provider")?)?, n.field("above_root_placement_chance")?.float()?)),
            None => None,
        };
        let m = node.field("mangrove_root_placement")?;
        Ok(Self {
            trunk_offset_y: IntProvider::parse(node.field("trunk_offset_y")?)?,
            provider: l.provider(node.field("root_provider")?)?,
            above,
            can_grow_through: l.block_set(m.field("can_grow_through")?)?,
            muddy_in: l.block_set(m.field("muddy_roots_in")?)?,
            muddy_provider: l.provider(m.field("muddy_roots_provider")?)?,
            max_width: m.field("max_root_width")?.int_in(1, 12)?,
            max_length: m.field("max_root_length")?.int_in(1, 64)?,
            skew_chance: m.field("random_skew_chance")?.float()?,
        })
    }

    fn can_place(&self, g: &Growing, pos: BlockPos) -> bool {
        valid_tree_pos(g.world, pos) || self.can_grow_through.has(g.world.get(pos))
    }

    fn place(&self, g: &mut Growing, origin: BlockPos, trunk_origin: BlockPos) -> bool {
        if !(origin.y..trunk_origin.y).all(|y| self.can_place(g, origin.with_y(y))) {
            return false;
        }
        let mut positions = vec![trunk_origin.below()];
        for d in Direction::HORIZONTAL {
            let start = trunk_origin.relative(d);
            let mut side = Vec::new();
            if !self.simulate(g, start, d, trunk_origin, &mut side, 0) {
                return false;
            }
            positions.append(&mut side);
            positions.push(start);
        }
        for pos in positions {
            self.place_root(g, pos);
        }
        true
    }

    fn simulate(&self, g: &mut Growing, pos: BlockPos, d: Direction, root: BlockPos, out: &mut Vec<BlockPos>, layer: i32) -> bool {
        if layer == self.max_length || out.len() as i32 > self.max_length {
            return false;
        }
        for next in self.potential(pos, d, g.random, root).into_iter().flatten() {
            if self.can_place(g, next) {
                out.push(next);
                if !self.simulate(g, next, d, root, out, layer + 1) {
                    return false;
                }
            }
        }
        true
    }

    /// 从 `pos` 接着往哪几格长。
    fn potential(&self, pos: BlockPos, d: Direction, random: &mut WorldgenRandom, root: BlockPos) -> [Option<BlockPos>; 2] {
        let (below, beside) = (pos.below(), pos.relative(d));
        let width = manhattan(pos, root);
        if width > self.max_width {
            [Some(below), None]
        } else if width > self.max_width - 3 {
            [Some(below), (random.next_float() < self.skew_chance).then(|| beside.below())]
        } else if random.next_float() < self.skew_chance {
            [Some(below), None]
        } else {
            [Some(if random.next_boolean() { beside } else { below }), None]
        }
    }

    fn place_root(&self, g: &mut Growing, pos: BlockPos) {
        if self.muddy_in.has(g.world.get(pos)) {
            return self.set(g, pos, &self.muddy_provider);
        }
        if !self.can_place(g, pos) {
            return;
        }
        self.set(g, pos, &self.provider);
        if let Some((provider, chance)) = &self.above {
            let above = pos.above();
            if g.random.next_float() < *chance && g.world.is_empty(above) {
                self.set(g, above, provider);
            }
        }
    }

    fn set(&self, g: &mut Growing, pos: BlockPos, provider: &StateProvider) {
        let state = provider.get(g.world, g.random, pos);
        let water = g.world.is_water_at(pos);
        g.roots.insert(pos);
        g.world.set(pos, waterlogged(state, water));
    }
}

fn manhattan(a: BlockPos, b: BlockPos) -> i32 {
    (a.x - b.x).abs() + (a.y - b.y).abs() + (a.z - b.z).abs()
}

impl Tree {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self {
            trunk_provider: l.provider(node.field("trunk_provider")?)?,
            trunk: Trunk::parse(node.field("trunk_placer")?, l)?,
            foliage_provider: l.provider(node.field("foliage_provider")?)?,
            foliage: Foliage::parse(node.field("foliage_placer")?)?,
            roots: node.get("root_placer").map(|n| MangroveRoots::parse(n, l)).transpose()?,
            size: Size::parse(node.field("minimum_size")?)?,
            decorators: Decorator::parse_list(node.field("decorators")?, l)?,
            ignore_vines: node.get("ignore_vines").is_some_and(|n| n.value == true),
            below_trunk_provider: l.provider(node.field("below_trunk_provider")?)?,
        })
    }
}

/// 离最近的树干有几格；树叶以外、又不挡枯萎的方块没有这个数。
fn leaf_distance(world: &World, state: State) -> Option<i32> {
    if world.data.tags.prevents_nearby_leaf_decay.has(state) { Some(0) } else { state.int("distance") }
}

/// 从树干往外算每片树叶的 `distance`，返回这棵树占的格子。
fn update_leaves(world: &mut World, bounds: BoundingBox, trunks: &JavaSet, others: [&JavaSet; 2]) -> Shape {
    let mut shape = Shape::new(bounds);
    others.into_iter().flat_map(JavaSet::iter).for_each(|p| shape.fill(p));
    let mut to_check: [JavaSet; 7] = Default::default();
    to_check[0].extend(trunks);
    let mut smallest = 0;
    while smallest < 7 {
        let Some(pos) = to_check[smallest].pop_first() else {
            smallest += 1;
            continue;
        };
        if smallest != 0 {
            let state = world.get(pos);
            world.set(pos, state.with_int("distance", smallest as i32));
        }
        shape.fill(pos);
        for d in ALL {
            let near = pos.relative(d);
            if !bounds.contains(near) || shape.is_full(near) {
                continue;
            }
            if let Some(distance) = leaf_distance(world, world.get(near)) {
                let new = (distance as usize).min(smallest + 1);
                if new < 7 {
                    to_check[new].insert(near);
                    smallest = smallest.min(new);
                }
            }
        }
    }
    shape
}

impl Feature for Tree {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let sets = JavaSet::default;
        let mut g = Growing { tree: self, world, random, roots: sets(), trunks: sets(), foliage: sets() };
        let grown = g.grow(origin);
        let Growing { world, random, roots, trunks, foliage, .. } = g;
        if !grown || trunks.is_empty() && foliage.is_empty() {
            return false;
        }
        let decorations = decorate(&self.decorators, world, random, [&trunks, &foliage, &roots]);
        let mut all = [&roots, &trunks, &foliage, &decorations].into_iter().flat_map(JavaSet::iter);
        let Some(first) = all.next() else { return false };
        let bounds = all.fold(BoundingBox::from_corners(first, first), |b, p| b.union(&BoundingBox::from_corners(p, p)));
        let shape = update_leaves(world, bounds, &trunks, [&decorations, &roots]);
        update_shape_at_edge(world, &shape);
        true
    }
}

/// 倒木：一截树桩，旁边躺一段原木。
pub(crate) struct FallenTree {
    trunk_provider: Arc<StateProvider>,
    log_length: IntProvider,
    stump_decorators: Vec<Decorator>,
    log_decorators: Vec<Decorator>,
}

impl FallenTree {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self {
            trunk_provider: l.provider(node.field("trunk_provider")?)?,
            log_length: IntProvider::parse_in(node.field("log_length")?, 0, 16)?,
            stump_decorators: Decorator::parse_list(node.field("stump_decorators")?, l)?,
            log_decorators: Decorator::parse_list(node.field("log_decorators")?, l)?,
        })
    }

    fn place_log(&self, world: &mut World, random: &mut WorldgenRandom, pos: BlockPos, along: Option<Direction>) {
        let state = self.trunk_provider.get(world, random, pos);
        world.set(pos, along.map_or(state, |d| along_axis(state, d)));
    }

    /// 整段能不能躺下：都是空地，悬空不能连着超过两格。
    fn can_place(world: &World, start: BlockPos, d: Direction, length: i32) -> bool {
        let mut gap = 0;
        (0..length).map(|i| start.step(d, i)).all(|pos| {
            gap = if over_solid_ground(world, pos) { 0 } else { gap + 1 };
            valid_tree_pos(world, pos) && gap <= 2
        })
    }
}

fn over_solid_ground(world: &World, pos: BlockPos) -> bool {
    world.get(pos.below()).is_face_sturdy(Direction::Up)
}

impl Feature for FallenTree {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let none = JavaSet::default();
        let logs = |positions: &mut dyn Iterator<Item = BlockPos>| {
            let mut set = JavaSet::default();
            positions.for_each(|p| {
                set.insert(p);
            });
            set
        };
        self.place_log(world, random, origin, None);
        decorate(&self.stump_decorators, world, random, [&logs(&mut std::iter::once(origin)), &none, &none]);
        let d = random.horizontal();
        let length = self.log_length.sample(random) - 2;
        let mut start = origin.step(d, 2 + random.next_int_bounded(2)).above();
        for _ in 0..6 {
            if valid_tree_pos(world, start) && over_solid_ground(world, start) {
                break;
            }
            start = start.below();
        }
        if Self::can_place(world, start, d, length) {
            let positions = (0..length).map(|i| start.step(d, i));
            for pos in positions.clone() {
                self.place_log(world, random, pos, Some(d));
            }
            decorate(&self.log_decorators, world, random, [&logs(&mut positions.into_iter()), &none, &none]);
        }
        true
    }
}
