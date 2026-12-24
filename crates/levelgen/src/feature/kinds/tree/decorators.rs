// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/treedecorators/*.java
// 改动：一个类一个枚举项；蜂巢里的蜜蜂不放（方块实体），取随机数照样取。

use std::sync::Arc;

use structure::{BlockPos, Direction, Heightmap, Rotation};

use crate::Error;
use crate::feature::blocks::{B, State};
use crate::feature::data::Loader;
use crate::feature::java::JavaSet;
use crate::feature::json::Node;
use crate::feature::kinds::Feature;
use crate::feature::random::WorldgenRandom;
use crate::feature::state_provider::{ALL, StateProvider};
use crate::feature::world::{PosExt, World, between};

pub(super) enum Decorator {
    TrunkVine,
    LeaveVine(f32),
    PaleMoss { leaves: f32, trunk: f32, ground: f32, patch: Option<Arc<dyn Feature>> },
    CreakingHeart(f32),
    Cocoa(f32),
    ShelfMushroom(f32),
    Beehive(f32),
    AlterGround(Arc<StateProvider>),
    AttachedToLeaves { probability: f32, exclusion: [i32; 2], provider: Arc<StateProvider>, empty: i32, directions: Vec<Direction> },
    AttachedToLogs { probability: f32, provider: Arc<StateProvider>, directions: Vec<Direction> },
    PlaceOnGround { tries: i32, radius: i32, height: i32, provider: Arc<StateProvider> },
}

/// 一次装饰：树的各部分按高度排好（`TreeDecorator.Context`）。
struct Context<'c, 'd> {
    world: &'c mut World<'d>,
    random: &'c mut WorldgenRandom,
    logs: Vec<BlockPos>,
    leaves: Vec<BlockPos>,
    roots: Vec<BlockPos>,
    placed: JavaSet,
}

/// 依次过一遍装饰，返回放过的位置。`sets` 依次是树干、树叶、树根。
pub(super) fn decorate(decorators: &[Decorator], world: &mut World, random: &mut WorldgenRandom, sets: [&JavaSet; 3]) -> JavaSet {
    if decorators.is_empty() {
        return JavaSet::default();
    }
    let [logs, leaves, roots] = sets.map(|set| {
        let mut list: Vec<BlockPos> = set.iter().collect();
        list.sort_by_key(|p| p.y);
        list
    });
    let mut c = Context { world, random, logs, leaves, roots, placed: JavaSet::default() };
    decorators.iter().for_each(|d| d.place(&mut c));
    c.placed
}

impl Context<'_, '_> {
    fn is_air(&self, pos: BlockPos) -> bool {
        self.world.is_empty(pos)
    }

    fn set(&mut self, pos: BlockPos, state: State) {
        self.placed.insert(pos);
        self.world.set(pos, state);
    }

    fn vine(&mut self, pos: BlockPos, side: Direction) {
        self.set(pos, B.vine.default_state().with_flag(side.name(), true));
    }

    /// `getLowestTrunkOrRootOfTree`：最底下那一层所在的列表，不只含最底下的。
    fn lowest(&self) -> Vec<BlockPos> {
        match (self.roots.first(), self.logs.first()) {
            (None, _) => self.logs.clone(),
            (Some(root), Some(log)) if root.y == log.y => [&self.logs[..], &self.roots].concat(),
            _ => self.roots.clone(),
        }
    }
}

/// 西、东、北、南：先放哪边的次序。
const VINE_SIDES: [Direction; 4] = [Direction::West, Direction::East, Direction::North, Direction::South];

impl Decorator {
    pub fn parse_list<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Vec<Self>, Error> {
        node.list()?.map(|n| Self::parse(n, l)).collect()
    }

    fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        let float = |name: &str| node.field(name)?.float();
        let provider = |name: &str| l.provider(node.field(name)?);
        let directions = || {
            let list = node.field("directions")?;
            let directions = list.directions()?;
            if directions.is_empty() { Err(list.error("directions 是空的")) } else { Ok(directions) }
        };
        let positive = |name: &str, default: i32, low: i32| node.get(name).map_or(Ok(default), |n| n.int_in(low, i32::MAX));
        Ok(match node.kind()? {
            "trunk_vine" => Self::TrunkVine,
            "leave_vine" => Self::LeaveVine(float("probability")?),
            "pale_moss" => Self::PaleMoss {
                leaves: float("leaves_probability")?,
                trunk: float("trunk_probability")?,
                ground: float("ground_probability")?,
                // 原版写死用这个地物，数据里没有就不放
                patch: l.known_feature("minecraft:pale_moss_patch", node.path)?,
            },
            "creaking_heart" => Self::CreakingHeart(float("probability")?),
            "cocoa" => Self::Cocoa(float("probability")?),
            "shelf_mushroom" => Self::ShelfMushroom(float("probability")?),
            "beehive" => Self::Beehive(float("probability")?),
            "alter_ground" => Self::AlterGround(provider("provider")?),
            "attached_to_leaves" => Self::AttachedToLeaves {
                probability: float("probability")?,
                exclusion: [node.field("exclusion_radius_xz")?.int_in(0, 16)?, node.field("exclusion_radius_y")?.int_in(0, 16)?],
                provider: provider("block_provider")?,
                empty: node.field("required_empty_blocks")?.int_in(1, 16)?,
                directions: directions()?,
            },
            "attached_to_logs" => {
                Self::AttachedToLogs { probability: float("probability")?, provider: provider("block_provider")?, directions: directions()? }
            }
            "place_on_ground" => Self::PlaceOnGround {
                tries: positive("tries", 128, 1)?,
                radius: positive("radius", 2, 0)?,
                height: positive("height", 1, 0)?,
                provider: provider("block_state_provider")?,
            },
            _ => return Err(node.unknown("树的装饰")),
        })
    }

    fn place(&self, c: &mut Context) {
        match self {
            Self::TrunkVine => {
                for pos in c.logs.clone() {
                    for side in VINE_SIDES {
                        if c.random.next_int_bounded(3) > 0 && c.is_air(pos.relative(side)) {
                            c.vine(pos.relative(side), side.opposite());
                        }
                    }
                }
            }
            Self::LeaveVine(probability) => {
                for pos in c.leaves.clone() {
                    for side in VINE_SIDES {
                        if c.random.next_float() < *probability && c.is_air(pos.relative(side)) {
                            hang_vine(c, pos.relative(side), side.opposite());
                        }
                    }
                }
            }
            Self::PaleMoss { leaves, trunk, ground, patch } => {
                let mut logs = c.logs.clone();
                c.random.shuffle(&mut logs);
                // 一样低的取洗牌后靠前的
                let Some(origin) = logs.into_iter().min_by_key(|p| p.y) else { return };
                if c.random.next_float() < *ground
                    && let Some(patch) = patch
                {
                    patch.place(c.world, c.random, origin.above());
                }
                for (list, chance) in [(c.logs.clone(), *trunk), (c.leaves.clone(), *leaves)] {
                    for pos in list {
                        if c.random.next_float() < chance && c.is_air(pos.below()) {
                            hang_moss(c, pos.below());
                        }
                    }
                }
            }
            Self::CreakingHeart(probability) => {
                if c.logs.is_empty() || c.random.next_float() >= *probability {
                    return;
                }
                let mut logs = c.logs.clone();
                c.random.shuffle(&mut logs);
                let inside = |p: &BlockPos| ALL.iter().all(|d| c.world.data.tags.logs.has(c.world.get(p.relative(*d))));
                if let Some(pos) = logs.into_iter().find(inside) {
                    c.set(pos, B.creaking_heart.default_state().with("creaking_heart_state", "dormant").with_flag("natural", true));
                }
            }
            Self::Cocoa(probability) => cocoa(c, *probability),
            Self::ShelfMushroom(probability) => shelf_mushroom(c, *probability),
            Self::Beehive(probability) => beehive(c, *probability),
            Self::AlterGround(provider) => alter_ground(c, provider),
            Self::AttachedToLeaves { probability, exclusion: [xz, y], provider, empty, directions } => {
                let mut taken = JavaSet::default();
                let mut leaves = c.leaves.clone();
                c.random.shuffle(&mut leaves);
                for leaf in leaves {
                    let d = c.random.pick(directions);
                    let pos = leaf.relative(d);
                    if !taken.contains(pos) && c.random.next_float() < *probability && (1..=*empty).all(|i| c.is_air(leaf.step(d, i))) {
                        for near in between(pos.offset(-xz, -y, -xz), pos.offset(*xz, *y, *xz)) {
                            taken.insert(near);
                        }
                        let state = provider.get(c.world, c.random, pos);
                        c.set(pos, state);
                    }
                }
            }
            Self::AttachedToLogs { probability, provider, directions } => {
                let mut logs = c.logs.clone();
                c.random.shuffle(&mut logs);
                for log in logs {
                    let pos = log.relative(c.random.pick(directions));
                    if c.random.next_float() <= *probability && c.is_air(pos) {
                        let state = provider.get(c.world, c.random, pos);
                        c.set(pos, state);
                    }
                }
            }
            Self::PlaceOnGround { tries, radius, height, provider } => place_on_ground(c, *tries, *radius, *height, provider),
        }
    }
}

