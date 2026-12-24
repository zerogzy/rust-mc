// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/trunkplacers/*.java
// 改动：一个类一个枚举项；sin、cos 用纯 Rust 实现。

use std::f64::consts::PI;

use structure::{BlockPos, Direction};

use super::{Attachment, Growing, along_axis, manhattan, valid_tree_pos};
use crate::Error;
use crate::feature::blocks::State;
use crate::feature::data::{BlockSet, Loader};
use crate::feature::java;
use crate::feature::json::Node;
use crate::feature::providers::IntProvider;
use crate::feature::random::WorldgenRandom;
use crate::feature::state_provider::ALL;
use crate::feature::world::PosExt;

pub(super) struct Trunk {
    base_height: i32,
    height_rand_a: i32,
    height_rand_b: i32,
    kind: Kind,
}

enum Kind {
    Straight,
    Forking,
    Giant,
    MegaJungle,
    DarkOak,
    Fancy,
    Bending { min_height_for_leaves: i32, bend_length: IntProvider },
    UpwardsBranching { steps: IntProvider, probability: f32, length: IntProvider, can_grow_through: BlockSet },
    Cherry(Cherry),
    Poplar { above_branches: IntProvider, branches: IntProvider },
}

struct Cherry {
    count: IntProvider,
    horizontal_length: IntProvider,
    /// 离树顶多远开始分枝，两头都含。
    start: [i32; 2],
    end: IntProvider,
}

impl Trunk {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        let int = |name: &str, low, high| IntProvider::parse_in(node.field(name)?, low, high);
        let kind = match node.kind()? {
            "straight_trunk_placer" => Kind::Straight,
            "forking_trunk_placer" => Kind::Forking,
            "giant_trunk_placer" => Kind::Giant,
            "mega_jungle_trunk_placer" => Kind::MegaJungle,
            "dark_oak_trunk_placer" => Kind::DarkOak,
            "fancy_trunk_placer" => Kind::Fancy,
            "bending_trunk_placer" => {
                Kind::Bending { min_height_for_leaves: node.int_or("min_height_for_leaves", 1)?, bend_length: int("bend_length", 1, 64)? }
            }
            "upwards_branching_trunk_placer" => Kind::UpwardsBranching {
                steps: int("extra_branch_steps", 1, i32::MAX)?,
                probability: node.field("place_branch_per_log_probability")?.float()?,
                length: int("extra_branch_length", 0, i32::MAX)?,
                can_grow_through: l.block_set(node.field("can_grow_through")?)?,
            },
            "cherry_trunk_placer" => {
                // 原版这里直接写均匀分布的两头，不带 type
                let start = node.field("branch_start_offset_from_top")?;
                let end = |name: &str| start.field(name)?.int_in(-16, 0);
                let range = [end("min_inclusive")?, end("max_inclusive")?];
                if range[1] - range[0] < 1 {
                    return Err(start.error("branch_start_offset_from_top 至少要差 1，两根枝才错得开"));
                }
                Kind::Cherry(Cherry {
                    count: int("branch_count", 1, 3)?,
                    horizontal_length: int("branch_horizontal_length", 2, 16)?,
                    start: range,
                    end: int("branch_end_offset_from_top", -16, 16)?,
                })
            }
            "poplar_trunk_placer" => {
                Kind::Poplar { above_branches: int("trunk_height_above_branches", 0, 8)?, branches: int("branch_amount", 1, 4)? }
            }
            _ => return Err(node.unknown("树干")),
        };
        Ok(Self {
            base_height: node.field("base_height")?.int_in(0, 32)?,
            height_rand_a: node.field("height_rand_a")?.int_in(0, 24)?,
            height_rand_b: node.field("height_rand_b")?.int_in(0, 24)?,
            kind,
        })
    }

    pub fn height(&self, random: &mut WorldgenRandom) -> i32 {
        self.base_height + random.next_int_bounded(self.height_rand_a + 1) + random.next_int_bounded(self.height_rand_b + 1)
    }

    pub fn can_grow_through(&self, state: State) -> bool {
        matches!(&self.kind, Kind::UpwardsBranching { can_grow_through, .. } if can_grow_through.has(state))
    }

    /// 放树干，返回树叶围着长的几个点。
    pub fn place(&self, g: &mut Growing, height: i32, origin: BlockPos) -> Vec<Attachment> {
        match &self.kind {
            Kind::Straight => {
                g.place_below_trunk(origin.below());
                for y in 0..height {
                    g.place_log(origin.up(y));
                }
                vec![Attachment::new(origin.up(height))]
            }
            Kind::Forking => forking(g, height, origin),
            Kind::Giant => giant(g, height, origin),
            Kind::MegaJungle => mega_jungle(g, height, origin),
            Kind::DarkOak => dark_oak(g, height, origin),
            Kind::Fancy => fancy(g, height, origin),
            Kind::Bending { min_height_for_leaves, bend_length } => bending(g, height, origin, *min_height_for_leaves, bend_length),
            Kind::UpwardsBranching { steps, probability, length, .. } => upwards_branching(g, height, origin, steps, *probability, length),
            Kind::Cherry(cherry) => cherry.place(g, height, origin),
            Kind::Poplar { above_branches, branches } => poplar(g, height, origin, above_branches, branches),
        }
    }
}

