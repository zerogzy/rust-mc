//! 原版 26.3 幽匿斑块：地物配置、游标传播及脉络附着。

use structure::{BlockPos, Direction};

use super::Feature;
use crate::Error;
use crate::feature::blocks::{B, State};
use crate::feature::json::Node;
use crate::feature::random::WorldgenRandom;
use crate::feature::state_provider::ALL;
use crate::feature::world::{PosExt, World, between};

const CHARGE_DECAY_RATE: i32 = 5;
const ADDITIONAL_DECAY_RATE: i32 = 10;
const GROWTH_COST: i32 = 50;
const NO_GROWTH_RADIUS: i32 = 1;
const MOVEMENT_RADIUS: i32 = 12;

/// 原版 `betweenClosed` 去掉自身与角邻居：先走 x，再走 y、z。
const NEIGHBORS: [BlockPos; 18] = [
    BlockPos::new(0, -1, -1),
    BlockPos::new(-1, 0, -1),
    BlockPos::new(0, 0, -1),
    BlockPos::new(1, 0, -1),
    BlockPos::new(0, 1, -1),
    BlockPos::new(-1, -1, 0),
    BlockPos::new(0, -1, 0),
    BlockPos::new(1, -1, 0),
    BlockPos::new(-1, 0, 0),
    BlockPos::new(1, 0, 0),
    BlockPos::new(-1, 1, 0),
    BlockPos::new(0, 1, 0),
    BlockPos::new(1, 1, 0),
    BlockPos::new(0, -1, 1),
    BlockPos::new(-1, 0, 1),
    BlockPos::new(0, 0, 1),
    BlockPos::new(1, 0, 1),
    BlockPos::new(0, 1, 1),
];

pub(crate) struct SculkPatch {
    charge_count: i32,
    amount_per_charge: i32,
    spread_attempts: i32,
    growth_rounds: i32,
    spread_rounds: i32,
}

impl SculkPatch {
    pub(crate) fn parse(node: Node<'_>) -> Result<Self, Error> {
        Ok(Self {
            charge_count: node.field("charge_count")?.int_in(1, 32)?,
            amount_per_charge: node.field("amount_per_charge")?.int_in(1, 500)?,
            spread_attempts: node.field("spread_attempts")?.int_in(1, 64)?,
            growth_rounds: node.field("growth_rounds")?.int_in(0, 8)?,
            spread_rounds: node.field("spread_rounds")?.int_in(0, 8)?,
        })
    }
}

impl Feature for SculkPatch {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let start = world.get(origin);
        if !is_spreader(start)
            && (!(start.is_air() || (start.is(B.water) && start.fluid().source))
                || !ALL.into_iter().any(|face| world.get(origin.relative(face)).has_full_collision()))
        {
            return false;
        }

        let start = Cursor {
            pos: origin,
            charge: self.amount_per_charge,
            facings: None,
            update_delay: false,
            decay_delay: true,
        };
        let mut cursors = Vec::with_capacity(self.charge_count as usize);
        for round in 0..self.spread_rounds + self.growth_rounds {
            cursors.resize(self.charge_count as usize, start);
            let spread_veins = round < self.spread_rounds;
            for _ in 0..self.spread_attempts {
                if cursors.is_empty() {
                    break;
                }
                // 后面的游标立即看到前面的写入，世界生成时不合并。
                cursors.retain_mut(|cursor| cursor.update(world, origin, random, spread_veins));
            }
            cursors.clear();
        }
        true
    }
}

fn is_spreader(state: State) -> bool {
    state.is(B.sculk) || state.is(B.sculk_vein)
}

#[derive(Clone, Copy)]
struct Cursor {
    pos: BlockPos,
    charge: i32,
    facings: Option<u8>,
    update_delay: bool,
    decay_delay: bool,
}

