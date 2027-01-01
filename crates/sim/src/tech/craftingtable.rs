//! 沉浸工程的工作台（CraftingTableBlock + CraftingTableBlockEntity + CraftingTableMenu）。
//!
//! 方块实体 items：0..18 存东西（漏斗、传送带能进出的只有这 18 格），18..27 合成格（关了界面也留着），27 = 合出来的（只是显示，拿走才扣料）。

use glam::IVec3;

use crate::item::Stack;
use crate::place::Edits;
use crate::rules::rules;

pub const STORAGE: usize = 18;
pub const GRID0: usize = 18;
pub const OUT: usize = 27;
pub const SLOTS: usize = 28;

impl Edits<'_> {
    /// slotsChanged：按合成格重算产物。
    pub fn craft_table_update(&mut self, p: IVec3) {
        let all = self.lv.enchantments.clone();
        let be = self.entity(p);
        if be.items.len() < SLOTS {
            be.items.resize(SLOTS, None);
        }
        let out = rules().craft_in(&be.items[GRID0..OUT], 3, &all);
        if be.items[OUT] != out {
            be.items[OUT] = out;
            self.lv.mark(p);
        }
    }

    /// ResultSlot.onTake：合成格每格吃一个（留下空桶之类），返回 (产物, 放不回格子的剩余)。
    pub fn craft_table_take(&mut self, p: IVec3) -> Option<(Stack, Vec<Stack>)> {
        self.craft_table_update(p);
        let be = self.entity(p);
        let out = be.items[OUT].clone()?;
        let spill = rules().consume(&mut be.items[GRID0..OUT]);
        self.craft_table_update(p);
        Some((out, spill))
    }
}