fn forking(g: &mut Growing, height: i32, origin: BlockPos) -> Vec<Attachment> {
    g.place_below_trunk(origin.below());
    let mut out = Vec::new();
    let lean = g.random.horizontal();
    let lean_height = height - g.random.next_int_bounded(4) - 1;
    let mut lean_steps = 3 - g.random.next_int_bounded(3);
    let mut column = origin;
    let mut top = None;
    for y in 0..height {
        if y >= lean_height && lean_steps > 0 {
            column = column.relative(lean);
            lean_steps -= 1;
        }
        if g.place_log(column.up(y)) {
            top = Some(column.up(y + 1));
        }
    }
    out.extend(top.map(|pos| Attachment { pos, radius_offset: 1, double_trunk: false }));
    let branch = g.random.horizontal();
    if branch != lean {
        let start = lean_height - g.random.next_int_bounded(2) - 1;
        let steps = 1 + g.random.next_int_bounded(3);
        column = origin;
        top = None;
        for y in (start..height).take(steps as usize).filter(|y| *y >= 1) {
            column = column.relative(branch);
            if g.place_log(column.up(y)) {
                top = Some(column.up(y + 1));
            }
        }
        out.extend(top.map(Attachment::new));
    }
    out
}

fn below_double_trunk(g: &mut Growing, origin: BlockPos) {
    let below = origin.below();
    for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        g.place_below_trunk(below.offset(x, 0, z));
    }
}

fn giant(g: &mut Growing, height: i32, origin: BlockPos) -> Vec<Attachment> {
    below_double_trunk(g, origin);
    for y in 0..height {
        // 最上面一层只有一根
        let columns = if y < height - 1 { 4 } else { 1 };
        for (x, z) in [(0, 0), (1, 0), (1, 1), (0, 1)].into_iter().take(columns) {
            let pos = origin.offset(x, y, z);
            if g.is_free(pos) {
                g.place_log(pos);
            }
        }
    }
    vec![Attachment { pos: origin.up(height), radius_offset: 0, double_trunk: true }]
}

fn mega_jungle(g: &mut Growing, height: i32, origin: BlockPos) -> Vec<Attachment> {
    let mut out = giant(g, height, origin);
    let mut branch = height - 2 - g.random.next_int_bounded(4);
    while branch > height / 2 {
        let angle = g.random.next_float() * (PI * 2.0) as f32;
        let (mut x, mut z) = (0, 0);
        for i in 0..5 {
            x = (1.5 + java::cos(angle as f64) * i as f32) as i32;
            z = (1.5 + java::sin(angle as f64) * i as f32) as i32;
            g.place_log(origin.offset(x, branch - 3 + i / 2, z));
        }
        out.push(Attachment { pos: origin.offset(x, branch, z), radius_offset: -2, double_trunk: false });
        branch -= 2 + g.random.next_int_bounded(4);
    }
    out
}

fn dark_oak(g: &mut Growing, height: i32, origin: BlockPos) -> Vec<Attachment> {
    below_double_trunk(g, origin);
    let lean = g.random.horizontal();
    let lean_height = height - g.random.next_int_bounded(4);
    let mut lean_steps = 2 - g.random.next_int_bounded(3);
    let mut column = origin;
    let top = height - 1;
    for y in 0..height {
        if y >= lean_height && lean_steps > 0 {
            column = column.relative(lean);
            lean_steps -= 1;
        }
        let pos = column.up(y);
        let state = g.world.get(pos);
        if state.is_air() || g.world.data.tags.leaves.has(state) {
            for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                g.place_log(pos.offset(x, 0, z));
            }
        }
    }
    let mut out = vec![Attachment { pos: column.up(top), radius_offset: 0, double_trunk: true }];
    for x in -1..=2 {
        for z in -1..=2 {
            let outside = !(0..=1).contains(&x) || !(0..=1).contains(&z);
            if outside && g.random.next_int_bounded(3) <= 0 {
                let length = g.random.next_int_bounded(3) + 2;
                for y in 0..length {
                    g.place_log(origin.offset(x, top - y - 1, z));
                }
                out.push(Attachment::new(origin.offset(x, top, z)));
            }
        }
    }
    out
}