fn hang_vine(c: &mut Context, mut pos: BlockPos, side: Direction) {
    c.vine(pos, side);
    for _ in 0..4 {
        pos = pos.below();
        if !c.is_air(pos) {
            break;
        }
        c.vine(pos, side);
    }
}

fn hang_moss(c: &mut Context, mut pos: BlockPos) {
    let moss = B.pale_hanging_moss.default_state();
    while c.is_air(pos.below()) && c.random.next_float() >= 0.5 {
        c.set(pos, moss.with_flag("tip", false));
        pos = pos.below();
    }
    c.set(pos, moss.with_flag("tip", true));
}

fn cocoa(c: &mut Context, probability: f32) {
    if c.random.next_float() >= probability {
        return;
    }
    let logs = c.logs.clone();
    for pos in logs.iter().filter(|p| p.y - logs[0].y <= 2) {
        for d in Direction::HORIZONTAL {
            if c.random.next_float() <= 0.25 && c.is_air(pos.relative(d.opposite())) {
                let age = c.random.next_int_bounded(3);
                c.set(pos.relative(d.opposite()), B.cocoa.default_state().with_int("age", age).with("facing", d.name()));
            }
        }
    }
}

fn beehive(c: &mut Context, probability: f32) {
    let (Some(lowest), Some(highest)) = (c.logs.first().copied(), c.logs.last().copied()) else { return };
    if c.random.next_float() >= probability {
        return;
    }
    let y = match c.leaves.first() {
        Some(leaf) => (leaf.y - 1).max(lowest.y + 1),
        None => (lowest.y + 1 + c.random.next_int_bounded(3)).min(highest.y),
    };
    // 蜂巢朝南，不放在树干北边
    let sides = [Direction::East, Direction::South, Direction::West];
    let mut places: Vec<BlockPos> = c.logs.iter().filter(|p| p.y == y).flat_map(|p| sides.map(|d| p.relative(d))).collect();
    if places.is_empty() {
        return;
    }
    c.random.shuffle(&mut places);
    if let Some(pos) = places.into_iter().find(|p| c.is_air(*p) && c.is_air(p.relative(Direction::South))) {
        c.set(pos, B.bee_nest.default_state().with("facing", "south"));
        // 蜜蜂在蜂巢里待了多久
        for _ in 0..2 + c.random.next_int_bounded(2) {
            c.random.next_int_bounded(599);
        }
    }
}

fn alter_ground(c: &mut Context, provider: &StateProvider) {
    let lowest = c.lowest();
    let Some(y) = lowest.first().map(|p| p.y) else { return };
    for pos in lowest.into_iter().filter(|p| p.y == y) {
        for (x, z) in [(-1, -1), (2, -1), (-1, 2), (2, 2)] {
            alter_circle(c, provider, pos.offset(x, 0, z));
        }
        for _ in 0..5 {
            let at = c.random.next_int_bounded(64);
            let (x, z) = (at % 8, at / 8);
            if x == 0 || x == 7 || z == 0 || z == 7 {
                alter_circle(c, provider, pos.offset(x - 3, 0, z - 3));
            }
        }
    }
}

