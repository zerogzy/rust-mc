//! 玩家物品栏（原版 Inventory）：0..9 快捷栏、9..36 背包、4 格盔甲、副手；外加鼠标上拿着的那一叠和合成格。

pub use sim::item::{Slot, Stack, max_stack};

#[derive(Clone)]
pub struct Inventory {
    /// 0..9 快捷栏，9..36 背包。
    pub items: [Slot; 36],
    /// 脚、腿、胸、头（原版 EquipmentSlot 顺序）。
    pub armor: [Slot; 4],
    pub offhand: Slot,
    pub selected: usize,
    /// 界面里鼠标拿着的。
    pub carried: Slot,
    /// 合成格：背包里用前 4 格（2×2），工作台用 9 格；切石机的原料、铁砧的两格也放这里。关界面时退回来。
    pub craft: [Slot; 9],
    /// 拾取时图标弹跳（popTime，放进格子时设 5，每刻 −1）。
    pub pop: [u8; 36],
    /// 模组给玩家加的格子（`Registrar::player_slots`），没有模组登记时是空的。
    pub extra: sim::hooks::ExtraSlots,
    /// 手被模组占着没有（`Registrar::hands_busy`，carryon-logic design.md D5）：[`crate::bus::apply`] 执行完命令、每刻开头重算。
    /// 占着时快捷栏选中那格锁住、留空。不进存档。
    pub hands: sim::hooks::Hands,
    /// 玩家死了以后物品栏已经掉出去了（[`crate::bus::settle_death`]）；重生时清掉。不进存档。
    pub death_dropped: bool,
}

impl Default for Inventory {
    fn default() -> Self {
        Self { items: [const { None }; 36], armor: [const { None }; 4], offhand: None, selected: 0, carried: None, craft: [const { None }; 9], pop: [0; 36], extra: Default::default(), hands: Default::default(), death_dropped: false }
    }
}

impl Inventory {
    /// Inventory.tick：弹跳计时递减。
    pub fn tick(&mut self) {
        for p in &mut self.pop {
            *p = p.saturating_sub(1);
        }
    }

    pub fn selected_stack(&self) -> Slot {
        self.items[self.selected].clone()
    }

    /// 原版 hasRemainingSpaceForItem。
    fn has_space(s: Slot, o: &Stack) -> bool {
        s.is_some_and(|s| s.same(o) && s.count < Self::slot_max(&s))
    }

    /// 一格最多放几个：`Container.getMaxStackSize(ItemStack)`，物品自己的上限和 99 取小。
    fn slot_max(s: &Stack) -> u8 {
        s.max().min(99)
    }

    /// getSlotWithRemainingSpace：先看选中格，再看副手（40），再 0..36。
    fn slot_with_space(&self, id: &Stack) -> Option<usize> {
        if Self::has_space(self.items[self.selected].clone(), id) {
            return Some(self.selected);
        }
        if Self::has_space(self.offhand.clone(), id) {
            return Some(40);
        }
        (0..36).find(|&i| Self::has_space(self.items[i].clone(), id))
    }

    pub fn free_slot(&self) -> Option<usize> {
        (0..36).find(|&i| self.items[i].is_none() && !(i == self.selected && self.hands.busy))
    }

    fn slot_mut(&mut self, i: usize) -> &mut Slot {
        if i == 40 { &mut self.offhand } else { &mut self.items[i] }
    }

    /// 原版 Inventory.add（无限材料 = 创造模式：放不下也算收下）。返回剩下没放进去的数量。
    pub fn add(&mut self, mut s: Stack, infinite: bool) -> u8 {
        loop {
            let last = s.count;
            let slot = self.slot_with_space(&s).or_else(|| self.free_slot());
            if let Some(i) = slot {
                let dst = self.slot_mut(i);
                let have = dst.clone().map_or(0, |d| d.count);
                let n = s.max().saturating_sub(have).min(s.count);
                *dst = s.with(have + n);
                s.count -= n;
                if i < 36 && n > 0 {
                    self.pop[i] = 5;
                }
            }
            if s.count == 0 || s.count >= last {
                if s.count == last && infinite {
                    return 0;
                }
                return s.count;
            }
        }
    }

    /// 原版 `Inventory.add(ItemStack)`，数量按 `i32` 给（`item.count` 不看）：每一轮填一格，直到放完、或者这一轮一个也没放进去。
    /// 返回值照原版：放完了为真；有一轮没放进去为假，`infinite`（创造模式）时这时丢掉剩下的、为真；`count <= 0` 为假
    /// （vanilla-parity design.md D4）。
    pub fn add_count(&mut self, item: Stack, count: i32, infinite: bool) -> bool {
        if count <= 0 {
            return false;
        }
        let mut left = count;
        let mut last;
        loop {
            last = left;
            left = self.add_resource(item.clone(), left);
            if left == 0 || left >= last {
                break;
            }
        }
        if left == last && infinite {
            return true;
        }
        left < last
    }

    /// 原版 `addResource(ItemStack)`：找一格（能叠的，没有就第一个空格）填到满，返回剩下的数量；没有格子时原样返回。
    fn add_resource(&mut self, item: Stack, count: i32) -> i32 {
        let Some(i) = self.slot_with_space(&item).or_else(|| self.free_slot()) else { return count };
        let dst = self.slot_mut(i);
        let have = dst.clone().map_or(0, |d| d.count);
        let n = (Self::slot_max(&item).saturating_sub(have) as i32).min(count);
        if n == 0 {
            return count;
        }
        *dst = item.with(have + n as u8);
        if i < 36 {
            self.pop[i] = 5;
        }
        count - n
    }

