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
