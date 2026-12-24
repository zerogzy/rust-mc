// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/foliageplacers/*.java
// 改动：一个类一个枚举项；`foliageHeightOffset` 总是 0，没有写。

use structure::{BlockPos, Direction};

use super::{Attachment, Growing, along_axis, manhattan};
use crate::Error;
use crate::feature::json::Node;
use crate::feature::providers::IntProvider;
use crate::feature::random::WorldgenRandom;
use crate::feature::world::PosExt;

pub(super) struct Foliage {
    radius: IntProvider,
    offset: IntProvider,
    kind: Kind,
}

enum Kind {
    Blob(i32),
    Bush(i32),
    Fancy(i32),
    MegaJungle(i32),
    Acacia,
    DarkOak,
    Spruce { trunk_height: IntProvider },
    Pine { height: IntProvider },
    MegaPine { crown_height: IntProvider },
    RandomSpread { height: IntProvider, attempts: i32 },
    Cherry { height: IntProvider, wide_bottom_hole: f32, corner_hole: f32, hanging: f32, hanging_extension: f32 },
    Poplar { height: IntProvider, side_hole: f32 },
}

/// 一层树叶。
#[derive(Clone, Copy)]
struct Row {
    origin: BlockPos,
    radius: i32,
    y: i32,
    double_trunk: bool,
}

impl Row {
    fn new(a: Attachment, origin: BlockPos, radius: i32, y: i32) -> Self {
        Self { origin, radius, y, double_trunk: a.double_trunk }
    }

    /// 这一层的每一格，x 在外、z 在内；两格粗的树干往正方向多一格。
    fn cells(self) -> impl Iterator<Item = (i32, i32)> {
        let end = self.radius + self.double_trunk as i32;
        (-self.radius..=end).flat_map(move |x| (-self.radius..=end).map(move |z| (x, z)))
    }
}

impl Foliage {
    pub fn parse(node: Node) -> Result<Self, Error> {
        let int = |name: &str, low, high| IntProvider::parse_in(node.field(name)?, low, high);
        let height = || node.field("height")?.int_in(0, 16);
        let float = |name: &str| node.field(name)?.float();
        let kind = match node.kind()? {
            "blob_foliage_placer" => Kind::Blob(height()?),
            "bush_foliage_placer" => Kind::Bush(height()?),
            "fancy_foliage_placer" => Kind::Fancy(height()?),
            "jungle_foliage_placer" => Kind::MegaJungle(height()?),
            "acacia_foliage_placer" => Kind::Acacia,
            "dark_oak_foliage_placer" => Kind::DarkOak,
            "spruce_foliage_placer" => Kind::Spruce { trunk_height: int("trunk_height", 0, 24)? },
            "pine_foliage_placer" => Kind::Pine { height: int("height", 0, 24)? },
            "mega_pine_foliage_placer" => Kind::MegaPine { crown_height: int("crown_height", 0, 24)? },
            "random_spread_foliage_placer" => {
                Kind::RandomSpread { height: int("foliage_height", 1, 512)?, attempts: node.field("leaf_placement_attempts")?.int_in(0, 256)? }
            }
            "cherry_foliage_placer" => Kind::Cherry {
                height: int("height", 4, 16)?,
                wide_bottom_hole: float("wide_bottom_layer_hole_chance")?,
                corner_hole: float("corner_hole_chance")?,
                hanging: float("hanging_leaves_chance")?,
                hanging_extension: float("hanging_leaves_extension_chance")?,
            },
            "poplar_foliage_placer" => Kind::Poplar { height: int("height", 5, 16)?, side_hole: float("side_hole_chance")? },
            _ => return Err(node.unknown("树叶")),
        };
        Ok(Self { radius: int("radius", 0, 16)?, offset: int("offset", 0, 16)?, kind })
    }

    pub fn height(&self, random: &mut WorldgenRandom, tree_height: i32) -> i32 {
        match &self.kind {
            Kind::Blob(h) | Kind::Bush(h) | Kind::Fancy(h) | Kind::MegaJungle(h) => *h,
            Kind::Acacia => 0,
            Kind::DarkOak => 4,
            Kind::Spruce { trunk_height } => (tree_height - trunk_height.sample(random)).max(4),
            Kind::Pine { height: h }
            | Kind::MegaPine { crown_height: h }
            | Kind::RandomSpread { height: h, .. }
            | Kind::Cherry { height: h, .. }
            | Kind::Poplar { height: h, .. } => h.sample(random),
        }
    }

    pub fn radius(&self, random: &mut WorldgenRandom, trunk_height: i32) -> i32 {
        let radius = self.radius.sample(random);
        match self.kind {
            Kind::Pine { .. } => radius + random.next_int_bounded((trunk_height + 1).max(1)),
            _ => radius,
        }
    }

