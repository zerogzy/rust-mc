// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/{SnowAndFreezeFeature,SpikeFeature,BlueIceFeature,IcebergFeature}.java、
// net/minecraft/world/level/biome/Biome.java 的 shouldFreeze、shouldSnow
// 改动：sin、cos 用纯 Rust 实现；平方直接相乘（Java 的 Math.pow(x, 2) 就是这样算的）。

use std::f64::consts::PI;

use structure::{BlockPos, Direction, Heightmap};

use super::Feature;
use crate::Error;
use crate::feature::block_rules::can_survive;
use crate::feature::blocks::{B, State};
use crate::feature::data::Loader;
use crate::feature::json::Node;
use crate::feature::predicate::BlockPredicate;
use crate::feature::random::WorldgenRandom;
use crate::feature::state_provider::ALL;
use crate::feature::world::{PosExt, World};

/// 整个区块最上面一层：水结冰，地面积雪。
pub(crate) struct SnowAndFreeze;

impl Feature for SnowAndFreeze {
    fn place(&self, world: &mut World, _: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let snow = B.snow.default_state();
        for i in 0..256 {
            let (x, z) = (origin.x + i / 16, origin.z + i % 16);
            let top = BlockPos::new(x, world.surface(Heightmap::MotionBlocking, x, z), z);
            let below = top.below();
            let Some(biome) = world.data.biome(world.level.biome(top)) else { continue };
            let sea_level = world.level.sea_level();
            let cold = |p: BlockPos| biome.climate.cold_enough_to_snow(p.x, p.y, p.z, sea_level);
            let dark = |world: &World, p: BlockPos| !world.is_outside_height(p.y) && world.level.block_light(p) < 10;
            if cold(below) && dark(world, below) {
                let state = world.get(below);
                if state.is_liquid() && state.fluid().water && state.fluid().source {
                    world.set_default(below, B.ice);
                }
            }
            if biome.has_precipitation && cold(top) && dark(world, top) {
                let state = world.get(top);
                if (state.is_air() || state.is(B.snow)) && can_survive(world, snow, top) {
                    world.set(top, snow);
                    let ground = world.get(below);
                    if ground.get("snowy").is_some() {
                        world.set(below, ground.with_flag("snowy", true));
                    }
                }
            }
        }
        true
    }
}

/// 冰刺。
pub(crate) struct Spike {
    state: State,
    can_place_on: BlockPredicate,
    can_replace: BlockPredicate,
}

impl Spike {
    pub fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Self, Error> {
        Ok(Self {
            state: node.field("state")?.state()?,
            can_place_on: BlockPredicate::parse(node.field("can_place_on")?, l)?,
            can_replace: BlockPredicate::parse(node.field("can_replace")?, l)?,
        })
    }

    fn put(&self, world: &mut World, pos: BlockPos) {
        if world.is_empty(pos) || self.can_replace.test(world, pos) {
            world.set(pos, self.state);
        }
    }
}

impl Feature for Spike {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, mut origin: BlockPos) -> bool {
        while world.is_empty(origin) && origin.y > world.level.min_y() + 2 {
            origin = origin.below();
        }
        if !self.can_place_on.test(world, origin) {
            return false;
        }
        origin = origin.up(random.next_int_bounded(4));
        let height = random.next_int_bounded(4) + 7;
        let width = height / 4 + random.next_int_bounded(2);
        if width > 1 && random.next_int_bounded(60) == 0 {
            origin = origin.up(10 + random.next_int_bounded(30));
        }
        for y in 0..height {
            let scale = (1.0 - y as f32 / height as f32) * width as f32;
            let r = scale.ceil() as i32;
            for x in -r..=r {
                let dx = x.abs() as f32 - 0.25;
                for z in -r..=r {
                    let dz = z.abs() as f32 - 0.25;
                    if (x != 0 || z != 0) && dx * dx + dz * dz > scale * scale {
                        continue;
                    }
                    if (x.abs() == r || z.abs() == r) && random.next_float() > 0.75 {
                        continue;
                    }
                    self.put(world, origin.offset(x, y, z));
                    if y != 0 && r > 1 {
                        self.put(world, origin.offset(x, -y, z));
                    }
                }
            }
        }
        let r = (width - 1).clamp(0, 1);
        for x in -r..=r {
            for z in -r..=r {
                let mut pos = origin.offset(x, -1, z);
                let mut run = if x.abs() == 1 && z.abs() == 1 { random.next_int_bounded(5) } else { 50 };
                while pos.y > 50 {
                    let state = world.get(pos);
                    if !state.is_air() && !self.can_replace.test(world, pos) && state != self.state {
                        break;
                    }
                    world.set(pos, self.state);
                    pos = pos.below();
                    run -= 1;
                    if run <= 0 {
                        pos = pos.up(-(random.next_int_bounded(5) + 1));
                        run = random.next_int_bounded(5);
                    }
                }
            }
        }
        true
    }
}

