//! 串盘（SkewerPlateBlock、SkewerPlateItem、SkewerPlatePlacement）：方块实体 items[0..5] 挤在前面。

use kaleidoscope_cookery::hand::*;
use modapi::dir::*;
use modapi::{BlockCtx, BlockId, BlockView, IVec3, InteractionResult, Slot, Stack, player::flag, reg};

use crate::skewer::is_skewer;
use crate::table::base;

pub const PLATE: usize = 5;

/// 盘子物品里的串。
pub fn items(s: &Stack) -> Vec<Stack> {
    unpack(s, PLATE).into_iter().flatten().filter(is_skewer).collect()
}

pub fn packed_with(s: Stack, list: &[Stack]) -> Stack {
    pack(s, &list.iter().cloned().map(Some).collect::<Vec<_>>())
}

/// 碰撞是整格的，或者是森罗的桌子。
pub fn firm(id: BlockId) -> bool {
    kaleidoscope_cookery::blocks::kind(id) == kaleidoscope_cookery::blocks::K::Table || reg().state(id).flag(flag::COLLISION_FULL)
}

/// 能不能在这个面上摆：实心方块、森罗的桌子顶上，上面空着。
pub fn fits_on(v: &BlockView, clicked: IVec3, side: usize) -> bool {
    side == UP && firm(v.get(clicked)) && replaceable(v.get(clicked + IVec3::Y))
}

/// SkewerPlatePlacement.place：上面一格放个盘子，装上这些串。
pub fn place(c: &mut BlockCtx, clicked: IVec3, side: usize, yaw: f32, list: Vec<Stack>) -> bool {
    if list.is_empty() || !fits_on(&c.view(), clicked, side) {
        return false;
    }
    let at = clicked + IVec3::Y;
    c.set(at, face(base("skewer_plate"), from_yaw(yaw)));
    let mut items: Vec<Slot> = list.into_iter().take(PLATE).map(|s| s.with(1)).collect();
    items.resize(9, None);
    be(c, at).items = items;
    sound(c, at, "block.wood.place", 0.8, 1.0);
    true
}

pub fn use_plate(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let n = be(c, p).items.iter().flatten().count();
    let Some(h) = held(c) else {
        // 空手拿走最后放的那串
        let Some(s) = n.checked_sub(1).and_then(|i| be(c, p).items[i].take()) else { return InteractionResult::Pass };
        c.set_held(Some(s));
        sound(c, p, "entity.item_frame.remove_item", 0.8, 1.0);
        return InteractionResult::Success;
    };
    if !is_skewer(&h) || n >= PLATE {
        return InteractionResult::Consume;
    }
    be(c, p).items[n] = h.with(1);
    spend(c, 1);
    sound(c, p, "entity.item_frame.add_item", 0.8, 1.0);
    InteractionResult::Success
}
