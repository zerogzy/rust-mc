//! 登记方块和方块实体；放下去、右键、拆掉、长大时各找谁。

use kaleidoscope_cookery::hand::*;
use kaleidoscope_cookery::table::Row;
use modapi::building::sim::behavior::over;
use modapi::dir::*;
use modapi::{
    AIR, BlockBehaviour, BlockCtx, BlockDrops, BlockEntityType, BlockId, BlockKey, BlockProps, BlockView, Box6, DVec3, FluidState, Hit, IVec3, InsideEntity, InteractionResult, PlaceCtx, Player, Prio, Registrar, Rotation, Slot,
    Stack, StateView, Support, reg,
};
use std::sync::LazyLock;

use crate::kit::Kit;
use crate::skewer::make;
use crate::table::{NS, TABLE, boxes, own_sound, state_of};
use crate::{book, crops, grill, plate, press, rack, spice};

/// 有自己行为的几类方块。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum K {
    None,
    Grill,
    Bottle,
    Vat,
    Press,
    Rack,
    Recipe,
    Plate,
    /// 菜籽、洋葱、红薯：和小麦一样。
    Crop,
    Houttuynia,
    Log,
    Leaves,
    Sapling,
    /// 流体方块，由 `fluids` 登记。
    Oil,
}

fn kind_of(name: &str) -> K {
    match name {
        "grill" => K::Grill,
        "seasoning_bottle" => K::Bottle,
        "big_vat" => K::Vat,
        "oil_press" => K::Press,
        "advanced_rack" => K::Rack,
        "skewer_recipe" => K::Recipe,
        "skewer_plate" => K::Plate,
        "houttuynia_crop" => K::Houttuynia,
        "pepper_log" => K::Log,
        "pepper_leaves" => K::Leaves,
        "pepper_sapling" => K::Sapling,
        n if n.ends_with("_crop") => K::Crop,
        n if n.ends_with("_oil") => K::Oil,
        _ => K::None,
    }
}

/// 按方块下标。
static KINDS: LazyLock<Vec<K>> = LazyLock::new(|| reg().blocks.iter().map(|b| b.name.strip_prefix(NS).map_or(K::None, kind_of)).collect());

pub fn kind(id: BlockId) -> K {
    KINDS[reg().state(id).block as usize]
}

struct Piece {
    row: &'static Row,
    k: K,
}

/// 引擎当成那种原版方块的：规则由引擎做，这里只改不一样的。
fn engine_class(k: K) -> bool {
    matches!(k, K::Crop | K::Houttuynia | K::Log | K::Leaves)
}

/// 串谱后面那面墙还在。
fn hangs(v: &BlockView, id: BlockId, p: IVec3) -> bool {
    let f = facing_of(id);
    v.is_face_sturdy(p + vec(opposite(f)), f, Support::Full)
}

impl BlockBehaviour for Piece {
    fn overrides(&self) -> u32 {
        match self.k {
            K::Houttuynia => over::CAN_SURVIVE | over::PLACED_BY,
            K::Leaves => over::RANDOM_TICK | over::USE_WITHOUT_ITEM | over::PLACED_BY,
            _ => 0,
        }
    }

    fn use_item_on(&self, c: &mut BlockCtx, _: Slot, id: BlockId, p: IVec3, _: &Player, _: Hit) -> InteractionResult {
        match self.k {
            K::Grill => grill::use_grill(c, p, id),
            K::Bottle => spice::use_bottle(c, p),
            K::Vat => press::use_vat(c, p),
            K::Press => press::use_press(c, p),
            K::Rack => {
                rack::open(c, p);
                InteractionResult::Success
            }
            K::Recipe => book::use_block(c, p),
            // 副手的空手点不算；潜行时交给拆串
            K::Plate if offhand(c) => InteractionResult::Pass,
            K::Plate => plate::use_plate(c, p),
            _ => InteractionResult::TryEmptyHand,
        }
    }

    fn use_without_item(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, _: &Player, _: Hit) -> InteractionResult {
        if self.k == K::Leaves { crops::pick_pepper(c, p, id) } else { InteractionResult::Pass }
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let (id, p, v) = (c.default, c.pos, &c.view);
        let front = opposite(c.horizontal_direction());
        Some(match self.k {
            K::Grill => withb(face(id, front), "legged", !floor(v, p)),
            K::Bottle if c.clicked_face() != UP || !floor(v, p) => return None,
            K::Bottle | K::Press | K::Rack => face(id, front),
            _ => id,
        })
    }

    fn set_placed_by(&self, c: &mut BlockCtx, p: IVec3, id: BlockId) {
        match self.k {
            K::Houttuynia => crops::houttuynia_placed(c, p, id),
            K::Leaves => drop(c.set(p, withb(id, "persistent", true))),
            _ => {}
        }
    }

    fn can_survive(&self, v: &BlockView, id: BlockId, p: IVec3) -> bool {
        match self.k {
            K::Houttuynia => crops::houttuynia_stays(v, p),
            K::Sapling => crops::sapling_stays(v, p),
            K::Bottle => floor(v, p),
            K::Recipe => hangs(v, id, p),
            _ => true,
        }
    }