impl Cursor {
    fn update(&mut self, world: &mut World, origin: BlockPos, random: &mut WorldgenRandom, spread_veins: bool) -> bool {
        if self.update_delay {
            self.update_delay = false;
            return true;
        }

        let pos = self.pos;
        let mut state = world.get(pos);
        if spread_veins && self.spread(world, state) && !state.is(B.sculk) {
            state = world.get(pos);
        }

        self.charge = if state.is(B.sculk) {
            use_sculk_charge(world, pos, origin, random, self.charge)
        } else if state.is(B.sculk_vein) {
            if spread_veins && convert_substrate(world, pos, random) {
                self.charge - 1
            } else if random.next_int_bounded(CHARGE_DECAY_RATE) == 0 {
                self.charge / 2
            } else {
                self.charge
            }
        } else if self.decay_delay {
            self.charge
        } else {
            0
        };

        let next = if self.charge > 0 {
            movement(world, pos, origin, random)
        } else {
            None
        };
        discharge(world, pos, state);
        let Some(next) = next else {
            return false;
        };
        self.pos = next;
        let arrival = world.get(next);
        if is_spreader(arrival) {
            self.facings = Some(if arrival.is(B.sculk_vein) {
                vein_faces(arrival)
            } else {
                0
            });
        }
        self.decay_delay = is_spreader(state);
        self.update_delay = true;
        true
    }

    fn spread(self, world: &mut World, state: State) -> bool {
        if !is_spreader(state) {
            match self.facings {
                None => return spread_vein(world, self.pos, state, true),
                Some(faces) if faces != 0 => {
                    return (state.is_air() || state.fluid().name == "minecraft:water")
                        && regrow(world, self.pos, state, faces);
                }
                Some(_) => {}
            }
        }
        spread_vein(world, self.pos, state, false)
    }
}

fn vein_faces(state: State) -> u8 {
    ALL.into_iter()
        .filter(|face| state.flag(face.name()))
        .fold(0, |mask, face| mask | (1 << face as u8))
}

fn regrow(world: &mut World, pos: BlockPos, old: State, faces: u8) -> bool {
    let mut state = B.sculk_vein.default_state().with_flag("waterlogged", old.has_fluid());
    let mut attached = false;
    for face in ALL {
        if faces & (1 << face as u8) != 0 && world.get(pos.relative(face)).can_attach(face) {
            state = state.with_flag(face.name(), true);
            attached = true;
        }
    }
    if attached {
        world.set(pos, state);
    }
    attached
}

fn discharge(world: &mut World, pos: BlockPos, mut state: State) {
    if !state.is(B.sculk_vein) {
        return;
    }
    for face in ALL {
        if state.flag(face.name()) && world.get(pos.relative(face)).is(B.sculk) {
            state = state.with_flag(face.name(), false);
        }
    }
    if vein_faces(state) == 0 {
        state = if world.get(pos).has_fluid() {
            B.water.default_state()
        } else {
            State::AIR
        };
    }
    world.set(pos, state);
}

fn spread_vein(world: &mut World, source: BlockPos, state: State, same_position_only: bool) -> bool {
    let from_vein = state.is(B.sculk_vein);
    let mut spread = false;
    for from in ALL {
        if from_vein && !state.flag(from.name()) {
            continue;
        }
        for toward in ALL {
            if toward == from || toward == from.opposite() || (from_vein && state.flag(toward.name())) {
                continue;
            }
            let along = source.relative(toward);
            let targets = [
                (source, toward),
                (along, from),
                (along.relative(from), toward.opposite()),
            ];
            let count = if same_position_only { 1 } else { targets.len() };
            for &(pos, face) in &targets[..count] {
                if let Some(new_state) = vein_placement(world, source, pos, face) {
                    // 每对方向只尝试写入第一个合适的位置。
                    spread |= world.set(pos, new_state);
                    break;
                }
            }
        }
    }
    spread
}

fn vein_placement(world: &World, source: BlockPos, pos: BlockPos, face: Direction) -> Option<State> {
    let old = world.get(pos);
    let support = world.get(pos.relative(face));
    if support.is(B.sculk) || support.is(B.sculk_catalyst) || support.is(B.moving_piston) {
        return None;
    }
    let delta = pos.sub(source);
    if delta.x.abs() + delta.y.abs() + delta.z.abs() == 2
        && world.get(source.relative(face.opposite())).is_face_sturdy(face)
    {
        return None;
    }
    let fluid = old.fluid();
    // 原版查的是 Fluids.WATER，本表的 water 标志也包含流动水。
    if (!fluid.is_empty() && fluid.name != "minecraft:water") || world.data.tags.fire.has(old) {
        return None;
    }
    let is_vein = old.is(B.sculk_vein);
    if !(old.can_be_replaced() || old.is_air() || is_vein || (old.is(B.water) && fluid.source))
        || (is_vein && old.flag(face.name()))
        || !support.can_attach(face)
    {
        return None;
    }
    let state = if is_vein {
        old
    } else {
        B.sculk_vein.default_state().with_flag("waterlogged", fluid.source)
    };
    Some(state.with_flag(face.name(), true))
}

