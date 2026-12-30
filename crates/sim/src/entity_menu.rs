//! 对着生物的菜单（openspec 变更 vanilla-extra-villagers，design.md D9），照 26.3 `Merchant`、`MerchantMenu` 的用法。
//!
//! 有哪些格子写在 [`crate::menu::MenuType`] 里：原料格 `SlotAt::Input`、结果格 `SlotAt::Result`、玩家的格子。原料格里的
//! 东西和工作台、铁砧的一样在玩家那边放着，关掉时还给玩家。规则是 [`EntityMenu`]：每打开一次造一个，只在权威一侧；
//! 点格子时只动它自己手里的那份，点完再由 [`EntityMenu::commit`] 办到生物身上。

use crate::commands::{Done, EntityId, Trigger};
use crate::item::{Slot, Stack};
use crate::menu::MenuKey;
use crate::mob::{Mob, Mobs};
use crate::text::Text;

/// 一种对着生物的菜单的规则。
pub trait EntityMenu: Send + Sync {
    /// 照生物现在的样子抄一份：打开时、每刻末尾、每次点之前都会叫，多叫几次结果要一样。
    fn refresh(&mut self, m: &Mob);
    /// 生物活着、离得够近以外，还能不能开着。`player` 是开着它的玩家的实体编号。
    fn still_valid(&self, _m: &Mob, _player: u32) -> bool {
        true
    }
    /// 原料格第 `input` 格收不收。`stack` 的数量总是 1。
    fn may_place(&self, _input: usize, _stack: &Stack) -> bool {
        true
    }
    /// 现在的原料能出什么。
    fn result(&mut self, inputs: &[Slot]) -> Slot;
    /// 按着 Shift 把结果搬进物品栏了，还没算拿走（`Slot.setByPlayer` 的 `Container.setChanged`）。
    fn result_moved(&mut self, _inputs: &[Slot]) {}
    /// 拿走了一份结果：用掉原料（`MerchantResultSlot.onTake`）。
    fn take(&mut self, inputs: &mut [Slot]);
    /// 界面发来的按钮。`id` 是网络上来的，什么数都可能，用它当下标前先查。
    fn button(&mut self, _id: i32, _items: &mut MenuItems) {}
    /// 点完、按完以后，把这一次做的事办到生物身上。
    fn commit(&mut self, _c: &mut EntityMenuCtx) {}
    /// 关掉了（`AbstractContainerMenu.removed`），这时生物可能已经不在了。
    fn closed(&mut self, _c: &mut EntityMenuCtx) {}
    /// 界面的标题，打开时问一次；没有的照菜单类型的翻译键 `container.<命名空间>.<路径>`。
    fn title(&self) -> Option<Text> {
        None
    }
    /// 多发给开着它的客户端的数据；变了才发。
    fn extra(&self) -> Vec<u8> {
        Vec::new()
    }
}

impl std::fmt::Debug for dyn EntityMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EntityMenu")
    }
}

/// 实体类登记的一种菜单：哪一种、怎么造它的规则。
pub type EntityMenuEntry = (MenuKey, fn() -> Box<dyn EntityMenu>);

/// 按钮能动的格子。
pub struct MenuItems<'a> {
    /// 原料格。
    pub inputs: &'a mut [Slot],
    /// 玩家物品栏：0..9 快捷栏，9..36 背包。
    pub inventory: &'a mut [Slot],
}

impl MenuItems<'_> {
    /// `moveItemStackTo` 往玩家的 36 格搬（背包在前、快捷栏在后；`reverse` 时反过来）：先补满同种的，再放空格。返回剩下的。
    pub fn move_to_inventory(&mut self, stack: Stack, reverse: bool) -> Slot {
        let mut order: Vec<usize> = (9..36).chain(0..9).collect();
        if reverse {
            order.reverse();
        }
        let mut left = stack.count;
        for &k in &order {
            if let Some(s) = self.inventory[k].clone().filter(|s| s.same(&stack)) {
                let n = left.min(s.max().saturating_sub(s.count));
                self.inventory[k] = s.with(s.count + n);
                left -= n;
            }
        }
        if left > 0
            && let Some(&k) = order.iter().find(|&&k| self.inventory[k].is_none())
        {
            self.inventory[k] = stack.with(left);
            left = 0;
        }
        stack.with(left)
    }
}

/// [`EntityMenu`] 改得到的：全部生物，对着的是哪只，谁开着。
pub struct EntityMenuCtx<'a> {
    pub mobs: &'a mut Mobs,
    /// 对着的生物的编号。
    pub mob: u32,
    /// 开着它的玩家的实体编号。
    pub player: u32,
}

impl EntityMenuCtx<'_> {
    /// 对着的生物；已经不在了是 None。
    pub fn mob(&self) -> Option<&Mob> {
        self.mobs.get(self.mob)
    }

    pub fn mob_mut(&mut self) -> Option<&mut Mob> {
        let i = self.mobs.find(self.mob)?;
        Some(&mut self.mobs.list[i])
    }

    /// 见 [`crate::mob::ai::GoalCtx::roll_offers`]；这一次点击办完就掷好。
    pub fn roll_offers(&mut self, trade_set: &str, done: crate::trading::OffersDone) {
        self.mobs.out.offers.push(crate::trading::OfferRequest { mob: self.mob, trade_set: trade_set.into(), done });
    }

    /// `CriteriaTriggers.TRADE.trigger(player, this, result)`：算开着菜单的这个人的。
    pub fn traded(&mut self, result: Slot) {
        self.mobs.out.done.push((Trigger::VillagerTrade, Done { who: vec![EntityId::Mob(self.mob)], item: result, ..Done::default() }));
    }
}

/// 这种生物登记的菜单 `key` 的规则，造一份；没登记是 None。
pub fn open(m: &Mob, key: MenuKey) -> Option<Box<dyn EntityMenu>> {
    let class = &crate::mob::types::get(m.kind)?.builder.class;
    let mut rule = (class.menus.iter().find(|e| e.0 == key)?.1)();
    rule.refresh(m);
    Some(rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_into_matching_stacks_then_an_empty_slot() {
        let dirt = |n| Stack::named("dirt", n);
        let mut inventory = vec![None; 36];
        (inventory[0], inventory[9]) = (dirt(60), dirt(63));
        let mut items = MenuItems { inputs: &mut [], inventory: &mut inventory };
        assert_eq!(items.move_to_inventory(dirt(10).unwrap(), true), None);
        // 倒着：快捷栏先补满 4 个，背包补 1 个，剩 5 个放最后一个空格
        assert_eq!((inventory[0].clone(), inventory[9].clone(), inventory[8].clone()), (dirt(64), dirt(64), dirt(5)));
    }

    #[test]
    fn returns_what_does_not_fit() {
        let mut inventory = vec![Stack::named("stone", 64); 36];
        let dirt = Stack::named("dirt", 3);
        let mut items = MenuItems { inputs: &mut [], inventory: &mut inventory };
        assert_eq!(items.move_to_inventory(dirt.clone().unwrap(), false), dirt);
    }
}
