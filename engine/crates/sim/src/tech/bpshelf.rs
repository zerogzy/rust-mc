//! 蓝图架（BlueprintShelfBlockEntity）：9 格、每格放一张工程师蓝图；点哪一格放 / 取哪一格，放着的格子是方块属性 blueprint_i（模型按它画）。
//! 打掉连东西带走（GENERIC_ITEMS），放下装回来。没有物品接口（漏斗不认）。

use glam::{DVec3, IVec3};
use world::BlockId;

use crate::item::{Slot, Stack};
use crate::level::Event;
use crate::place::{DOWN, Edits, N, S, UP, W, withb};
use crate::uses::Hand;

pub const SLOTS: usize = 9;

/// getTargetedSlot：点的面上按 3×3 分格（上面按 z，别的按 y；第一行是上面那行）。
pub fn targeted(side: usize, hit: DVec3) -> usize {
    let u = match side {
        S => hit.x,
        DOWN | UP | N => 1.0 - hit.x,
        W => hit.z,
        _ => 1.0 - hit.z,
    } as f32;
    let v = if side == UP { hit.z } else { hit.y } as f32;
    (u * 3.0).floor().clamp(0.0, 2.0) as usize + if v < 0.33 { 6 } else if v < 0.66 { 3 } else { 0 }
}

fn contents(packs: &[Vec<Slot>], s: &Stack) -> Vec<Slot> {
    let mut v = (s.tag as usize).checked_sub(1).and_then(|i| packs.get(i)).cloned().unwrap_or_default();
    v.resize(SLOTS, None);
    v
}

impl Edits<'_> {
    /// interact：格子里有就拿走（空手拿到手上，拿着东西就掉在玩家那里），没有且拿着蓝图就放一张。
    pub(crate) fn bpshelf_use(&mut self, p: IVec3, id: BlockId, side: usize, hit: DVec3, h: &mut Hand) -> Option<bool> {
        let slot = targeted(side, hit);
        let be = self.entity(p);
        be.items.resize(SLOTS, None);
        if let Some(s) = self.entity(p).items[slot].take() {
            match h.held {
                None => *h.held = Some(s),
                Some(_) => self.lv.events.push(Event::Throw { pos: h.eye - DVec3::new(0.0, 1.62, 0.0), vel: DVec3::ZERO, stack: s }),
            }
            self.set(p, withb(id, &format!("blueprint_{slot}"), false));
            return Some(true);
        }
        match *h.held {
            Some(s) if s.name() == "blueprint" => {
                self.entity(p).items[slot] = Some(Stack { count: 1, ..s });
                h.spend();
                self.set(p, withb(id, &format!("blueprint_{slot}"), true));
                Some(true)
            }
            // FAIL：交给手里的东西
            _ => Some(false),
        }
    }

    /// getBlockEntityDrop：带着里面的蓝图。
    pub(crate) fn bpshelf_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        let item = Stack::named(world::blocks::reg().block(id).name, 1)?;
        let items = self.lv.entities.get_mut(&p).map(|b| std::mem::take(&mut b.items)).unwrap_or_default();
        let tag = self.lv.pack(items);
        Some(vec![Stack { tag, ..item }])
    }

    /// onBEPlaced：装回去（方块属性跟着）。
    pub(crate) fn bpshelf_placed(&mut self, p: IVec3, s: Stack) {
        let items = contents(&self.lv.packs, &s);
        let mut id = self.get(p);
        for (i, x) in items.iter().enumerate() {
            id = withb(id, &format!("blueprint_{i}"), x.is_some());
        }
        self.entity(p).items = items;
        self.set(p, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots() {
        // 朝北那面（-z）：左上角是 x 大的那边
        assert_eq!(targeted(N, DVec3::new(0.9, 0.9, 0.0)), 0);
        assert_eq!(targeted(N, DVec3::new(0.1, 0.1, 0.0)), 8);
        assert_eq!(targeted(UP, DVec3::new(0.5, 1.0, 0.5)), 4);
    }
}