fn convert_substrate(world: &mut World, pos: BlockPos, random: &mut WorldgenRandom) -> bool {
    let state = world.get(pos);
    let mut faces = ALL;
    random.shuffle(&mut faces);
    for face in faces {
        if !state.flag(face.name()) {
            continue;
        }
        let support = pos.relative(face);
        if !world.data.tags.sculk_replaceable_world_gen.has(world.get(support)) {
            continue;
        }
        let sculk = B.sculk.default_state();
        world.set(support, sculk);
        spread_vein(world, support, sculk, false);
        for side in ALL {
            if side != face.opposite() {
                let neighbor = support.relative(side);
                let state = world.get(neighbor);
                discharge(world, neighbor, state);
            }
        }
        return true;
    }
    false
}

fn movement(world: &World, pos: BlockPos, origin: BlockPos, random: &mut WorldgenRandom) -> Option<BlockPos> {
    let mut offsets = NEIGHBORS;
    random.shuffle(&mut offsets);
    let mut next = None;
    for offset in offsets {
        let target = pos.add(offset);
        let delta = target.sub(origin);
        if delta.x * delta.x + delta.z * delta.z > MOVEMENT_RADIUS * MOVEMENT_RADIUS {
            continue;
        }
        let state = world.get(target);
        if is_spreader(state) && unobstructed(world, pos, offset) {
            next = Some(target);
            // 寻路优先的基底标签和世界生成实际转换时用的标签不同。
            if state.is(B.sculk_vein)
                && ALL.into_iter().any(|face| {
                    state.flag(face.name())
                        && world.data.tags.sculk_replaceable.has(world.get(target.relative(face)))
                })
            {
                break;
            }
        }
    }
    next
}

fn unobstructed(world: &World, pos: BlockPos, offset: BlockPos) -> bool {
    offset.x.abs() + offset.y.abs() + offset.z.abs() == 1
        || [
            (offset.x, Direction::West),
            (offset.y, Direction::Down),
            (offset.z, Direction::North),
        ]
        .into_iter()
        .any(|(step, negative)| {
            let toward = if step < 0 { negative } else { negative.opposite() };
            step != 0 && !world.get(pos.relative(toward)).is_face_sturdy(toward.opposite())
        })
}

fn use_sculk_charge(world: &mut World, pos: BlockPos, origin: BlockPos, random: &mut WorldgenRandom, charge: i32) -> i32 {
    if random.next_int_bounded(CHARGE_DECAY_RATE) != 0 {
        return charge;
    }

    let delta = pos.sub(origin);
    let distance_squared = delta.x * delta.x + delta.y * delta.y + delta.z * delta.z;
    let close = distance_squared < NO_GROWTH_RADIUS * NO_GROWTH_RADIUS;
    if !close && can_grow(world, pos) {
        if random.next_int_bounded(GROWTH_COST) < charge {
            let above = pos.above();
            let state = if random.next_int_bounded(11) == 0 {
                B.sculk_shrieker.default_state().with_flag("can_summon", true)
            } else {
                B.sculk_sensor.default_state()
            };
            let waterlogged = world.get(above).has_fluid();
            world.set(above, state.with_flag("waterlogged", waterlogged));
        }
        (charge - GROWTH_COST).max(0)
    } else if random.next_int_bounded(ADDITIONAL_DECAY_RATE) != 0 {
        charge
    } else if close {
        charge - 1
    } else {
        let distance = (f64::from(distance_squared).sqrt() as f32) - NO_GROWTH_RADIUS as f32;
        let reach = (24 - NO_GROWTH_RADIUS) as f32;
        let factor = (distance * distance / (reach * reach)).min(1.0);
        charge - ((charge as f32 * factor * 0.5) as i32).max(1)
    }
}

fn can_grow(world: &World, pos: BlockPos) -> bool {
    let above = world.get(pos.above());
    (above.is_air() || (above.is(B.water) && above.fluid().name == "minecraft:water"))
        && between(pos.offset(-4, 0, -4), pos.offset(4, 2, 4))
            .filter(|&p| world.data.tags.sculk_growth_inhibitors.has(world.get(p)))
            .take(3)
            .count() < 3
}
