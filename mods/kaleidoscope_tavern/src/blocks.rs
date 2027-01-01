//! 登记方块和方块实体；放下去、右键、拆掉、长大时各找谁。

use modapi::dir::*;
use modapi::{
    AIR, Animate, BlockBehaviour, BlockCtx, BlockDrops, BlockEntityType, BlockId, BlockKey, BlockProps, BlockView, Box6, ComparatorCtx, DVec3, FluidState, Hit, IVec3, Identifier, InteractionResult,
    PlaceCtx, Player, Prio, Property, Push, Registrar, Rotation, Slot, SoundType, StateView, ThrownHit, reg,
};
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::barrel::{self, Barrel};
use crate::decor::{self, Board};
use crate::hand::*;
use crate::net::Open;
use crate::shaker::{self, Mix};
use crate::table::{NS, Row, TABLE, block_name, st};
use crate::tap::{self, Tap};
use crate::tub::{self, Tub};
use crate::{bottles, grapes, racks};

/// 有自己行为的几类方块。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum K {
    None,
    Sofa,
    /// 吧台凳。
    Stool,
    Chalk,
    Table,
    Sandwich,
    Lights,
    Painting,
    Lamp,
    Incense,
    /// 吧台。
    Counter,
    Ladder,
    WildVine,
    WildBody,
    Trellis,
    VineTrellis,
    Grape,
    Tub,
    Tap,
    GlassHolder,
    /// 空酒瓶、水瓶、蜂蜜瓶、燃烧瓶这些只有一个的瓶子。
    Bottle,
    /// 酒，一格摆几瓶。
    Drink,
    /// 空鸡尾酒杯和鸡尾酒。
    Glass,
    Signature,
    Shaker,
    Barrel,
    BarCabinet,
    Cellar,
    Tilted,
    Circular,
    Holder,
}

fn kind_of(row: &Row) -> K {
    // 前面的先认：子类在父类前面
    const CLASSES: [(&str, K); 31] = [
        ("SofaBlock", K::Sofa),
        ("BarStoolBlock", K::Stool),
        ("ChalkboardBlock", K::Chalk),
        ("TableBlock", K::Table),
        ("SandwichBoardBlock", K::Sandwich),
        ("StringLightsBlock", K::Lights),
        ("PaintingBlock", K::Painting),
        ("PendantLampBlock", K::Lamp),
        ("IncenseBlock", K::Incense),
        ("BarCounterBlock", K::Counter),
        ("StepladderBlock", K::Ladder),
        ("WildGrapevineBlock", K::WildVine),
        ("WildGrapevinePlantBlock", K::WildBody),
        ("TrellisBlock", K::Trellis),
        ("GrapevineTrellisBlock", K::VineTrellis),
        ("GrapeCropBlock", K::Grape),
        ("PressingTubBlock", K::Tub),
        ("TapBlock", K::Tap),
        ("GlasswareHolderBlock", K::GlassHolder),
        ("DrinkBlock", K::Drink),
        ("BottleBlock", K::Bottle),
        ("SignatureCocktailBlock", K::Signature),
        ("GlasswareBlock", K::Glass),
        ("ShakerBlock", K::Shaker),
        ("BarrelBlock", K::Barrel),
        ("BarCabinetBlock", K::BarCabinet),
        ("CellarCabinetBlock", K::Cellar),
        ("TiltedRackBlock", K::Tilted),
        ("CircularRackBlock", K::Circular),
        ("HolderBlock", K::Holder),
        ("AbstractStorageBlock", K::Holder),
    ];
    CLASSES.iter().find(|c| row.is(c.0)).map_or(K::None, |c| c.1)
}

static BY_NAME: LazyLock<HashMap<&'static str, K>> = LazyLock::new(|| TABLE.blocks.iter().map(|r| (r.name.as_str(), kind_of(r))).collect());

/// 自己的方块（不带命名空间的名字）是哪一类。
pub fn kind_named(name: &str) -> K {
    BY_NAME.get(name).copied().unwrap_or(K::None)
}

/// 按方块下标。
static KINDS: LazyLock<Vec<K>> = LazyLock::new(|| reg().blocks.iter().map(|b| b.name.strip_prefix(NS).map_or(K::None, kind_named)).collect());

pub fn kind(id: BlockId) -> K {
    KINDS[reg().state(id).block as usize]
}

/// 这一格是水或者泡着水。
pub fn wet(id: BlockId) -> bool {
    reg().state(id).fluid == FluidState::Water.bits()
}