    fn update_shape(&self, v: &BlockView, id: BlockId, p: IVec3, d: usize, _: BlockId) -> BlockId {
        match self.k {
            K::Grill if d == DOWN => withb(id, "legged", !floor(v, p)),
            K::Bottle if d == DOWN && !floor(v, p) => AIR,
            K::Recipe | K::Sapling if !self.can_survive(v, id, p) => AIR,
            _ => id,
        }
    }

    fn random_tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        match self.k {
            K::Leaves => crops::leaves_grow(c, p, id),
            K::Sapling => crops::sapling_ticks(c, p, id),
            _ => {}
        }
    }

    fn is_valid_bonemeal_target(&self, _: &BlockView, _: IVec3, _: BlockId) -> bool {
        self.k == K::Sapling
    }

    fn perform_bonemeal(&self, c: &mut BlockCtx, p: IVec3, id: BlockId) {
        if self.k == K::Sapling && c.random_float() < 0.45 {
            crops::sapling_grows(c, p, id);
        }
    }

    fn step_on(&self, e: &mut dyn InsideEntity, _: BlockId, _: IVec3) {
        if self.k == K::Leaves {
            crops::sting(e);
        }
    }

    fn stuck_multiplier(&self, _: BlockId) -> Option<DVec3> {
        (self.k == K::Leaves).then(|| DVec3::new(0.8, 0.75, 0.8))
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        boxes(state_of(self.row, s)[1]).to_vec()
    }

    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        boxes(state_of(self.row, s)[0]).to_vec()
    }

    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        Some(state_of(self.row, s)[2] as u8)
    }

    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        if s.get("waterlogged") == Some("true") { FluidState::Water } else { FluidState::Empty }
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turn_state(state, rotation.quarters())
    }
}

/// 放下去时，把物品带着的东西装进方块实体。
pub fn fill(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    match kind(c.get(p)) {
        K::Bottle => spice::placed(c, p, s),
        K::Vat => press::vat_placed(c, p, s),
        K::Rack => {
            be(c, p).items = unpack(s, rack::RACK * 2);
            rack::sync(c, p);
        }
        _ => {}
    }
}

/// 各方块掉什么。
fn drops(k: K, items: &[Slot], data: &[u16; 4], kit: &Kit, now: u64) -> Option<Vec<Stack>> {
    let held = || items.iter().copied().flatten();
    Some(match k {
        K::Grill => [make("grill", 1)].into_iter().chain(grill::drops(data, kit, now, items)).collect(),
        K::Bottle | K::Recipe => held().collect(),
        K::Vat => vec![press::vat_item(make("big_vat", 1), data)],
        K::Press => [make("oil_press", 1)].into_iter().chain(held()).collect(),
        K::Rack => vec![pack(make("advanced_rack", 1), items)],
        K::Plate => held().next().map(|_| plate::packed_with(make("skewer_plate", 1), &held().collect::<Vec<_>>())).into_iter().collect(),
        _ => return None,
    })
}

/// 登记全部方块：(名字, 键)。
pub fn register(r: &mut Registrar) -> Vec<(&'static str, BlockKey)> {
    let list: Vec<_> = TABLE
        .blocks
        .iter()
        .map(|row| (row, kind_of(&row.name)))
        .filter(|b| b.1 != K::Oil)
        .map(|(row, k)| {
            let p: BlockProps = row.block_props(own_sound);
            let p = if engine_class(k) { p.engine_class(row.chain()) } else { p.extends(row.chain()) };
            (row.name.as_str(), k, r.block(&row.name, p, Piece { row, k }))
        })
        .collect();
    let of = |k: K| list.iter().filter(|b| b.1 == k).map(|b| b.2).collect::<Vec<_>>();
    // 里面的东西由掉落算，不另外撒出来
    let own = |k: K, slots: u8, title: &'static str| BlockEntityType::new(of(k), slots, title).not_container().synced().pre_remove_side_effects(|c: &mut BlockCtx, p, _| be(c, p).items.fill(None));
    r.block_entity("grill", own(K::Grill, 9, "").data::<Kit>().ticker(grill::tick));
    r.block_entity("seasoning_bottle", own(K::Bottle, 9, ""));
    r.block_entity("big_vat", own(K::Vat, 9, ""));
    r.block_entity("oil_press", own(K::Press, 9, "").data::<Kit>().ticker(|c, p, _| press::tick(c, p)));
    r.block_entity("advanced_rack", own(K::Rack, 18, "container.kaleidoscope_grilling.advanced_rack").data::<Kit>().ticker(|c, p, _| rack::tick(c, p)));
    r.block_entity("skewer_recipe", own(K::Recipe, 9, ""));
    r.block_entity("skewer_plate", own(K::Plate, 9, ""));

    r.on::<BlockDrops>(Prio::First, |ev, ctx| {
        let k = kind(ev.state);
        if k == K::None {
            return;
        }
        let (items, data) = ctx.block_entity(ev.pos).map_or((Vec::new(), [0; 4]), |b| (b.items.clone(), b.data));
        let kit = ctx.block_entity(ev.pos).and_then(|b| b.extra.get::<Kit>()).cloned().unwrap_or_default();
        if let Some(list) = drops(k, &items, &data, &kit, ctx.game_time()) {
            ev.drops = list;
        }
    });
    list.into_iter().map(|(n, _, b)| (n, b)).collect()
}