fn fancy(g: &mut Growing, height: i32, origin: BlockPos) -> Vec<Attachment> {
    let height = height + 2;
    let trunk_height = (height as f64 * 0.618).floor() as i32;
    g.place_below_trunk(origin.below());
    // 原版的 clustersPerY 是 min(1, floor(1.382 + …))，总是 1
    let trunk_top = origin.y + trunk_height;
    // （树叶的位置，从树干哪个高度分出来）
    let mut coords = vec![(origin.up(height - 5), trunk_top)];
    for y in (0..=height - 5).rev() {
        let shape = fancy_shape(height, y);
        if shape < 0.0 {
            continue;
        }
        let radius = shape as f64 * (g.random.next_float() as f64 + 0.328);
        let angle = (g.random.next_float() * 2.0) as f64 * PI;
        let x = radius * libm::sin(angle) + 0.5;
        let z = radius * libm::cos(angle) + 0.5;
        let start = origin.offset(x.floor() as i32, y - 1, z.floor() as i32);
        if limb(g, start, start.up(5), false) {
            let (dx, dz) = (origin.x - start.x, origin.z - start.z);
            let branch = start.y as f64 - ((dx * dx + dz * dz) as f64).sqrt() * 0.381;
            let branch_top = if branch > trunk_top as f64 { trunk_top } else { branch as i32 };
            if limb(g, origin.with_y(branch_top), start, false) {
                coords.push((start, branch_top));
            }
        }
    }
    limb(g, origin, origin.up(trunk_height), true);
    let tall_enough = |base: i32| (base - origin.y) as f64 >= height as f64 * 0.2;
    for (end, base) in &coords {
        let start = origin.with_y(*base);
        if start != *end && tall_enough(*base) {
            limb(g, start, *end, true);
        }
    }
    coords.into_iter().filter(|(_, base)| tall_enough(*base)).map(|(pos, _)| Attachment::new(pos)).collect()
}

/// 树冠在这个高度大概多宽；负数是不长。
fn fancy_shape(height: i32, y: i32) -> f32 {
    if (y as f32) < height as f32 * 0.3 {
        return -1.0;
    }
    let radius = height as f32 / 2.0;
    let adjacent = radius - y as f32;
    let distance = if adjacent == 0.0 {
        radius
    } else if adjacent.abs() >= radius {
        return 0.0;
    } else {
        ((radius * radius - adjacent * adjacent) as f64).sqrt() as f32
    };
    distance * 0.5
}

/// 从 `start` 到 `end` 一段斜枝；`place` 为假时只看走不走得通。
fn limb(g: &mut Growing, start: BlockPos, end: BlockPos, place: bool) -> bool {
    if !place && start == end {
        return true;
    }
    let delta = end.sub(start);
    let steps = delta.x.abs().max(delta.y.abs()).max(delta.z.abs());
    let at = |d: i32, i: i32| (0.5 + i as f32 * (d as f32 / steps as f32)).floor() as i32;
    for i in 0..=steps {
        let pos = start.offset(at(delta.x, i), at(delta.y, i), at(delta.z, i));
        if place {
            let (dx, dz) = ((pos.x - start.x).abs(), (pos.z - start.z).abs());
            let along = match dx.max(dz) {
                0 => Direction::Up,
                max if dx == max => Direction::East,
                _ => Direction::South,
            };
            g.place_log_with(pos, |s| along_axis(s, along));
        } else if !g.is_free(pos) {
            return false;
        }
    }
    true
}

fn bending(g: &mut Growing, height: i32, origin: BlockPos, min_height_for_leaves: i32, bend_length: &IntProvider) -> Vec<Attachment> {
    let d = g.random.horizontal();
    let log_height = height - 1;
    let mut pos = origin;
    g.place_below_trunk(pos.below());
    let mut out = Vec::new();
    // 这里原版用的是 TreeFeature.validTreePos，不是树干自己的
    let log = |g: &mut Growing, pos: BlockPos| {
        if valid_tree_pos(g.world, pos) {
            g.place_log(pos);
        }
    };
    for i in 0..=log_height {
        if i + 1 >= log_height + g.random.next_int_bounded(2) {
            pos = pos.relative(d);
        }
        log(g, pos);
        if i >= min_height_for_leaves {
            out.push(Attachment::new(pos));
        }
        pos = pos.above();
    }
    for _ in 0..=bend_length.sample(g.random) {
        log(g, pos);
        out.push(Attachment::new(pos));
        pos = pos.relative(d);
    }
    out
}