fn alter_circle(c: &mut Context, provider: &StateProvider, center: BlockPos) {
    for x in -2i32..=2 {
        for z in (-2i32..=2).filter(|z| x.abs() != 2 || z.abs() != 2) {
            for y in (-3..=2).rev() {
                let pos = center.offset(x, y, z);
                if let Some(state) = provider.get_optional(c.world, c.random, pos) {
                    c.set(pos, state);
                    break;
                }
                if y < 0 && !c.is_air(pos) {
                    break;
                }
            }
        }
    }
}

fn place_on_ground(c: &mut Context, tries: i32, radius: i32, height: i32, provider: &StateProvider) {
    let lowest = c.lowest();
    let Some(y) = lowest.first().map(|p| p.y) else { return };
    let bottom = || lowest.iter().filter(|p| p.y == y);
    let ends = |v: fn(&BlockPos) -> i32| (bottom().map(v).min().unwrap() - radius, bottom().map(v).max().unwrap() + radius);
    let (xs, zs) = (ends(|p| p.x), ends(|p| p.z));
    for _ in 0..tries {
        let x = c.random.between_inclusive(xs.0, xs.1);
        let y = c.random.between_inclusive(y - height, y + height);
        let z = c.random.between_inclusive(zs.0, zs.1);
        let (pos, above) = (BlockPos::new(x, y, z), BlockPos::new(x, y + 1, z));
        let state = c.world.get(above);
        if (state.is_air() || state.is(B.vine))
            && c.world.get(pos).is_solid_render()
            && c.world.surface(Heightmap::MotionBlockingNoLeaves, x, z) <= above.y
        {
            let state = provider.get(c.world, c.random, above);
            c.set(above, state);
        }
    }
}

fn shelf_mushroom(c: &mut Context, probability: f32) {
    if c.random.next_float() >= probability {
        return;
    }
    let logs = c.logs.clone();
    let (Some(first), Some(last)) = (logs.first(), logs.last()) else { return };
    if first.y == last.y {
        // 倒木：长在两侧，左右不挨着别的层架菇
        let sides = if first.x != last.x { [Direction::North, Direction::South] } else { [Direction::East, Direction::West] };
        for log in &logs {
            for d in sides {
                if c.random.next_float() > 0.25 {
                    continue;
                }
                let pos = log.relative(d);
                if fits_mushroom(c, pos) && !beside_mushroom(c, pos) && !beside_mushroom(c, *log) {
                    set_mushroom(c, pos, d);
                }
            }
        }
        return;
    }
    let d = c.random.horizontal();
    let sides = [d, d.rotate(Rotation::Clockwise90)];
    for log in logs.iter().filter(|p| (1..=4).contains(&(p.y - first.y))) {
        for d in sides {
            let pos = log.relative(d);
            if c.random.next_float() <= 0.25 && fits_mushroom(c, pos) && !c.world.get(pos.below()).is(B.shelf_mushroom) {
                set_mushroom(c, pos, d);
                break;
            }
        }
    }
}

fn set_mushroom(c: &mut Context, pos: BlockPos, facing: Direction) {
    let age = c.random.next_int_bounded(2);
    c.set(pos, B.shelf_mushroom.default_state().with_int("age", age).with("facing", facing.name()));
}

fn beside_mushroom(c: &Context, pos: BlockPos) -> bool {
    Direction::HORIZONTAL.iter().any(|d| c.world.get(pos.relative(*d)).is(B.shelf_mushroom))
}

/// 能被替换，自己和四周都不是水。
fn fits_mushroom(c: &Context, pos: BlockPos) -> bool {
    let water = |p: BlockPos| c.world.get(p).is(B.water);
    c.world.get(pos).can_be_replaced() && !water(pos) && !Direction::HORIZONTAL.iter().any(|d| water(pos.relative(*d)))
}