    /// `createFoliage`。
    pub fn place(&self, g: &mut Growing, a: Attachment, height: i32, leaf_radius: i32) {
        let offset = self.offset.sample(g.random);
        let raised = a.pos.up(offset);
        let radius = leaf_radius + a.radius_offset;
        match &self.kind {
            Kind::Blob(_) => {
                for y in (offset - height..=offset).rev() {
                    self.row(g, Row::new(a, a.pos, (radius - 1 - y / 2).max(0), y));
                }
            }
            Kind::Bush(_) => {
                for y in (offset - height..=offset).rev() {
                    self.row(g, Row::new(a, a.pos, radius - 1 - y, y));
                }
            }
            Kind::Fancy(_) => {
                for y in (offset - height..=offset).rev() {
                    let middle = y != offset && y != offset - height;
                    self.row(g, Row::new(a, a.pos, leaf_radius + middle as i32, y));
                }
            }
            Kind::MegaJungle(_) => {
                let height = if a.double_trunk { height } else { 1 + g.random.next_int_bounded(2) };
                for y in (offset - height..=offset).rev() {
                    self.row(g, Row::new(a, a.pos, radius + 1 - y, y));
                }
            }
            Kind::Acacia => {
                self.row(g, Row::new(a, raised, radius, -1 - height));
                self.row(g, Row::new(a, raised, leaf_radius - 1, -height));
                self.row(g, Row::new(a, raised, radius - 1, 0));
            }
            Kind::DarkOak => {
                self.row(g, Row::new(a, raised, leaf_radius + 2, -1));
                if a.double_trunk {
                    self.row(g, Row::new(a, raised, leaf_radius + 3, 0));
                    self.row(g, Row::new(a, raised, leaf_radius + 2, 1));
                    if g.random.next_boolean() {
                        self.row(g, Row::new(a, raised, leaf_radius, 2));
                    }
                } else {
                    self.row(g, Row::new(a, raised, leaf_radius + 1, 0));
                }
            }
            Kind::Spruce { .. } => {
                let mut current = g.random.next_int_bounded(2);
                let (mut max, mut min) = (1, 0);
                for y in (-height..=offset).rev() {
                    self.row(g, Row::new(a, a.pos, current, y));
                    if current >= max {
                        current = min;
                        min = 1;
                        max = (max + 1).min(radius);
                    } else {
                        current += 1;
                    }
                }
            }
            Kind::Pine { .. } => {
                let mut current = 0;
                for y in (offset - height..=offset).rev() {
                    self.row(g, Row::new(a, a.pos, current, y));
                    if current >= 1 && y == offset - height + 1 {
                        current -= 1;
                    } else if current < radius {
                        current += 1;
                    }
                }
            }
            Kind::MegaPine { .. } => {
                let mut last = 0;
                for y in a.pos.y - height + offset..=a.pos.y + offset {
                    let down = a.pos.y - y;
                    let smooth = radius + (down as f32 / height as f32 * 3.5).floor() as i32;
                    let jagged = smooth + (down > 0 && smooth == last && y & 1 == 0) as i32;
                    self.row(g, Row::new(a, a.pos.with_y(y), jagged, 0));
                    last = smooth;
                }
            }
            Kind::RandomSpread { attempts, .. } => {
                for _ in 0..*attempts {
                    let mut spread = |n: i32| g.random.next_int_bounded(n) - g.random.next_int_bounded(n);
                    let (x, y, z) = (spread(leaf_radius), spread(height), spread(leaf_radius));
                    g.try_place_leaf(a.pos.offset(x, y, z));
                }
            }
            Kind::Cherry { hanging, hanging_extension, .. } => {
                let current = radius - 1;
                self.row(g, Row::new(a, raised, current - 2, height - 3));
                self.row(g, Row::new(a, raised, current - 1, height - 4));
                for y in (0..=height - 5).rev() {
                    self.row(g, Row::new(a, raised, current, y));
                }
                for row in [Row::new(a, raised, current, -1), Row::new(a, raised, current - 1, -2)] {
                    self.row(g, row);
                    hang_leaves(g, row, *hanging, *hanging_extension);
                }
            }
            Kind::Poplar { side_hole, .. } => {
                let current = radius - 1;
                let poplar = Poplar { a, origin: raised, height, flip: g.random.next_boolean(), side_hole: *side_hole };
                poplar.row(g, current - 2, height - 1);
                poplar.row(g, current - 1, height - 2);
                poplar.row(g, current - 1, height - 3);
                for y in (1..=height - 4).rev() {
                    poplar.row(g, current, y);
                }
                poplar.logs(g, current, height - 4);
                poplar.row(g, current - 1, 0);
                poplar.row(g, (current - 2).clamp(1, 2), -1);
            }
        }
    }

    /// `placeLeavesRow`。
    fn row(&self, g: &mut Growing, row: Row) {
        for (x, z) in row.cells() {
            if !self.skip(g.random, row, x, z) {
                g.try_place_leaf(row.origin.offset(x, row.y, z));
            }
        }
    }