fn upwards_branching(g: &mut Growing, height: i32, origin: BlockPos, steps: &IntProvider, probability: f32, length: &IntProvider) -> Vec<Attachment> {
    let mut out = Vec::new();
    for y in 0..height {
        let pos = origin.up(y);
        if g.place_log(pos) && y < height - 1 && g.random.next_float() < probability {
            let d = g.random.horizontal();
            let first = length.sample(g.random);
            let start = (first - length.sample(g.random) - 1).max(0);
            let steps = steps.sample(g.random);
            branch(g, height, pos, d, start, steps, &mut out);
        }
        if y == height - 1 {
            out.push(Attachment::new(pos.above()));
        }
    }
    out
}

fn branch(g: &mut Growing, height: i32, trunk: BlockPos, d: Direction, start: i32, steps: i32, out: &mut Vec<Attachment>) {
    let mut column = trunk;
    let mut top = start;
    for i in (start..height).take(steps as usize).filter(|i| *i >= 1) {
        column = column.relative(d);
        let pos = column.up(i);
        top = if g.place_log(pos) { i + 1 } else { i };
        out.push(Attachment::new(pos));
    }
    if top > 1 {
        out.push(Attachment::new(column.up(top)));
        out.push(Attachment::new(column.up(top - 2)));
    }
}

impl Cherry {
    fn place(&self, g: &mut Growing, height: i32, origin: BlockPos) -> Vec<Attachment> {
        g.place_below_trunk(origin.below());
        let [low, high] = self.start;
        let first = (height - 1 + g.random.between_inclusive(low, high)).max(0);
        let mut second = (height - 1 + g.random.between_inclusive(low, high - 1)).max(0);
        if second >= first {
            second += 1;
        }
        let count = self.count.sample(g.random);
        let trunk_height = match count {
            3 => height,
            2 => first.max(second) + 1,
            _ => first + 1,
        };
        for y in 0..trunk_height {
            g.place_log(origin.up(y));
        }
        let mut out = Vec::new();
        if count == 3 {
            out.push(Attachment::new(origin.up(trunk_height)));
        }
        let d = g.random.horizontal();
        out.push(self.branch(g, height, origin, d, first, first < trunk_height - 1));
        if count >= 2 {
            out.push(self.branch(g, height, origin, d.opposite(), second, second < trunk_height - 1));
        }
        out
    }

    fn branch(&self, g: &mut Growing, height: i32, origin: BlockPos, d: Direction, start: i32, trunk_goes_on: bool) -> Attachment {
        let mut pos = origin.up(start);
        let end_y = height - 1 + self.end.sample(g.random);
        let extend = trunk_goes_on || end_y < start;
        let distance = self.horizontal_length.sample(g.random) + extend as i32;
        let end = origin.step(d, distance).up(end_y);
        for _ in 0..1 + extend as i32 {
            pos = pos.relative(d);
            g.place_log_with(pos, |s| along_axis(s, d));
        }
        let vertical = if end.y > pos.y { Direction::Up } else { Direction::Down };
        loop {
            let left = manhattan(pos, end);
            if left == 0 {
                return Attachment::new(end.above());
            }
            let chance = (end.y - pos.y).abs() as f32 / left as f32;
            if g.random.next_float() < chance {
                pos = pos.relative(vertical);
                g.place_log(pos);
            } else {
                pos = pos.relative(d);
                g.place_log_with(pos, |s| along_axis(s, d));
            }
        }
    }
}

fn poplar(g: &mut Growing, height: i32, origin: BlockPos, above_branches: &IntProvider, branches: &IntProvider) -> Vec<Attachment> {
    g.place_below_trunk(origin.below());
    let top = height - above_branches.sample(g.random);
    for y in 0..height {
        g.place_log(origin.up(y));
        // 每一层都要洗一次方向，不管这层长不长枝
        let mut directions = ALL;
        g.random.shuffle(&mut directions);
        if top - 1 == y {
            let count = branches.sample(g.random) as usize;
            for d in directions.into_iter().filter(|d| !matches!(d, Direction::Up | Direction::Down)).take(count) {
                g.place_log_with(origin.up(y).relative(d), |s| along_axis(s, d));
            }
        }
    }
    vec![Attachment::new(origin.up(top))]
}