/// 冰山底下的一团蓝冰。
pub(crate) struct BlueIce;

impl Feature for BlueIce {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let is_water = |p: BlockPos| world.get(p).is(B.water);
        if origin.y > world.level.sea_level() - 1 || !is_water(origin) && !is_water(origin.below()) {
            return false;
        }
        if !ALL.iter().any(|d| *d != Direction::Down && world.get(origin.relative(*d)).is(B.packed_ice)) {
            return false;
        }
        world.set_default(origin, B.blue_ice);
        for _ in 0..200 {
            let y = random.next_int_bounded(5) - random.next_int_bounded(6);
            let r = if y < 2 { 3 + y / 2 } else { 3 };
            if r < 1 {
                continue;
            }
            let x = random.next_int_bounded(r) - random.next_int_bounded(r);
            let z = random.next_int_bounded(r) - random.next_int_bounded(r);
            let pos = origin.offset(x, y, z);
            let state = world.get(pos);
            let free = state.is_air() || state.is(B.water) || state.is(B.packed_ice) || state.is(B.ice);
            if free && ALL.iter().any(|d| world.get(pos.relative(*d)).is(B.blue_ice)) {
                world.set_default(pos, B.blue_ice);
            }
        }
        true
    }
}

/// 冰山。
pub(crate) struct Iceberg {
    state: State,
}

/// 一座冰山的形状：圆的，或者转过一个角度的椭圆。
struct Form {
    ellipse: bool,
    a: i32,
    c: i32,
    angle: f64,
    snow_on_top: bool,
}

fn square(v: f64) -> f64 {
    v * v
}

fn is_iceberg(state: State) -> bool {
    state.is(B.packed_ice) || state.is(B.snow_block) || state.is(B.blue_ice)
}

fn ellipse_distance(x: i32, z: i32, center: (i32, i32), a: i32, c: i32, angle: f64) -> f64 {
    let (x, z) = ((x - center.0) as f64, (z - center.1) as f64);
    let (sin, cos) = (libm::sin(angle), libm::cos(angle));
    square((x * cos - z * sin) / a as f64) + square((x * sin + z * cos) / c as f64) - 1.0
}

fn circle_distance(x: i32, z: i32, radius: i32, random: &mut WorldgenRandom) -> f64 {
    let off = 10.0 * random.next_float().clamp(0.2, 0.8) / radius as f32;
    off as f64 + square(x as f64) + square(z as f64) - square(radius as f64)
}

fn radius_round(random: &mut WorldgenRandom, y: i32, height: i32, width: i32) -> i32 {
    let k = 3.5 - random.next_float();
    let mut scale = (1.0 - (y * y) as f32 / (height as f32 * k)) * width as f32;
    if height > 15 + random.next_int_bounded(5) {
        let y = if y < 3 + random.next_int_bounded(6) { y / 2 } else { y };
        scale = (1.0 - y as f32 / (height as f32 * k * 0.4)) * width as f32;
    }
    (scale / 2.0).ceil() as i32
}

fn radius_ellipse(y: i32, height: i32, width: i32) -> i32 {
    let scale = (1.0 - (y * y) as f32 / height as f32) * width as f32;
    (scale / 2.0).ceil() as i32
}

fn radius_steep(random: &mut WorldgenRandom, y: i32, height: i32, width: i32) -> i32 {
    let k = 1.0 + random.next_float() / 2.0;
    let scale = (1.0 - y as f32 / (height as f32 * k)) * width as f32;
    (scale / 2.0).ceil() as i32
}

impl Iceberg {
    pub fn parse(node: Node) -> Result<Self, Error> {
        Ok(Self { state: node.field("state")?.state()? })
    }

    /// 放一格；`radius` 只有圆的用，`a` 只有椭圆的用。
    #[allow(clippy::too_many_arguments)]
    fn put(&self, world: &mut World, random: &mut WorldgenRandom, f: &Form, origin: BlockPos, height: i32, [x, y, z]: [i32; 3], radius: i32, a: i32) {
        let distance = if f.ellipse {
            // 靠近顶上收窄
            let c = if y > 0 && height - y <= 3 { f.c - (4 - (height - y)) } else { f.c };
            ellipse_distance(x, z, (0, 0), a, c, f.angle)
        } else {
            circle_distance(x, z, radius, random)
        };
        // 不是数（0/0）的也不放
        if distance.is_nan() || distance >= 0.0 {
            return;
        }
        let edge = if f.ellipse { -0.5 } else { (-6 - random.next_int_bounded(3)) as f64 };
        if distance > edge && random.next_double() > 0.9 {
            return;
        }
        let pos = origin.offset(x, y, z);
        let old = world.get(pos);
        if !(old.is_air() || old.is(B.snow_block) || old.is(B.ice) || old.is(B.water)) {
            return;
        }
        let snowy = !f.ellipse || random.next_double() > 0.05;
        let divisor = if f.ellipse { 3 } else { 2 };
        let snow = f.snow_on_top
            && !old.is(B.water)
            && (height - y) as f64 <= random.next_int_bounded((height / divisor).max(1)) as f64 + height as f64 * 0.6
            && snowy;
        world.set(pos, if snow { B.snow_block.default_state() } else { self.state });
    }
}

