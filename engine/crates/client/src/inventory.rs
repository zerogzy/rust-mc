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
    /// 饰品栏。
    pub curios: crate::curio::Curios,
    /// 空手抱着的方块或动物（搬运）。抱着时快捷栏选中那格锁住、留空。
    pub carry: Option<Box<sim::haul::Load>>,
    /// 森罗烧烤高级厨具架：每个快捷栏格子上次从哪个架子的哪一格拿的。
    pub rack: sim::food::kg::RackMem,
}

impl Default for Inventory {
    fn default() -> Self {
        Self { items: [None; 36], armor: [None; 4], offhand: None, selected: 0, carried: None, craft: [None; 9], pop: [0; 36], curios: Default::default(), carry: None, rack: [None; 9] }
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
        self.items[self.selected]
    }

    /// 原版 hasRemainingSpaceForItem。
    fn has_space(s: Slot, o: &Stack) -> bool {
        s.is_some_and(|s| s.same(o) && s.count < s.max())
    }

    /// getSlotWithRemainingSpace：先看选中格，再看副手（40），再 0..36。
    fn slot_with_space(&self, id: &Stack) -> Option<usize> {
        if Self::has_space(self.items[self.selected], id) {
            return Some(self.selected);
        }
        if Self::has_space(self.offhand, id) {
            return Some(40);
        }
        (0..36).find(|&i| Self::has_space(self.items[i], id))
    }

    pub fn free_slot(&self) -> Option<usize> {
        // Carry On 的 InventoryMixin：抱着东西时选中那格不往里放
        (0..36).find(|&i| self.items[i].is_none() && !(i == self.selected && self.carry.is_some()))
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
                let have = dst.map_or(0, |d| d.count);
                let n = max_stack(s.id).saturating_sub(have).min(s.count);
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

    /// 原版 addAndPickItem（创造模式中键选取）。
    /// 带数据的（电脑的编号、标签）要整个一样才算有（ItemStack.isSameItemSameComponents）。
    pub fn add_and_pick(&mut self, s: Stack) {
        let same = |x: &Stack| x.id == s.id && x.tag == s.tag && x.title == s.title;
        if let Some(i) = (0..36).find(|&i| self.items[i].is_some_and(|x| same(&x))) {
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
            self.items[j] = self.items[self.selected];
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