    /// 原版 addAndPickItem（创造模式中键选取）。
    /// 带数据的（电脑的编号、标签）要整个一样才算有（ItemStack.isSameItemSameComponents）。
    pub fn add_and_pick(&mut self, s: Stack) {
        let same = |x: &Stack| x.id == s.id && x.tag == s.tag && x.title() == s.title() && x.comps() == s.comps();
        if let Some(i) = (0..36).find(|&i| self.items[i].clone().is_some_and(|x| same(&x))) {
            if i < 9 {
                self.selected = i;
            } else {
                self.pick_slot(i);
            }
            return;
        }
        self.selected = self.suitable_hotbar_slot();
        if self.items[self.selected].is_some()
            && let Some(j) = self.free_slot()
        {
            self.items[j] = self.items[self.selected].clone();
        }
        self.items[self.selected] = Some(Stack { count: 1, damage: 0, ..s });
    }

    /// 原版 pickSlot：把背包里那格和快捷栏的合适格交换。
    pub fn pick_slot(&mut self, i: usize) {
        self.selected = self.suitable_hotbar_slot();
        self.items.swap(self.selected, i);
    }

    /// 原版 getSuitableHotbarSlot：从选中格开始找空格，没有就用选中格。
    fn suitable_hotbar_slot(&self) -> usize {
        (0..9).map(|k| (self.selected + k) % 9).find(|&i| self.items[i].is_none()).unwrap_or(self.selected)
    }

    pub fn hand(&mut self, off: bool) -> &mut Slot {
        if off { &mut self.offhand } else { &mut self.items[self.selected] }
    }

    /// 从选中格（off = 副手）拿掉 n 个（扔东西）。返回实际拿掉的那叠。
    pub fn take(&mut self, off: bool, n: u8) -> Slot {
        sim::item::take(self.hand(off), n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(name: &str, n: u8) -> Stack {
        Stack::named(name, n).unwrap()
    }

    fn count(inv: &Inventory, name: &str) -> u32 {
        inv.items.iter().chain([&inv.offhand]).flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
    }

    /// 照 `getSlotWithRemainingSpace`：先叠选中格，再副手，再第 0 到 35 格；都没有能叠的放第一个空格。
    #[test]
    fn add_count_slot_order() {
        let mut inv = Inventory::default();
        inv.selected = 5;
        inv.items[5] = Some(st("diamond", 60));
        inv.offhand = Some(st("diamond", 62));
        inv.items[7] = Some(st("diamond", 63));
        inv.items[0] = Some(st("dirt", 1));
        assert!(inv.add_count(st("diamond", 1), 4 + 2 + 1 + 10, false));
        assert_eq!(inv.items[5].clone().unwrap().count, 64, "先叠选中格");
        assert_eq!(inv.offhand.unwrap().count, 64, "再叠副手");
        assert_eq!(inv.items[7].clone().unwrap().count, 64, "再叠第 0 到 35 格里能叠的");
        assert_eq!(inv.items[1].clone().unwrap().count, 10, "最后放第一个空格（第 0 格有泥土）");
        assert_eq!(inv.items[1].clone().unwrap().name(), "diamond");
        assert_eq!(inv.pop[1], 5);
    }

    /// 超过一组的一格放满再找下一格；`item.count` 不看。
    #[test]
    fn add_count_splits() {
        let mut inv = Inventory::default();
        assert!(inv.add_count(st("diamond", 3), 150, false));
        assert_eq!([inv.items[0].clone().unwrap().count, inv.items[1].clone().unwrap().count, inv.items[2].clone().unwrap().count], [64, 64, 22]);
    }

    /// 一轮一个也没放进去就停：放进去了一部分也算不成功（原版返回 `count < lastSize`，看的是最后一轮）。
    #[test]
    fn add_count_partial_fails() {
        let mut inv = Inventory::default();
        for s in inv.items.iter_mut().skip(1) {
            *s = Some(st("dirt", 64));
        }
        assert!(!inv.add_count(st("diamond", 1), 100, false));
        assert_eq!(count(&inv, "diamond"), 64, "放进去的留着");
        let mut full = Inventory::default();
        full.items = std::array::from_fn(|_| Some(st("dirt", 64)));
        assert!(!full.add_count(st("diamond", 1), 1, false));
        assert_eq!(count(&full, "diamond"), 0);
    }

    /// 创造模式（`hasInfiniteMaterials`）一轮没放进去时丢掉剩下的、算成功。
    #[test]
    fn add_count_infinite() {
        let mut inv = Inventory::default();
        inv.items = std::array::from_fn(|_| Some(st("dirt", 64)));
        assert!(inv.add_count(st("diamond", 1), 5, true));
        assert_eq!(count(&inv, "diamond"), 0);
    }

    /// 数量小于等于 0 是空的物品：什么也不放，不成功（创造模式也一样）。
    #[test]
    fn add_count_empty() {
        let mut inv = Inventory::default();
        assert!(!inv.add_count(st("diamond", 1), 0, true));
        assert!(!inv.add_count(st("diamond", 1), -3, false));
        assert!(!inv.add_count(st("diamond", 1), i32::MIN, true));
        assert_eq!(count(&inv, "diamond"), 0);
    }

    /// 坏数据：`i32::MAX` 个时放满 36 格就停，不卡、不崩。
    #[test]
    fn add_count_huge() {
        let mut inv = Inventory::default();
        assert!(!inv.add_count(st("diamond", 1), i32::MAX, false));
        assert_eq!(count(&inv, "diamond"), 36 * 64);
        let mut c = Inventory::default();
        assert!(c.add_count(st("diamond", 1), i32::MAX, true));
    }
}