struct Piece {
    row: &'static Row,
    k: K,
    open: Open,
}

impl Piece {
    fn state(&self, s: &StateView) -> [u16; 4] {
        let i = self.row.props.iter().fold(0, |i, (name, values)| i * values.len() + s.get(name).and_then(|v| values.iter().position(|x| x == v)).unwrap_or(0));
        self.row.states[if self.row.states.len() == 1 { 0 } else { i }]
    }

    /// 泡在水里就带水。
    fn soak(&self, id: BlockId, there: BlockId) -> BlockId {
        if reg().get(id, "waterlogged").is_some() { withb(id, "waterlogged", wet(there)) } else { id }
    }

    fn animates_as(&self) -> bool {
        self.k == K::Incense || self.row.is("MysteryCocktailBlock")
    }
}

fn boxes(i: u16) -> Vec<Box6> {
    TABLE.shapes[i as usize].clone()
}

impl BlockBehaviour for Piece {
    fn use_item_on(&self, c: &mut BlockCtx, _: Slot, id: BlockId, p: IVec3, _: &Player, hit: Hit) -> InteractionResult {
        match self.k {
            K::Barrel => barrel::used(c, p, id),
            K::Tap => tap::used(c, p, id),
            K::Tub => tub::used(c, p),
            K::Trellis | K::VineTrellis | K::Grape | K::WildVine => grapes::used(c, p, id),
            K::Bottle | K::Drink | K::Glass | K::Signature => bottles::used(c, p, id),
            K::Shaker => shaker::used(c, p),
            K::Holder | K::Tilted | K::Circular | K::Cellar => racks::used(c, p, id, hit.point, hit.face),
            K::BarCabinet => racks::cabinet(c, p, id, hit.point),
            K::GlassHolder => racks::glasses(c, p, hit.point),
            _ => decor::used(c, p, id, &self.open),
        }
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let (id, look, clicked) = (c.default, c.horizontal_direction(), c.clicked_face());
        let front = opposite(look);
        let id = match self.k {
            K::Barrel => {
                if !barrel::fits(c) {
                    return None;
                }
                with(set_num(face(id, front), "index", 4), "layer", "floor")
            }
            K::Tub => tub::placement(id, clicked, look),
            K::Tap => face(id, if horizontal(clicked) { clicked } else { front }),
            K::Trellis => grapes::placement(c),
            K::WildVine | K::WildBody => {
                let to = grapes::wild_shape(&|q| c.view.get(q), c.pos, id);
                if to == AIR {
                    return None;
                }
                to
            }
            K::Grape if !grapes::hangs(c.view.get(c.pos + vec(UP))) => return None,
            K::Holder | K::Tilted | K::Circular => withb(face(id, front), "powered", c.view.has_neighbor_signal(c.pos)),
            K::Cellar => withb(racks::position(&c.view, face(id, front), c.pos), "powered", c.view.has_neighbor_signal(c.pos)),
            K::BarCabinet => racks::position(&c.view, face(id, front), c.pos),
            K::Bottle | K::Drink | K::Glass | K::Signature | K::GlassHolder => face(id, front),
            K::Shaker | K::VineTrellis | K::Grape | K::None => id,
            k => decor::placement(c, k)?,
        };
        Some(self.soak(id, c.view.get(c.pos)))
    }

    fn set_placed_by(&self, c: &mut BlockCtx, p: IVec3, id: BlockId) {
        match self.k {
            K::Barrel => barrel::placed(c.edits(), p, id),
            _ => decor::placed(c, p, id),
        }
    }

    fn update_shape(&self, v: &BlockView, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
        match self.k {
            K::Trellis | K::VineTrellis => grapes::trellis_shape(v, id, p),
            K::Grape if d == UP && !grapes::hangs(n) => AIR,
            K::WildVine | K::WildBody if axis(d) == 1 => grapes::wild_shape(&|q| v.get(q), p, id),
            K::Cellar | K::BarCabinet if horizontal(d) => racks::position(v, id, p),
            _ => decor::shape(v, id, p, d, n),
        }
    }

    fn neighbor_changed(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, _: IVec3) {
        match self.k {
            K::Tap => tap::signal(c, p, id),
            K::Holder | K::Tilted | K::Circular | K::Cellar => racks::signal(c, p, id),
            K::Incense => decor::incense_signal(c, p, id),
            _ => {}
        }
    }