/// 去掉悬空的和三面以上露着的。
fn smooth(world: &mut World, origin: BlockPos, a: i32, height: i32) {
    for x in -a..=a {
        for z in -a..=a {
            for y in 0..=height {
                let pos = origin.offset(x, y, z);
                let state = world.get(pos);
                if !is_iceberg(state) && !state.is(B.snow) {
                    continue;
                }
                if world.is_empty(pos.below()) {
                    world.set_default(pos, B.air);
                    world.set_default(pos.above(), B.air);
                } else if is_iceberg(state) && Direction::HORIZONTAL.iter().filter(|d| !is_iceberg(world.get(pos.relative(**d)))).count() >= 3 {
                    world.set_default(pos, B.air);
                }
            }
        }
    }
}

/// 从冰山上切掉一块。
fn cut_out(world: &mut World, random: &mut WorldgenRandom, f: &Form, origin: BlockPos, width: i32, height: i32) {
    let mut sign = || if random.next_boolean() { -1 } else { 1 };
    let (sx, sz) = (sign(), sign());
    let mut offset = || {
        let near = random.next_int_bounded((width / 2 - 2).max(1));
        if random.next_boolean() { width / 2 + 1 - random.next_int_bounded((width - width / 2 - 1).max(1)) } else { near }
    };
    let (mut x, mut z) = (offset(), offset());
    if f.ellipse {
        x = random.next_int_bounded((f.a - 5).max(1));
        z = x;
    }
    let angle = if f.ellipse { f.angle + PI / 2.0 } else { random.next_double() * 2.0 * PI };
    let center = (sx * x, sz * z);
    for y in 0..height - 3 {
        let radius = radius_round(random, y, height, width);
        carve(world, f, origin, radius, y, center, angle);
    }
    let mut y = -1;
    // 每一层都重新取一次下限
    while y > -height + random.next_int_bounded(5) {
        let radius = radius_steep(random, -y, height, width);
        carve(world, f, origin, radius, y, center, angle);
        y -= 1;
    }
}

fn carve(world: &mut World, f: &Form, origin: BlockPos, radius: i32, y: i32, center: (i32, i32), angle: f64) {
    let a = radius + 1 + f.a / 3;
    let c = (radius - 3).min(3) + f.c / 2 - 1;
    for x in -a..a {
        for z in -a..a {
            if ellipse_distance(x, z, center, a, c, angle) < 0.0 {
                let pos = origin.offset(x, y, z);
                if is_iceberg(world.get(pos)) {
                    if y < 0 {
                        world.set_default(pos, B.water);
                    } else {
                        world.set_default(pos, B.air);
                        if world.get(pos.above()).is(B.snow) {
                            world.set_default(pos.above(), B.air);
                        }
                    }
                }
            }
        }
    }
}

impl Feature for Iceberg {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let origin = origin.with_y(world.level.sea_level());
        let snow_on_top = random.next_double() > 0.7;
        let angle = random.next_double() * 2.0 * PI;
        let ellipse_a = 11 - random.next_int_bounded(5);
        let c = 3 + random.next_int_bounded(3);
        let ellipse = random.next_double() > 0.7;
        let mut height = if ellipse { random.next_int_bounded(6) + 6 } else { random.next_int_bounded(15) + 3 };
        if !ellipse && random.next_double() > 0.9 {
            height += random.next_int_bounded(19) + 7;
        }
        let depth = (height + random.next_int_bounded(11)).min(18);
        let width = (height + random.next_int_bounded(7) - random.next_int_bounded(5)).min(11);
        let f = Form { ellipse, a: ellipse_a, c, angle, snow_on_top };
        let a = if ellipse { ellipse_a } else { 11 };
        for x in -a..a {
            for z in -a..a {
                for y in 0..height {
                    let radius = if ellipse { radius_ellipse(y, height, width) } else { radius_round(random, y, height, width) };
                    if ellipse || x < radius {
                        self.put(world, random, &f, origin, height, [x, y, z], radius, a);
                    }
                }
            }
        }
        smooth(world, origin, if ellipse { ellipse_a } else { width / 2 }, height);
        for x in -a..a {
            for z in -a..a {
                for y in (1 - depth..=-1).rev() {
                    let below_a = if ellipse { (a as f32 * (1.0 - (y * y) as f32 / (depth as f32 * 8.0))).ceil() as i32 } else { a };
                    let radius = radius_steep(random, -y, depth, width);
                    if x < radius {
                        self.put(world, random, &f, origin, depth, [x, y, z], radius, below_a);
                    }
                }
            }
        }
        if random.next_double() > if ellipse { 0.1 } else { 0.7 } {
            cut_out(world, random, &f, origin, width, height);
        }
        true
    }
}
