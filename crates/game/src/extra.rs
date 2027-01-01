//! 模组给玩家加的格子（[`sim::hooks::SlotType`]）里的东西怎么用：鞘翅、背着的背包。

use crate::inventory::{Inventory, Slot, Stack};
use sim::hooks::SlotTable;
use world::BlockId;

pub const BACK: &str = "curios:back";
pub const BELT: &str = "curios:belt";

/// 第 `k` 格放不放得进 `id`；没有这一格是假。
pub fn fits(t: &SlotTable, k: usize, id: BlockId) -> bool {
    t.fits(k, id)
}

pub fn elytra(s: &Stack) -> bool {
    s.name() == "elytra"
}

impl Inventory {
    /// 飞的时候用的那副鞘翅：额外的格子优先，坏了就看胸口那格。
    pub fn wings(&mut self) -> Option<&mut Slot> {
        let good = |s: &Slot| s.clone().is_some_and(|s| elytra(&s) && !s.broken());
        match self.extra.wings().into_iter().find(|&k| good(&self.extra.slots[k])) {
            Some(k) => Some(&mut self.extra.slots[k]),
            None => Some(&mut self.armor[2]).filter(|s| good(s)),
        }
    }

    /// 背上画哪件物品（[`sim::item_behavior::ItemBehaviour::worn_on_back`]，先饰品栏，再胸甲栏）。
    /// 饰品栏的，胸口又穿着东西就离背远一点（BackpackLayerRenderer：−0.35，平常 −0.3）。
    pub fn worn_on_back(&self) -> Option<(Stack, f32)> {
        let worn = |s: Slot| s.filter(|s| sim::item_behavior::of(s.id).is_some_and(|b| b.worn_on_back()));
        if let Some(s) = worn(self.extra.shown(BACK)) {
            return Some((s, if self.armor[2].is_some() { -0.35 } else { -0.3 }));
        }
        worn(self.armor[2].clone()).map(|s| (s, -0.3))
    }

    /// 右键穿鞘翅：额外的格子能放鞘翅、空着（或者就是鞘翅）就戴那里，占着别的就穿胸口。返回换下来的。
    pub fn wear_wings(&mut self, s: Stack) -> Slot {
        let k = self.extra.wings().into_iter().find(|&k| self.extra.slots[k].clone().is_none_or(|b| elytra(&b)));
        k.map_or(&mut self.armor[2], |k| &mut self.extra.slots[k]).replace(s)
    }
}