    fn player_will_destroy(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, creative: bool) {
        match self.k {
            K::Barrel => {
                barrel::removed(c.edits(), p, id, !creative);
            }
            K::Chalk => decor::chalk_removed(c.edits(), p, id, !creative),
            // 创造模式拆酒什么都不掉
            K::Drink if creative => c.edits().entity(p).items.iter_mut().for_each(|s| *s = None),
            _ => {}
        }
    }

    fn fall_on(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, distance: f64) {
        if self.k == K::Tub {
            tub::press(c.edits(), p, id, distance);
        }
    }

    fn on_projectile_hit(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, _: &ThrownHit) {
        if matches!(self.k, K::Bottle | K::Drink) {
            bottles::smashed(c.edits(), p, id);
        }
    }

    fn animate_tick(&self, a: &mut Animate, id: BlockId, p: IVec3) {
        if self.k == K::Incense {
            return decor::smoke(a, id, p);
        }
        // 神秘鸡尾酒冒药水泡
        let mut d = || a.random_float() as f64 / 5.0;
        let at = p.as_dvec3() + 0.5 + DVec3::new(d() - d(), d(), d() - d());
        a.add_particle(Identifier::parse("minecraft:effect").expect("写死的粒子名"), at, DVec3::ZERO);
    }

    fn animates(&self) -> bool {
        self.animates_as()
    }

    fn is_valid_bonemeal_target(&self, v: &BlockView, p: IVec3, id: BlockId) -> bool {
        match self.k {
            K::VineTrellis => grapes::vine_can_grow(&|q| v.get(q), p, id),
            K::Grape => num(id, "age") < 5,
            K::WildVine | K::WildBody => grapes::wild_can_grow(&|q| v.get(q), p),
            _ => false,
        }
    }

    fn perform_bonemeal(&self, c: &mut BlockCtx, p: IVec3, id: BlockId) {
        let e = c.edits();
        match self.k {
            K::VineTrellis => grapes::vine_grow(e, p, id),
            K::Grape => grapes::crop_grow(e, p, id),
            _ => grapes::wild_grow(e, p),
        }
    }

    fn random_tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        let e = c.edits();
        match self.k {
            K::VineTrellis => grapes::vine_tick(e, p, id),
            K::Grape => grapes::crop_tick(e, p, id),
            K::WildVine => grapes::wild_tick(e, p, id),
            _ => {}
        }
    }

    fn tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        if self.k == K::Tap {
            tap::done(c, p, id);
        }
    }

    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        self.k == K::Tub
    }

    /// PressingTubBlock.getAnalogOutputSignal：液体量，封顶 15。
    fn get_analog_output_signal(&self, c: &ComparatorCtx, _: BlockId, p: IVec3, _: usize) -> u8 {
        c.data::<Tub>(p).map_or(0, |t| t.amount.min(15) as u8)
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        boxes(self.state(s)[1])
    }

    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        boxes(self.state(s)[0])
    }

    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        Some(self.state(s)[2] as u8)
    }

    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        if s.get("waterlogged") == Some("true") { FluidState::Water } else { FluidState::Empty }
    }

    fn is_seat(&self, _: BlockId) -> bool {
        matches!(self.k, K::Sofa | K::Stool)
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turn_state(state, rotation.quarters())
    }
}

