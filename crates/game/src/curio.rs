//! 饰品栏：有哪几格，鞘翅和背包怎么戴。每格能放什么（要查枪）、界面、画法在 `client`。

use crate::inventory::{Inventory, Slot, Stack};
use world::BlockId;

pub const BACK: usize = 0;
pub const BELT: usize = 1;
pub const CHARM: std::ops::Range<usize> = 2..5;
pub const ARMS: usize = 5;
pub const LEGS: usize = 6;
pub const HOOD: usize = 7;
pub const TOP: usize = 8;
pub const PANTS: usize = 9;
pub const COUNT: usize = 10;

#[derive(Clone)]
pub struct Curios {
    pub slots: [Slot; COUNT],
    /// 小眼睛关掉的：戴着但不显示。
    pub hidden: [bool; COUNT],
}

impl Default for Curios {
    fn default() -> Self {
        Self { slots: [None; COUNT], hidden: [false; COUNT] }
    }
}

pub fn elytra(s: &Stack) -> bool {
    s.name() == "elytra"
}

/// 是枪的话能不能放腰带。
pub fn gun_fits(id: BlockId) -> Option<bool> {
    crate::guns::data::gun_of(id).map(|g| g.dual || g.pistol)
}

/// 饰品栏第 `k` 格能不能放 `id`。
pub fn fits(k: usize, id: BlockId, guns: crate::menu::GunFits) -> bool {
    let n = sim::item::name(id);
    match k {
        _ if !world::old::on("curios") => false,
        BACK => n == "elytra" || guns(id).is_some() || sim::backpack::is_backpack(id) || crate::wear::fits_curio(BACK, id),
        BELT => guns(id) == Some(true),
        ARMS | LEGS | HOOD | TOP | PANTS => crate::wear::fits_curio(k, id),
        _ => matches!(n, "compass" | "clock" | "filled_map"),
    }
}

impl Inventory {
    /// 手里的能不能和第 k 格的枪对调：那格有枪，或者空着而手里的放得进去（背上是鞘翅就不行）。
    pub fn can_draw(&self, k: usize) -> bool {
        match self.curios.slots.get(k) {
            Some(Some(s)) => gun_fits(s.id).is_some(),
            Some(None) => self.selected_stack().is_some_and(|s| fits(k, s.id, gun_fits)),
            None => false,
        }
    }

    /// 手里的和第 k 格的枪对调：拔出来 / 收回去。手里是别的东西就先找个空的快捷格，没有就把它塞回背包。
    /// 返回 false = 没地方放。
    pub fn draw(&mut self, k: usize) -> bool {
        let held = self.items[self.selected];
        let gun = held.is_some_and(|s| gun_fits(s.id).is_some() && fits(k, s.id, gun_fits));
        if gun || held.is_none() {
            std::mem::swap(&mut self.items[self.selected], &mut self.curios.slots[k]);
            return true;
        }
        if self.curios.slots[k].is_none() {
            return true;
        }
        if let Some(n) = (0..9).map(|i| (self.selected + i) % 9).find(|&i| self.items[i].is_none()) {
            self.selected = n;
        } else if let Some(n) = (9..36).find(|&i| self.items[i].is_none()) {
            self.items.swap(self.selected, n);
        } else {
            return false;
        }
        self.items[self.selected] = self.curios.slots[k].take();
        true
    }

    /// 飞的时候用的那副鞘翅：背饰格优先，坏了就看胸口那格。
    pub fn wings(&mut self) -> Option<&mut Slot> {
        let good = |s: &Slot| s.is_some_and(|s| elytra(&s) && !s.broken());
        [&mut self.curios.slots[BACK], &mut self.armor[2]].into_iter().find(|s| good(s))
    }

    /// 背上画哪个背包（PlayerInventoryProvider.getBackpackFromRendered：先饰品栏，再胸甲栏）。
    /// 饰品栏的背包，胸口又穿着东西就离背远一点（BackpackLayerRenderer：−0.35，平常 −0.3）。
    pub fn worn_backpack(&self) -> Option<(BlockId, u32, f32)> {
        let c = &self.curios;
        let pack = |s: &Slot| s.filter(|s| sim::backpack::is_backpack(s.id));
        if let Some(s) = pack(&c.slots[BACK]).filter(|_| !c.hidden[BACK]) {
            return Some((s.id, s.tag, if self.armor[2].is_some() { -0.35 } else { -0.3 }));
        }
        pack(&self.armor[2]).map(|s| (s.id, s.tag, -0.3))
    }

    /// 右键穿鞘翅：有饰品栏时，背上空着（或者就是鞘翅）就戴背上，背着枪就穿胸口；没有时穿胸口。返回换下来的。
    pub fn wear_wings(&mut self, s: Stack) -> Slot {
        let back = &mut self.curios.slots[BACK];
        let to = if world::old::on("curios") && back.is_none_or(|b| elytra(&b)) { back } else { &mut self.armor[2] };
        to.replace(s)
    }
}