    /// 这一格空着不放（`shouldSkipLocationSigned`）。
    fn skip(&self, random: &mut WorldgenRandom, row: Row, x: i32, z: i32) -> bool {
        let r = row.radius;
        if matches!(self.kind, Kind::DarkOak) && row.y == 0 && row.double_trunk && (x == -r || x >= r) && (z == -r || z >= r) {
            return true;
        }
        let near = |v: i32| if row.double_trunk { v.abs().min((v - 1).abs()) } else { v.abs() };
        let (dx, dz) = (near(x), near(z));
        let corner = dx == r && dz == r;
        match self.kind {
            Kind::Blob(_) => corner && (random.next_int_bounded(2) == 0 || row.y == 0),
            Kind::Bush(_) => corner && random.next_int_bounded(2) == 0,
            Kind::Fancy(_) => {
                let square = |v: i32| (v as f32 + 0.5) * (v as f32 + 0.5);
                square(dx) + square(dz) > (r * r) as f32
            }
            Kind::MegaJungle(_) | Kind::MegaPine { .. } => dx + dz >= 7 || dx * dx + dz * dz > r * r,
            Kind::Acacia if row.y == 0 => (dx > 1 || dz > 1) && dx != 0 && dz != 0,
            Kind::Acacia | Kind::Spruce { .. } | Kind::Pine { .. } => corner && r > 0,
            Kind::DarkOak => match row.y {
                -1 if !row.double_trunk => corner,
                1 => dx + dz > r * 2 - 2,
                _ => false,
            },
            Kind::RandomSpread { .. } | Kind::Poplar { .. } => false,
            Kind::Cherry { wide_bottom_hole, corner_hole, .. } => {
                if row.y == -1 && (dx == r || dz == r) && random.next_float() < wide_bottom_hole {
                    true
                } else if r > 2 {
                    corner || dx + dz > r * 2 - 2 && random.next_float() < corner_hole
                } else {
                    corner && random.next_float() < corner_hole
                }
            }
        }
    }
}

/// 沿着这一层的四条边往下挂叶子（`placeLeavesRowWithHangingLeavesBelow`）。
fn hang_leaves(g: &mut Growing, row: Row, chance: f32, extension: f32) {
    let log = row.origin.below();
    let extra = row.double_trunk as i32;
    let hang = |g: &mut Growing, pos: BlockPos, chance: f32| manhattan(pos, log) < 7 && g.random.next_float() <= chance && g.try_place_leaf(pos);
    for along in Direction::HORIZONTAL {
        let edge = along.rotate(structure::Rotation::Clockwise90);
        let positive = matches!(edge, Direction::South | Direction::East);
        let to_edge = row.radius + if positive { extra } else { 0 };
        let start = row.origin.up(row.y - 1).step(edge, to_edge);
        for i in -row.radius..row.radius + extra {
            let pos = start.step(along, i);
            if g.foliage.contains(pos.above()) && hang(g, pos, chance) {
                hang(g, pos.below(), extension);
            }
        }
    }
}

/// 杨树的树冠：菱形，对角的两个角一大一小。
struct Poplar {
    a: Attachment,
    origin: BlockPos,
    height: i32,
    flip: bool,
    side_hole: f32,
}

impl Poplar {
    fn is_partial(&self, y: i32) -> bool {
        self.height - 1 == y || self.height - 2 == y
    }

    /// 角上要切掉几格。
    fn cut(&self, x: i32, z: i32, radius: i32, y: i32) -> i32 {
        let small = if self.flip { x > 0 && z > 0 || x < 0 && z < 0 } else { x > 0 && z < 0 || x < 0 && z > 0 };
        if small { radius - 1 } else { radius + self.is_partial(y) as i32 }
    }

    fn row(&self, g: &mut Growing, radius: i32, y: i32) {
        for (x, z) in Row::new(self.a, self.origin, radius, y).cells() {
            if self.is_partial(y) && (x.abs() == radius || z.abs() == radius) {
                continue;
            }
            let hole = (g.random.next_float() <= self.side_hole) as i32;
            if x.abs() + z.abs() <= radius * 2 - (self.cut(x, z, radius, y) + hole) {
                g.try_place_leaf(self.origin.offset(x, y, z));
            }
        }
    }

    /// 宽的那一层，离树干远的轴线上把叶子换成横着的原木。
    fn logs(&self, g: &mut Growing, radius: i32, y: i32) {
        for (x, z) in Row::new(self.a, self.origin, radius, y).cells() {
            let far = z == 0 && radius - x.abs() >= 4 || x == 0 && radius - z.abs() >= 4;
            if !far || x.abs() + z.abs() > radius * 2 - (self.cut(x, z, radius, y) + 2) {
                continue;
            }
            let pos = self.origin.offset(x, y, z);
            if g.world.get(pos) == g.tree.foliage_provider.get(g.world, g.random, pos) {
                let state = g.tree.trunk_provider.get(g.world, g.random, pos);
                g.set_foliage(pos, along_axis(state, if z == 0 { Direction::East } else { Direction::South }));
            }
        }
    }
}