fn props(row: &'static Row, k: K) -> BlockProps {
    let named = |n: &'static str, volume: f32, pitch: f32| match n {
        "decorated_pot" => SoundType { break_sound: "block.decorated_pot.break", step: "block.decorated_pot.step", place: "block.decorated_pot.place", hit: "block.decorated_pot.hit", volume, pitch },
        "chain" => SoundType { break_sound: "block.chain.break", step: "block.chain.step", place: "block.chain.place", hit: "block.chain.hit", volume, pitch },
        "lantern" => SoundType { break_sound: "block.lantern.break", step: "block.lantern.step", place: "block.lantern.place", hit: "block.lantern.hit", volume, pitch },
        "cave_vines" => SoundType { break_sound: "block.cave_vines.break", step: "block.cave_vines.step", place: "block.cave_vines.place", hit: "block.cave_vines.hit", volume, pitch },
        "wheat" => SoundType { break_sound: "block.crop.break", step: "block.grass.step", place: "item.crop.plant", hit: "block.grass.hit", volume, pitch },
        "powered_rail" => SoundType { break_sound: "block.metal.break", step: "block.metal.step", place: "block.metal.place", hit: "block.metal.hit", volume, pitch: 1.5 },
        "glass" => SoundType { break_sound: "block.glass.break", step: "block.glass.step", place: "block.glass.place", hit: "block.glass.hit", volume, pitch },
        "white_wool" => SoundType::WOOL,
        "oak_planks" => SoundType::WOOD,
        other => unreachable!("没认过的声音 {other}"),
    };
    let mut p = BlockProps::of().strength(row.hardness, row.resistance).sound(named(&row.sound, 1.0, 1.0)).map_color(row.color).instrument(&row.instrument);
    for (name, values) in &row.props {
        let values: Vec<&'static str> = values.iter().map(String::as_str).collect();
        p = p.prop(Property::of(name, &values));
    }
    if row.states[0][3] == 0 {
        p = p.no_occlusion();
    }
    if row.tool {
        p = p.requires_correct_tool_for_drops();
    }
    if row.lava {
        p = p.ignited_by_lava();
    }
    if matches!(k, K::VineTrellis | K::Grape | K::WildVine) {
        p = p.random_ticks();
    }
    if matches!(k, K::Barrel | K::Tub | K::Tap | K::Chalk | K::Sandwich | K::Shaker | K::Drink | K::Signature | K::Stool | K::BarCabinet | K::Cellar | K::Tilted | K::Circular | K::Holder | K::GlassHolder) {
        p = p.push_reaction(Push::Block);
    }
    p
}

/// 登记全部方块：(名字, 键)。
pub fn register(r: &mut Registrar, open: Open) -> Vec<(&'static str, BlockKey)> {
    let list: Vec<_> = TABLE
        .blocks
        .iter()
        .map(|row| {
            let k = kind_of(row);
            (row.name.as_str(), k, r.block(&row.name, props(row, k), Piece { row, k, open: open.clone() }))
        })
        .collect();
    let ty = |k: K| BlockEntityType::new(list.iter().filter(|b| b.1 == k).map(|b| b.2).collect(), 9, "").not_container().synced();
    // 桶里的料和酒跟着桶一起没了，不掉出来
    r.block_entity("barrel", ty(K::Barrel).data::<Barrel>().ticker(barrel::tick).pre_remove_side_effects(|c, p, _| c.edits().entity(p).items.iter_mut().for_each(|s| *s = None)));
    r.block_entity("tap", BlockEntityType::new(list.iter().filter(|b| b.1 == K::Tap).map(|b| b.2).collect(), 9, "").not_container().data::<Tap>().ticker(tap::tick));
    r.block_entity("pressing_tub", ty(K::Tub).data::<Tub>());
    r.block_entity("shaker", ty(K::Shaker).data::<Mix>());
    r.block_entity("signature_cocktail", ty(K::Signature).data::<Mix>());
    r.block_entity("chalkboard", ty(K::Chalk).data::<Board>());
    r.block_entity("sandwich_board", ty(K::Sandwich).data::<Board>());
    for (name, k) in [
        ("drink", K::Drink),
        ("bar_stool", K::Stool),
        ("bar_cabinet", K::BarCabinet),
        ("cellar_cabinet", K::Cellar),
        ("tilted_rack", K::Tilted),
        ("circular_rack", K::Circular),
        ("holder", K::Holder),
        ("glassware_holder", K::GlassHolder),
    ] {
        r.block_entity(name, ty(k));
    }

    r.on::<BlockDrops>(Prio::First, |ev, ctx| {
        let id = ev.state;
        // 一样东西占几格的，只有一格掉
        let part = match kind(id) {
            K::Barrel => !barrel::is_main(id),
            K::Chalk | K::Sandwich | K::Ladder => half(id, "top"),
            K::Lamp => half(id, "lower"),
            K::Grape => num(id, "age") < 5,
            _ => false,
        };
        if part {
            ev.drops.clear();
            return;
        }
        let mixed = |item: &str| st(item, 1).map(|s| ev.block_entity.get::<Mix>().map_or(s.clone(), |m| m.write(s)));
        match kind(id) {
            // 熟的葡萄三成机会多一串青的
            K::Grape if ctx.random() < 0.3 => ev.drops.extend(st("green_grape", 1)),
            K::Bottle if block_name(id) == Some("water_bottle") => ev.drops = bottles::water_bottle().into_iter().collect(),
            K::Signature => ev.drops = mixed("signature_cocktail").into_iter().collect(),
            K::Shaker => ev.drops = mixed("shaker").into_iter().collect(),
            _ => {}
        }
    });
    list.into_iter().map(|(n, _, b)| (n, b)).collect()
}
