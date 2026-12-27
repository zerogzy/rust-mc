//! 模组给玩家加的格子（[`sim::hooks::SlotType`]）里的东西怎么用：枪的拔出收起、鞘翅、背着的背包。

use crate::inventory::{Inventory, Slot, Stack};
use sim::hooks::SlotTable;
use world::BlockId;

/// 枪、精妙背包、WarBorn 还在引擎里，放得进饰品栏的东西收在 [`old`]。它们各自搬成模组时换成
/// `Registrar::slot_items`，这里的几行跟着删。
pub const BACK: &str = "curios:back";
pub const BELT: &str = "curios:belt";
pub const ARMS: &str = "curios:arms";
pub const LEGS: &str = "curios:legs";
pub const HOOD: &str = "curios:ghillie_hood";
pub const TOP: &str = "curios:ghillie_top";
pub const PANTS: &str = "curios:ghillie_pants";

fn old(slot: &str, id: BlockId) -> bool {
    match slot {
        BACK => gun(id).is_some() || sim::backpack::is_backpack(id) || crate::wear::fits_extra(slot, id),
        BELT => gun(id) == Some(true),
        _ => crate::wear::fits_extra(slot, id),
    }
}

/// 是枪的话能不能放腰带。
pub fn gun(id: BlockId) -> Option<bool> {
    crate::guns::data::gun_of(id).map(|g| g.dual || g.pistol)
}

/// 第 `k` 格放不放得进 `id`；没有这一格是假。
pub fn fits(t: &SlotTable, k: usize, id: BlockId) -> bool {
    t.fits(k, id) || t.slots().get(k).is_some_and(|s| old(s.id.as_str(), id))
}

pub fn elytra(s: &Stack) -> bool {
    s.name() == "elytra"
}

impl Inventory {
    /// 手里的能不能和第 k 格的枪对调：那格有枪，或者空着而手里的放得进去（背上是鞘翅就不行）。
    pub fn can_draw(&self, k: usize) -> bool {
        match self.extra.slots.get(k) {
            Some(Some(s)) => gun(s.id).is_some(),
            Some(None) => self.selected_stack().is_some_and(|s| fits(self.extra.table(), k, s.id)),
            None => false,
        }
    }

    /// 手里的和第 k 格的枪对调：拔出来 / 收回去。手里是别的东西就先找个空的快捷格，没有就把它塞回背包。
    /// 返回 false = 没地方放。
    pub fn draw(&mut self, k: usize) -> bool {
        let held = self.items[self.selected];
        let armed = held.is_some_and(|s| gun(s.id).is_some() && fits(self.extra.table(), k, s.id));
        if armed || held.is_none() {
            std::mem::swap(&mut self.items[self.selected], &mut self.extra.slots[k]);
            return true;
        }
        if self.extra.slots[k].is_none() {
            return true;
        }
        if let Some(n) = (0..9).map(|i| (self.selected + i) % 9).find(|&i| self.items[i].is_none()) {
            self.selected = n;
        } else if let Some(n) = (9..36).find(|&i| self.items[i].is_none()) {
            self.items.swap(self.selected, n);
        } else {
            return false;
        }
        self.items[self.selected] = self.extra.slots[k].take();
        true
    }

    /// 飞的时候用的那副鞘翅：额外的格子优先，坏了就看胸口那格。
    pub fn wings(&mut self) -> Option<&mut Slot> {
        let good = |s: &Slot| s.is_some_and(|s| elytra(&s) && !s.broken());
        match self.extra.wings().into_iter().find(|&k| good(&self.extra.slots[k])) {
            Some(k) => Some(&mut self.extra.slots[k]),
            None => Some(&mut self.armor[2]).filter(|s| good(s)),
        }
    }

    /// 背上画哪个背包（PlayerInventoryProvider.getBackpackFromRendered：先饰品栏，再胸甲栏）。
    /// 饰品栏的背包，胸口又穿着东西就离背远一点（BackpackLayerRenderer：−0.35，平常 −0.3）。
    pub fn worn_backpack(&self) -> Option<(BlockId, u32, f32)> {
        let pack = |s: Slot| s.filter(|s| sim::backpack::is_backpack(s.id));
        if let Some(s) = pack(self.extra.shown(BACK)) {
            return Some((s.id, s.tag, if self.armor[2].is_some() { -0.35 } else { -0.3 }));
        }
        pack(self.armor[2]).map(|s| (s.id, s.tag, -0.3))
    }

    /// 右键穿鞘翅：额外的格子能放鞘翅、空着（或者就是鞘翅）就戴那里，占着别的就穿胸口。返回换下来的。
    pub fn wear_wings(&mut self, s: Stack) -> Slot {
        let k = self.extra.wings().into_iter().find(|&k| self.extra.slots[k].is_none_or(|b| elytra(&b)));
        k.map_or(&mut self.armor[2], |k| &mut self.extra.slots[k]).replace(s)
    }
}
