//! 登记方块：玉米、野玉米、玉米片拼盘、爆米花桶，两种整块的。

use farmersdelight::feasts::{Feast, take_serving};
use farmersdelight::hand::*;
use farmersdelight::plants::{wild_meal, wild_stays};
use farmersdelight::table::Row;
use modapi::dir::*;
use modapi::{AIR, BlockBehaviour, BlockCtx, BlockId, BlockKey, BlockView, Box6, ComparatorCtx, Hit, IVec3, InteractionResult, PlaceCtx, Player, Registrar, Rotation, Slot, Stack, StateView, Support};

use crate::{NS, TABLE, corn};

#[derive(Clone, Copy, PartialEq, Eq)]
enum K {
    None,
    Corn,
    Wild,
    Nachos,
    Popcorn,
}

fn kind_of(row: &Row) -> K {
    match row.classes.first().map(String::as_str) {
        Some("CornCrop") => K::Corn,
        Some("WildCropBlock") => K::Wild,
        Some("NachosBlock") => K::Nachos,
        Some("PopcornBoxBlock") => K::Popcorn,
        _ => K::None,
    }
}

struct Piece {
    row: &'static Row,
    k: K,
}

fn st(name: &str) -> Slot {
    Stack::named(&format!("{NS}{name}"), 1)
}

/// PopcornBoxBlock.takeServing：空手抓，抓完给一张纸、盒子没了。
fn grab(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let n = num(id, "servings");
    if n == 0 {
        sound(c.edits(), p, "block.wool.break", 0.8, 0.8);
        c.destroy_block(p, true);
        return InteractionResult::Success;
    }
    if held(c).is_some() {
        say(c, "corn_delight.block.popcorn.bearhand");
        return InteractionResult::Pass;
    }
    if let Some(s) = st("caramel_popcorn") {
        c.give(s);
    }
    if n == 1 {
        if let Some(s) = Stack::named("paper", 1) {
            c.give(s);
        }
        c.set(p, AIR);
    } else {
        c.set(p, set_num(id, "servings", n - 1));
    }
    sound(c.edits(), p, "item.armor.equip_generic", 1.0, 1.0);
    InteractionResult::Success
}

impl BlockBehaviour for Piece {
    fn use_item_on(&self, c: &mut BlockCtx, _: Slot, id: BlockId, p: IVec3, _: &Player, _: Hit) -> InteractionResult {
        match self.k {
            K::Nachos => take_serving(c, p, id, &Feast { serving: |_, _| st("nachos_bowl"), leftovers: true }),
            K::Popcorn => grab(c, p, id),
            _ => InteractionResult::TryEmptyHand,
        }
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(if matches!(self.k, K::Nachos | K::Popcorn) { face(c.default, opposite(c.horizontal_direction())) } else { c.default })
    }

    fn can_survive(&self, v: &BlockView, _: BlockId, p: IVec3) -> bool {
        match self.k {
            K::Corn => corn::stays(v, p),
            K::Wild => wild_stays(v, p),
            K::Nachos | K::Popcorn => v.is_face_sturdy(p + vec(DOWN), UP, Support::Rigid),
            K::None => true,
        }
    }

    fn update_shape(&self, v: &BlockView, id: BlockId, p: IVec3, d: usize, _: BlockId) -> BlockId {
        if d == DOWN && !self.can_survive(v, id, p) { AIR } else { id }
    }

    fn is_valid_bonemeal_target(&self, v: &BlockView, p: IVec3, id: BlockId) -> bool {
        match self.k {
            K::Corn => corn::can_grow(v, p, id),
            K::Wild => true,
            _ => false,
        }
    }

    fn perform_bonemeal(&self, c: &mut BlockCtx, p: IVec3, id: BlockId) {
        if self.k == K::Corn { corn::meal(c.edits(), p, id) } else { wild_meal(c.edits(), p, id) }
    }

    fn random_tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        if self.k == K::Corn {
            corn::grow(c.edits(), p, id);
        }
    }

    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        matches!(self.k, K::Nachos | K::Popcorn)
    }

    fn get_analog_output_signal(&self, _: &ComparatorCtx, id: BlockId, _: IVec3, _: usize) -> u8 {
        num(id, "servings") as u8
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        TABLE.shapes[self.row.state(s)[1] as usize].clone()
    }

    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        TABLE.shapes[self.row.state(s)[0] as usize].clone()
    }

    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        Some(self.row.state(s)[2] as u8)
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turn_state(state, rotation.quarters())
    }
}

/// 登记全部方块：(名字, 键)。
pub fn register(r: &mut Registrar, rows: &'static [Row]) -> Vec<(&'static str, BlockKey)> {
    rows.iter()
        .map(|row| {
            let k = kind_of(row);
            let p = row.block_props();
            let p = match k {
                K::None => p.engine_class(row.chain()),
                K::Wild => p.flammable(60, 100).extends(row.chain()),
                _ => p.extends(row.chain()),
            };
            (row.name.as_str(), r.block(&row.name, p, Piece { row, k }))
        })
        .collect()
}
