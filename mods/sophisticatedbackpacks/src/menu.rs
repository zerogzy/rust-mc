//! 背包界面的规则：StorageContainerMenuBase 的点格子、各升级页的格子和按钮、存储设置。两端跑同一份：服务端的算数，
//! 客户端先照着算一遍免得要等，服务端的结果来了就换掉（[`crate::net`]）。
//! 格子数量是 u32（堆叠升级），所以不用引擎的菜单。

use crate::packs::{self as bp, Filter, Info, Kind, Pack, Packs, Refusal, Upgrade, flag, num};
use crate::work::{Where, add, bucket_fluid};
use modapi::building::sim::anvil::forge;
use modapi::building::sim::item::{max_stack, name};
use modapi::{Enchantments, PlayerItems, Slot, Stack, WorldRules};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// 点了以后引擎要做的事。
#[derive(Clone, Debug, PartialEq)]
pub enum Fx {
    /// 扔出去。
    Throw(Stack),
    /// 换升级卡：成了，或者为什么不让换（离不开堆叠升级、装不下……）。
    Upgrade(Result<(), Refusal>),
    Sound(&'static str),
}

/// 背包界面里的一格。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Cell {
    /// 背包第几格。
    Pack(usize),
    /// 玩家物品栏第几格（0..9 快捷栏）。
    Inv(usize),
    /// 第几个升级格。
    Up(usize),
    /// 开着的升级页里的：过滤格（只记样子，不放东西）。
    Filter(usize),
    /// 自动熔炼的燃料过滤格。
    Fuel(usize),
    /// 卡自己的真格子（熔炉、合成格、切石、铁砧、储罐）。
    Real(usize),
    /// 成品格（合成、切石、铁砧）。
    Result,
}

/// 升级页上的按钮。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Button {
    /// 0 允许/阻止 1 加上“匹配背包已有” 2 加上“匹配容器已有”。
    Type(u8),
    Primary,
    Durability,
    Nbt,
    /// 加、删标签：要带哪个标签，走 [`PackAct::AddTag`]、[`PackAct::RemoveTag`]。
    AddTag,
    RemoveTag,
    AnyTag,
    Direction,
    PickupItems,
    Hunger,
    Hurt,
    Compact,
    WorkInGui,
    VoidType,
    ShiftTarget,
    RefillGrid,
    RefillInput,
    SwapWeapon,
    ToolMode,
    Order,
}

/// 存储设置里能点格子的页。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Setting {
    /// 物品展示。
    Display,
    NoSort,
    Memory,
}

/// 背包界面上做的事。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PackAct {
    /// 点一格。`right` = 右键。
    Click(Cell, bool),
    /// Shift 点一格。
    Quick(Cell),
    /// 双击收集。
    Collect,
    /// Shift 双击：和刚才挪的一样的全挪过去。
    QuickAll(Cell),
    /// 拖着分（QUICK_CRAFT）：哪个键、经过哪几格。
    Spread(u16, Vec<Cell>),
    /// 中键复制一组（创造模式）。
    Clone(Cell),
    /// 数字键：和快捷栏第几格换。
    Swap(Cell, usize),
    /// 丢出去；真 = 整组。
    Drop(Cell, bool),
    /// 拿着东西点在外面；真 = 只丢一个。
    Throw(bool),
    /// 手上拿着的放回物品栏（进设置界面时）。
    PutBack,
    /// 整理。带着每格东西显示的名字（按名字排要用，翻译在界面一侧）。
    Sort(Vec<(u16, String)>),
    /// 换一种整理方式。
    SortBy,
    /// 物品栏 → 背包；真 = 只搬背包里已经有的。
    ToPack(bool),
    /// 背包 → 物品栏。
    ToInv(bool),
    /// 开关一张升级卡。
    Toggle(usize),
    /// 搜索词。
    Search(String),
    /// 打开第几页（0 = 都关着，k + 1 = 第 k 个升级格的）。
    Tab(u8),
    Press(Button),
    AddTag(String),
    RemoveTag(usize),
    /// 补货：第几个过滤格补到哪。
    Target(usize, u8),
    /// 铁砧起的名字，和那件东西本来的名字。
    Name { text: String, plain: String },
    /// 切石选了第几个（从 1 起）。
    Recipe(i64),
    /// 拿着桶点储罐（[`Packs::upgrades`] 里第几份）。
    Tank(usize),
    /// 存储设置：在哪页上点了哪格，右键 = 取消。
    Setting(Setting, usize, u16),
    /// 存储设置上的按钮。
    SettingButton(u8, u16),
    Close,
}

/// Pack.flags：Shift 点先往打开的升级页里放（默认关）。
pub const SHIFT_TAB: u32 = 1;
/// 关界面时把开着的升级页关掉（默认保持开着）。
pub const NO_KEEP_TAB: u32 = 2;
/// 关界面时不记搜索词（默认记着）。
pub const NO_KEEP_SEARCH: u32 = 4;

/// [`PackAct::Target`] 最大的：0 任意处、1 主手、2 副手、3～11 快捷栏第几格。
pub const TARGET_MAX: u8 = 11;

pub fn has_tab(k: Kind) -> bool {
    !matches!(k, Kind::Stack | Kind::Everlasting)
}

/// 开着的升级页。
#[derive(Clone, Copy)]
pub struct Open {
    /// 第几个升级格。
    pub k: usize,
    pub info: Info,
    /// [`Packs::upgrades`] 里第几份。
    pub u: usize,
}

/// 开着哪一页。
pub fn open_tab(lv: &Packs, pack: usize) -> Option<Open> {
    let p = &lv.backpacks[pack];
    let t = p.tab as usize;
    p.installed()
        .filter(|e| e.0 + 1 == t && has_tab(e.2.kind))
        .find_map(|(k, s, info)| bp::upgrade_index(s.tag).filter(|&u| u < lv.upgrades.len()).map(|u| Open { k, info, u }))
}

/// 打开界面时：装着的卡都有自己的设置（老存档里的卡、创造模式拿的卡）。
pub fn prepare(lv: &mut Packs, pack: usize) {
    for k in 0..lv.backpacks[pack].upgrades.len() {
        if let Some(mut s) = lv.backpacks[pack].upgrades[k].clone() {
            if bp::upgrade_info(s.id).is_some() {
                lv.upgrade_of(&mut s);
                let u = bp::upgrade_index(s.tag).unwrap_or(0);
                let need = bp::own_slots(bp::upgrade_info(s.id).unwrap().kind);
                if lv.upgrades[u].slots.len() < need {
                    lv.upgrades[u].slots.resize(need, None);
                }
            }
            lv.backpacks[pack].upgrades[k] = Some(s);
        }
    }
}

/// 页里有几个真格子（编号从 0 起连着）。
fn real(kind: Kind) -> usize {
    match kind {
        Kind::Smelting | Kind::AutoSmelting => 3,
        Kind::Crafting => 9,
        Kind::Stonecutter => 1,
        Kind::Anvil => 2,
        Kind::Tank => 4,
        _ => 0,
    }
}

/// 这格能不能放这件东西（各个容器的 isItemValid）。None = 只能拿。
fn accepts(kind: Kind, i: usize, s: &Stack, recipes: &WorldRules) -> Option<bool> {
    let id = name(s.id);
    match (kind, i) {
        (Kind::Smelting | Kind::AutoSmelting, 0) => Some(recipes.cook_in("furnace", s.id).is_some()),
        (Kind::Smelting | Kind::AutoSmelting, 1) => Some(recipes.is_fuel(s.id)),
        (Kind::Smelting | Kind::AutoSmelting, _) => None,
        (Kind::Tank, 0) => Some(bucket_fluid(s.id).is_some()),
        (Kind::Tank, 1) => Some(id == "bucket"),
        (Kind::Tank, _) => None,
        _ => Some(true),
    }
}

/// 产物格、储罐的“完成”格：只能拿。
fn take_only(kind: Kind, k: usize) -> bool {
    matches!((kind, k), (Kind::Smelting | Kind::AutoSmelting, 2) | (Kind::Tank, 2 | 3))
}

/// 点普通格子（Slot 的 PICKUP）：拿、放、叠、换。
fn slot_click(slot: &mut Slot, carried: &mut Slot, right: bool, ok: Option<bool>) {
    let can_put = |_: &Stack| ok.unwrap_or(false);
    match (carried.clone(), slot.clone()) {
        (None, Some(s)) => {
            let k = if right { s.count.div_ceil(2) } else { s.count };
            *carried = s.with(k);
            *slot = s.with(s.count - k);
        }
        (Some(c), None) if can_put(&c) => {
            let k = if right { 1 } else { c.count };
            *slot = c.with(k);
            *carried = c.with(c.count - k);
        }
        (Some(c), Some(s)) if s.same(&c) => {
            if can_put(&c) {
                let room = s.max().saturating_sub(s.count);
                let k = if right { 1.min(room) } else { c.count.min(room) };
                *slot = s.with(s.count + k);
                *carried = c.with(c.count - k);
            } else if ok.is_none() {
                // 产物格：拿得下就拿
                let k = s.count.min(c.max().saturating_sub(c.count));
                *carried = c.with(c.count + k);
                *slot = s.with(s.count - k);
            }
        }
        (Some(c), Some(s)) if can_put(&c) => {
            *slot = Some(c);
            *carried = Some(s);
        }
        _ => {}
    }
}

/// 成品格现在出什么、要用掉第二格几个（铁砧）。`plain` = 铁砧第一格东西本来的名字，`all` = 这个世界的附魔（合成格修东西时留下诅咒）。
pub fn result(kind: Kind, u: &Upgrade<Stack>, plain: &str, all: &Enchantments) -> (Slot, u8) {
    result_in(kind, u, plain, all, &WorldRules::default())
}

pub fn result_in(kind: Kind, u: &Upgrade<Stack>, plain: &str, all: &Enchantments, recipes: &WorldRules) -> (Slot, u8) {
    match kind {
        Kind::Crafting => (recipes.craft_in(&u.slots[..9.min(u.slots.len())], 3, all), 0),
        Kind::Stonecutter => {
            let r = u.num(num::RECIPE);
            let out = u.slots.first().cloned().flatten().filter(|_| r > 0).and_then(|s| recipes.cut(s.id).get(r as usize - 1).cloned());
            (out, 0)
        }
        Kind::Anvil => {
            forge(u.slots.first().cloned().flatten(), u.slots.get(1).cloned().flatten(), &u.text, plain)
        }
        _ => (None, 0),
    }
}

fn cycle(v: i64, n: i64) -> i64 {
    (v + 1).rem_euclid(n)
}

fn press(b: Button, u: &mut Upgrade<Stack>) {
    use Button as B;
    let f = &mut u.filter;
    match b {
        B::Type(0) => f.allow = !f.allow,
        B::Type(ty) => {
            // ALLOW → BLOCK → 匹配已有 → ALLOW
            let third = |f: &Filter<Stack>| if ty == 1 { f.by_storage } else { f.by_inventory };
            let cur = if third(f) {
                2
            } else if f.allow {
                0
            } else {
                1
            };
            let next = (cur + 1) % 3;
            f.allow = next != 1;
            if ty == 1 { f.by_storage = next == 2 } else { f.by_inventory = next == 2 }
        }
        B::Primary => f.primary = (f.primary + 1) % 3,
        B::Durability => f.durability = !f.durability,
        B::Nbt => f.components = !f.components,
        B::AnyTag => f.any_tag = !f.any_tag,
        B::AddTag | B::RemoveTag => {}
        B::Direction => u.set_num(num::DIR, cycle(u.num(num::DIR), 3)),
        B::PickupItems => u.set_flag(flag::NO_PICKUP, !u.flag(flag::NO_PICKUP)),
        B::Hunger => u.set_num(num::HUNGER, cycle(u.num(num::HUNGER), 3)),
        B::Hurt => u.set_flag(flag::NO_HURT, !u.flag(flag::NO_HURT)),
        B::Compact => u.set_flag(flag::COMPACT_ANY, !u.flag(flag::COMPACT_ANY)),
        B::WorkInGui => u.set_flag(flag::WORK_IN_GUI, !u.flag(flag::WORK_IN_GUI)),
        B::VoidType => u.set_num(num::VOID, cycle(u.num(num::VOID), 3)),
        B::ShiftTarget => u.set_flag(flag::SHIFT_INV, !u.flag(flag::SHIFT_INV)),
        B::RefillGrid | B::RefillInput => u.set_flag(flag::REFILL, !u.flag(flag::REFILL)),
        B::SwapWeapon => u.set_flag(flag::NO_SWAP_WEAPON, !u.flag(flag::NO_SWAP_WEAPON)),
        B::ToolMode => u.set_num(num::TOOL, cycle(u.num(num::TOOL), 3)),
        B::Order => u.set_flag(flag::INCEPTED_FIRST, !u.flag(flag::INCEPTED_FIRST)),
    }
}

fn sound(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Stonecutter => Some("ui.stonecutter.take_result"),
        Kind::Anvil => Some("block.anvil.use"),
        _ => None,
    }
}

/// 开着的页对一格的处理（各 SettingsTab.handleSlotClick）。
fn setting(page: Setting, p: &mut Pack<Stack>, i: usize, b: u16) {
    let k = i as u16;
    match page {
        Setting::Display => {
            // ItemDisplaySettingsCategory：最多选一格，满了不让再选；取消时转角和挪动一起清掉
            if b == 0 {
                if !p.display.contains(&k) && p.display.is_empty() {
                    p.display.push(k);
                }
            } else if b == 1 && p.display.contains(&k) {
                p.display.retain(|&d| d != k);
                p.display_rot = 0;
                p.display_z = 0;
            }
        }
        Setting::NoSort => {
            if b == 0 && !p.no_sort.contains(&k) {
                p.no_sort.push(k);
            } else if b == 1 {
                p.no_sort.retain(|&d| d != k);
            }
        }
        Setting::Memory => {
            // MemorySettingsCategory.selectSlot：格子里有东西才记
            if b == 0 && p.memorized(i).is_none() {
                if let Some((s, _)) = p.items[i].clone() {
                    p.memory.push((k, Stack { count: 1, ..s }));
                }
            } else if b == 1 {
                p.memory.retain(|m| m.0 != k);
            }
        }
    }
}

fn setting_button(p: &mut Pack<Stack>, id: u8, b: u16) {
    let step = |v: u8, b: u16| if b == 0 { (v + 1) % 16 } else { (v + 15) % 16 };
    match id {
        1 => p.flags ^= SHIFT_TAB,
        2 => p.flags ^= NO_KEEP_TAB,
        3 => p.flags ^= NO_KEEP_SEARCH,
        10 => p.display_color = step(p.display_color, b),
        11 => {
            if !p.display.is_empty() {
                p.display_rot = if b == 0 { (p.display_rot + 1) % 8 } else { (p.display_rot + 7) % 8 };
            }
        }
        12 => {
            if !p.display.is_empty() {
                p.display_z = (p.display_z + if b == 0 { 1 } else { -1 }).clamp(-16, 16);
            }
        }
        20 => p.no_sort = (0..p.active() as u16).collect(),
        21 => p.no_sort.clear(),
        22 => p.no_sort_color = step(p.no_sort_color, b),
        30 => {
            // selectSlots(0, 格数)：有东西的格子都记住
            for i in 0..p.active() {
                if p.memorized(i).is_none()
                    && let Some((s, _)) = p.items[i].clone()
                {
                    p.memory.push((i as u16, Stack { count: 1, ..s }));
                }
            }
        }
        31 => p.memory.clear(),
        32 => p.memory_nbt = !p.memory_nbt,
        _ => {}
    }
}

/// 开着的背包界面。
pub struct PackMenu {
    pub at: Where,
    /// [`Packs::backpacks`] 里第几个。
    pub pack: usize,
    /// 铁砧页第一格东西本来的名字（翻译在界面一侧，随起的名字一起发来）。
    pub plain: String,
    /// 这个世界的附魔，两端各自在用之前填。
    pub enchantments: Arc<Enchantments>,
    pub recipes: WorldRules,
    last_moved: Slot,
    pub fx: Vec<Fx>,
}

impl PackMenu {
    pub fn new(at: Where, pack: usize) -> Self {
        Self { at, pack, plain: String::new(), enchantments: Default::default(), recipes: Default::default(), last_moved: None, fx: Vec::new() }
    }

    /// 打开的背包还在不在原处（被扔了、换了就关界面）；`block` 是地上那一格放着的背包。
    pub fn still_there(&self, inv: &PlayerItems, block: Slot) -> bool {
        let s = if let Where::Block(_) = self.at { block } else { self.at.get(inv) };
        s.is_some_and(|s| bp::is_backpack(s.id) && bp::pack_index(s.tag) == Some(self.pack))
    }

    /// 打开的背包在物品栏哪一格：那格锁住，不能拿、不能换（addStorageItemSafeSlot）。
    pub fn locked(&self) -> Option<usize> {
        match self.at {
            Where::Main(i) => Some(i),
            _ => None,
        }
    }

    pub fn may_place(&self, lv: &Packs, i: usize, s: &Stack) -> bool {
        let p = &lv.backpacks[self.pack];
        i < p.active() && p.slot_accepts(i, s) && p.allowed(s, lv.has_inception(s))
    }

    /// 放进玩家物品栏（mergeItemStack 反着来：先快捷栏 8→0、再背包 35→9；先叠再空格）。返回剩下的。
    fn merge_inv(&self, inv: &mut PlayerItems, s: Stack, mut n: u32) -> u32 {
        let order: Vec<usize> = (0..9).rev().chain((9..36).rev()).filter(|&i| Some(i) != self.locked()).collect();
        let max = max_stack(s.id) as u32;
        for &i in &order {
            if n == 0 {
                break;
            }
            if let Some(d) = inv.slots[i].clone()
                && d.same(&s)
                && (d.count as u32) < max
            {
                let k = (max - d.count as u32).min(n);
                inv.slots[i] = d.with(d.count + k as u8);
                n -= k;
            }
        }
        for &i in &order {
            if n == 0 {
                break;
            }
            if inv.slots[i].is_none() {
                let k = max.min(n);
                inv.slots[i] = s.with(k as u8);
                n -= k;
            }
        }
        n
    }

    /// 往背包里放（不管格子，整个背包）：守着递归升级的规矩。返回剩下的。
    fn merge_pack(&self, lv: &mut Packs, s: Stack, n: u32) -> u32 {
        if !lv.backpacks[self.pack].allowed(&s, lv.has_inception(&s)) {
            return n;
        }
        lv.backpacks[self.pack].insert(s, n)
    }

    fn quick_move(&mut self, lv: &mut Packs, inv: &mut PlayerItems, h: Cell) {
        match h {
            Cell::Pack(i) => {
                let Some((s, n)) = lv.backpacks[self.pack].items[i].clone() else { return };
                let left = self.merge_inv(inv, s.clone(), n);
                lv.backpacks[self.pack].items[i] = (left > 0).then_some((s.clone(), left));
                self.last_moved = Some(s);
            }
            Cell::Inv(i) => {
                if Some(i) == self.locked() {
                    return;
                }
                let Some(s) = inv.slots[i].clone() else { return };
                self.last_moved = Some(s.clone());
                // 升级卡先往升级格放
                if bp::upgrade_info(s.id).is_some() {
                    let p = &lv.backpacks[self.pack];
                    let free: Vec<usize> = (0..p.upgrades.len()).filter(|&k| p.upgrades[k].is_none()).collect();
                    for k in free {
                        if self.set_upgrade(lv, k, Some(s.with(1).unwrap())) {
                            inv.slots[i] = s.with(s.count - 1);
                            return;
                        }
                    }
                }
                if lv.backpacks[self.pack].flags & SHIFT_TAB != 0 && self.merge_tab(lv, inv, i) {
                    return;
                }
                let left = self.merge_pack(lv, s.clone(), s.count as u32);
                inv.slots[i] = s.with(left as u8);
                if left == s.count as u32 {
                    self.merge_tab(lv, inv, i);
                }
            }
            Cell::Up(k) => {
                let Some(s) = lv.backpacks[self.pack].upgrades[k].clone() else { return };
                if self.merge_inv(inv, s.clone(), 1) == 0 {
                    if !self.set_upgrade(lv, k, None) {
                        // 不让拿：退回去
                        self.take_back(inv, s);
                    }
                }
            }
            _ => self.quick_move_tab(lv, inv, h),
        }
    }

    /// 刚放进物品栏的一个东西拿回来（升级格不让拿时）。
    fn take_back(&self, inv: &mut PlayerItems, s: Stack) {
        for i in (0..36).rev() {
            if inv.slots[i].clone().is_some_and(|d| d.same(&s)) {
                inv.slots[i] = inv.slots[i].clone().and_then(|d| d.with(d.count - 1));
                return;
            }
        }
    }

    /// 换升级格里的东西：先看行不行（不行就记下错误、返回 false），行的话换上、刷新样子。
    pub fn set_upgrade(&mut self, lv: &mut Packs, k: usize, new: Option<Stack>) -> bool {
        if let Some(n) = &new
            && bp::upgrade_info(n.id).is_none()
        {
            return false;
        }
        match lv.upgrade_change(self.pack, k, new.clone()) {
            Ok(()) => {
                // 新装上的卡第一次有自己的设置（编号写进 tag，拿下来也跟着走）
                let mut new = new;
                if let Some(s) = new.as_mut() {
                    let upgrade = lv.upgrade_of(s);
                    if let Some(i) = upgrade && bp::upgrade_info(s.id).is_some_and(|f| f.kind == Kind::Stonecutter) {
                        lv.upgrades[i].set_num(num::RECIPE, 0);
                    }
                }
                let p = &mut lv.backpacks[self.pack];
                let old = p.upgrades[k].clone();
                p.upgrades[k] = new.clone();
                if old.is_some() && old.map(|s| s.id) != new.map(|s| s.id) && p.tab as usize == k + 1 {
                    p.tab = 0;
                }
                lv.refresh_look(self.pack);
                self.fx.push(Fx::Upgrade(Ok(())));
                true
            }
            Err(r) => {
                self.fx.push(Fx::Upgrade(Err(r)));
                false
            }
        }
    }

    fn click(&mut self, lv: &mut Packs, inv: &mut PlayerItems, h: Cell, right: bool) {
        match h {
            Cell::Up(k) => {
                let slot = lv.backpacks[self.pack].upgrades[k].clone();
                match inv.carried.clone() {
                    // 降级转换卡（StackUpgradeConversionItem）在本引擎没有，略过
                    Some(c) if bp::upgrade_info(c.id).is_some() => {
                        if slot.is_none() {
                            if self.set_upgrade(lv, k, c.with(1)) {
                                inv.carried = c.with(c.count - 1);
                            }
                        } else if c.count == 1 && self.set_upgrade(lv, k, Some(c)) {
                            inv.carried = slot;
                        }
                    }
                    None => {
                        if let Some(s) = slot
                            && self.set_upgrade(lv, k, None)
                        {
                            inv.carried = Some(s);
                        }
                    }
                    _ => {}
                }
            }
            Cell::Pack(i) => {
                let cell = lv.backpacks[self.pack].items[i].clone();
                match (inv.carried.clone(), cell) {
                    (None, Some((s, n))) => {
                        let mut k = n.min(max_stack(s.id) as u32);
                        if right {
                            k = k / 2 + k % 2;
                        }
                        lv.backpacks[self.pack].take(i, k);
                        inv.carried = s.with(k as u8);
                    }
                    (None, None) => {}
                    (Some(c), None) => {
                        if self.may_place(lv, i, &c) {
                            let want = if right { 1 } else { c.count as u32 };
                            let left = lv.backpacks[self.pack].put(i, c.clone(), want);
                            inv.carried = c.with(c.count - (want - left) as u8);
                        }
                    }
                    (Some(c), Some((s, n))) => {
                        if self.may_place(lv, i, &c) {
                            if s.same(&Stack { count: s.count, ..c.clone() }) {
                                let want = if right { 1 } else { c.count as u32 };
                                let left = lv.backpacks[self.pack].put(i, c.clone(), want);
                                inv.carried = c.with(c.count - (want - left) as u8);
                            } else if c.count as u32 <= lv.backpacks[self.pack].stack_limit(c.id) && n <= max_stack(s.id) as u32 {
                                lv.backpacks[self.pack].items[i] = Some((Stack { count: 1, ..c }, c.count as u32));
                                inv.carried = s.with(n as u8);
                            }
                        } else if s.same(&Stack { count: s.count, ..c.clone() }) {
                            let k = n.min(max_stack(c.id).saturating_sub(c.count) as u32);
                            lv.backpacks[self.pack].take(i, k);
                            inv.carried = c.with(c.count + k as u8);
                        }
                    }
                }
            }
            Cell::Inv(i) => {
                if Some(i) == self.locked() {
                    return;
                }
                let slot = &mut inv.slots[i];
                match (inv.carried.clone(), slot.clone()) {
                    (None, Some(s)) => {
                        let k = if right { s.count.div_ceil(2) } else { s.count };
                        inv.carried = s.with(k);
                        *slot = s.with(s.count - k);
                    }
                    (Some(c), None) => {
                        let k = if right { 1 } else { c.count };
                        *slot = c.with(k);
                        inv.carried = c.with(c.count - k);
                    }
                    (Some(c), Some(s)) if s.same(&c) => {
                        let room = s.max().saturating_sub(s.count);
                        let k = if right { 1.min(room) } else { c.count.min(room) };
                        *slot = s.with(s.count + k);
                        inv.carried = c.with(c.count - k);
                    }
                    (Some(c), Some(s)) => {
                        *slot = Some(c);
                        inv.carried = Some(s);
                    }
                    (None, None) => {}
                }
            }
            _ => self.click_tab(lv, inv, h, right),
        }
    }

    /// 双击收集（PICKUP_ALL）：先收不满的格子，再收满的；背包格、物品栏、升级格。
    fn collect(&mut self, lv: &mut Packs, inv: &mut PlayerItems) {
        let Some(c) = inv.carried.clone() else { return };
        let max = c.max();
        let mut have = c.count;
        for pass in 0..2 {
            for i in 0..lv.backpacks[self.pack].active() {
                if have >= max {
                    break;
                }
                if let Some((s, n)) = lv.backpacks[self.pack].items[i].clone()
                    && s.same(&Stack { count: s.count, ..c.clone() })
                    && (pass == 1 || n != max as u32)
                {
                    let k = n.min((max - have) as u32);
                    lv.backpacks[self.pack].take(i, k);
                    have += k as u8;
                }
            }
            for i in (9..36).chain(0..9) {
                if have >= max || Some(i) == self.locked() {
                    continue;
                }
                if let Some(s) = inv.slots[i].clone()
                    && s.same(&c)
                    && (pass == 1 || s.count != s.max())
                {
                    let k = s.count.min(max - have);
                    inv.slots[i] = s.with(s.count - k);
                    have += k;
                }
            }
        }
        inv.carried = c.with(have);
    }

    /// Shift + 双击：同一边（背包 / 物品栏）里和刚才挪的一样的全挪过去（handleQuickMoveAll）。
    fn move_all(&mut self, lv: &mut Packs, inv: &mut PlayerItems, h: Cell) {
        let Some(m) = self.last_moved.clone() else { return };
        let same = |s: &Stack| s.same(&Stack { count: s.count, ..m.clone() });
        match h {
            Cell::Pack(_) => {
                for i in 0..lv.backpacks[self.pack].active() {
                    if lv.backpacks[self.pack].items[i].as_ref().is_some_and(|(s, _)| same(s)) {
                        self.quick_move(lv, inv, Cell::Pack(i));
                    }
                }
            }
            Cell::Inv(_) => {
                for i in (9..36).chain(0..9) {
                    if inv.slots[i].as_ref().is_some_and(&same) {
                        self.quick_move(lv, inv, Cell::Inv(i));
                    }
                }
            }
            _ => {}
        }
        self.last_moved = Some(m);
    }

    /// 拖着分东西（QUICK_CRAFT）松手：平分（左键）/ 每格一个（右键）/ 每格一组（中键，创造）。
    fn spread(&mut self, lv: &mut Packs, inv: &mut PlayerItems, button: u16, slots: Vec<Cell>) {
        let Some(c) = inv.carried.clone() else { return };
        // 放着别的、收不下的不算（canItemQuickReplace、mayPlace），按下的那一格也要看；不够分的后几格也不算
        let most = if button == 2 { usize::MAX } else { c.count as usize };
        let slots: Vec<Cell> = slots.into_iter().filter(|&h| self.can_drag_to(lv, inv, h, &c)).take(most).collect();
        if slots.is_empty() {
            return;
        }
        let per = match button {
            0 => (c.count as usize / slots.len()) as u32,
            1 => 1,
            _ => c.max() as u32,
        };
        let mut left = c.count;
        for h in slots {
            match h {
                Cell::Pack(i) => {
                    let cell = lv.backpacks[self.pack].items[i].clone();
                    let have = cell.map_or(0, |c| c.1);
                    let limit = lv.backpacks[self.pack].stack_limit(c.id);
                    let k = per.min(limit.saturating_sub(have)).min(if button == 2 { per } else { left as u32 });
                    lv.backpacks[self.pack].put(i, c.clone(), k);
                    if button != 2 {
                        left -= k as u8;
                    }
                }
                Cell::Inv(i) => {
                    let have = inv.slots[i].clone().map_or(0, |s| s.count as u32);
                    let k = per.min((c.max() as u32).saturating_sub(have)).min(if button == 2 { per } else { left as u32 });
                    inv.slots[i] = c.with((have + k) as u8);
                    if button != 2 {
                        left -= k as u8;
                    }
                }
                _ => {}
            }
        }
        if button != 2 {
            inv.carried = c.with(left);
        }
    }

    pub fn can_drag_to(&self, lv: &Packs, inv: &PlayerItems, h: Cell, c: &Stack) -> bool {
        match h {
            Cell::Pack(i) => {
                self.may_place(lv, i, c) && lv.backpacks[self.pack].items[i].clone().is_none_or(|(s, _)| s.same(&Stack { count: s.count, ..c.clone() }))
            }
            Cell::Inv(i) => Some(i) != self.locked() && inv.slots[i].clone().is_none_or(|s| s.same(c)),
            _ => false,
        }
    }

    /// 物品栏 → 背包（TransferItemsPayload：只搬背包部分 9..36，不搬快捷栏）；filter = 只搬背包里已经有的。
    fn to_pack(&mut self, lv: &mut Packs, inv: &mut PlayerItems, filter: bool) {
        for i in 9..36 {
            if Some(i) == self.locked() {
                continue;
            }
            let Some(s) = inv.slots[i].clone() else { continue };
            if filter && lv.backpacks[self.pack].count(&s) == 0 {
                continue;
            }
            let left = self.merge_pack(lv, s.clone(), s.count as u32);
            inv.slots[i] = s.with(left as u8);
        }
    }

    /// 背包 → 物品栏：不筛选时只往 9..36 放（mergeIntoPlayerInventory(…, 9)），筛选时从 0 起、只搬物品栏里已经有的。
    fn to_inv(&mut self, lv: &mut Packs, inv: &mut PlayerItems, filter: bool) {
        let have: Vec<Stack> = (0..36).filter_map(|i| inv.slots[i].clone()).collect();
        let start = if filter { 0 } else { 9 };
        for i in 0..lv.backpacks[self.pack].active() {
            let Some((s, n)) = lv.backpacks[self.pack].items[i].clone() else { continue };
            if filter && !have.iter().any(|h| h.same(&Stack { count: h.count, ..s.clone() })) {
                continue;
            }
            let max = max_stack(s.id) as u32;
            let mut n2 = n;
            let mut empty = Vec::new();
            for j in start..36 {
                if Some(j) == self.locked() {
                    continue;
                }
                match inv.slots[j].clone() {
                    None => empty.push(j),
                    Some(d) if d.same(&Stack { count: d.count, ..s.clone() }) && n2 > 0 => {
                        let k = (max - d.count as u32).min(n2);
                        inv.slots[j] = d.with(d.count + k as u8);
                        n2 -= k;
                    }
                    _ => {}
                }
            }
            for j in empty {
                if n2 == 0 {
                    break;
                }
                let k = max.min(n2);
                inv.slots[j] = s.with(k as u8);
                n2 -= k;
            }
            lv.backpacks[self.pack].items[i] = (n2 > 0).then_some((s, n2));
        }
    }

    fn toggle(&mut self, lv: &mut Packs, k: usize) {
        let Some(mut s) = lv.backpacks[self.pack].upgrades[k].clone() else { return };
        if let Some(u) = lv.upgrade_of(&mut s) {
            lv.upgrades[u].off = !lv.upgrades[u].off;
        }
        lv.backpacks[self.pack].upgrades[k] = Some(s);
    }

    fn drop(&mut self, lv: &mut Packs, inv: &mut PlayerItems, h: Cell, all: bool) {
        let s = match h {
            Cell::Pack(i) => {
                let Some((s, n)) = lv.backpacks[self.pack].items[i].clone() else { return };
                let k = if all { n.min(max_stack(s.id) as u32) } else { 1 };
                lv.backpacks[self.pack].take(i, k);
                s.with(k as u8)
            }
            Cell::Inv(i) if Some(i) != self.locked() => {
                let Some(s) = inv.slots[i].clone() else { return };
                let k = if all { s.count } else { 1 };
                inv.slots[i] = s.with(s.count - k);
                s.with(k)
            }
            _ => None,
        };
        self.fx.extend(s.map(Fx::Throw));
    }

    fn swap(&mut self, lv: &mut Packs, inv: &mut PlayerItems, h: Cell, j: usize) {
        if Some(j) == self.locked() || j >= 9 {
            return;
        }
        match h {
            Cell::Pack(i) => {
                let cell = lv.backpacks[self.pack].items[i].clone();
                let held = inv.slots[j].clone();
                match (held, cell) {
                    (None, Some((s, n))) => {
                        let k = n.min(max_stack(s.id) as u32);
                        lv.backpacks[self.pack].take(i, k);
                        inv.slots[j] = s.with(k as u8);
                    }
                    (Some(c), None) => {
                        if self.may_place(lv, i, &c) {
                            let left = lv.backpacks[self.pack].put(i, c.clone(), c.count as u32);
                            inv.slots[j] = c.with(left as u8);
                        }
                    }
                    (Some(c), Some((s, n))) => {
                        if n <= max_stack(s.id) as u32 && self.may_place(lv, i, &c) && c.count as u32 <= lv.backpacks[self.pack].stack_limit(c.id) {
                            lv.backpacks[self.pack].items[i] = Some((Stack { count: 1, ..c }, c.count as u32));
                            inv.slots[j] = s.with(n as u8);
                        }
                    }
                    (None, None) => {}
                }
            }
            Cell::Inv(i) if Some(i) != self.locked() => inv.slots.swap(i, j),
            _ => {}
        }
    }

    // ------------------------------------------------------------ 升级页

    /// 做一次：用掉材料，返回成品和要还给玩家的剩余物（桶之类）。
    fn take_result(&self, lv: &mut Packs, t: &Open) -> Option<(Stack, Vec<Stack>)> {
        let (out, used) = result_in(t.info.kind, &lv.upgrades[t.u], &self.plain, &self.enchantments, &self.recipes);
        let out = out?;
        let mut back = Vec::new();
        let refill = lv.upgrades[t.u].flag(flag::REFILL);
        match t.info.kind {
            Kind::Crafting => {
                let before: Vec<Slot> = lv.upgrades[t.u].slots[..9].to_vec();
                back = self.recipes.consume(&mut lv.upgrades[t.u].slots[..9]);
                if refill {
                    // 自动重填：用完的格子从背包里补一个一样的
                    for i in 0..9 {
                        if let Some(b) = before[i].clone()
                            && lv.upgrades[t.u].slots[i].is_none()
                            && lv.backpacks[self.pack].extract(&b, 1) == 1
                        {
                            lv.upgrades[t.u].slots[i] = b.with(1);
                        }
                    }
                }
            }
            Kind::Stonecutter => {
                let u = &mut lv.upgrades[t.u];
                let input = u.slots[0].clone();
                u.slots[0] = input.clone().and_then(|s| s.with(s.count - 1));
                if refill
                    && lv.upgrades[t.u].slots[0].is_none()
                    && let Some(s) = input
                {
                    let n = lv.backpacks[self.pack].extract(&s, max_stack(s.id) as u32);
                    lv.upgrades[t.u].slots[0] = s.with(n as u8);
                }
            }
            Kind::Anvil => {
                let u = &mut lv.upgrades[t.u];
                u.slots[0] = None;
                u.slots[1] = u.slots[1].clone().and_then(|s| s.with(s.count - used.min(s.count)));
                u.text.clear();
            }
            _ => return None,
        }
        Some((out, back))
    }

    /// Shift 点玩家物品栏第 i 格：往打开的页的真格子里放。放进去了返回 true。
    fn merge_tab(&self, lv: &mut Packs, inv: &mut PlayerItems, i: usize) -> bool {
        let Some(t) = open_tab(lv, self.pack) else { return false };
        let Some(s) = inv.slots[i].clone() else { return false };
        let mut left = s.count;
        let u = &mut lv.upgrades[t.u];
        for pass in 0..2 {
            for k in 0..real(t.info.kind) {
                if left == 0 || accepts(t.info.kind, k, &s, &self.recipes) != Some(true) || k >= u.slots.len() {
                    continue;
                }
                match u.slots[k].clone() {
                    Some(d) if pass == 0 && d.same(&s) => {
                        let n = left.min(d.max().saturating_sub(d.count));
                        u.slots[k] = d.with(d.count + n);
                        left -= n;
                    }
                    None if pass == 1 => {
                        u.slots[k] = s.with(left);
                        left = 0;
                    }
                    _ => {}
                }
            }
        }
        inv.slots[i] = s.with(left);
        left != s.count
    }

    /// Shift 点页里的格子。
    fn quick_move_tab(&mut self, lv: &mut Packs, inv: &mut PlayerItems, h: Cell) {
        let Some(tab) = open_tab(lv, self.pack) else { return };
        match h {
            Cell::Filter(i) => {
                if let Some(f) = lv.upgrades[tab.u].filter.items.get_mut(i) {
                    *f = None;
                }
            }
            Cell::Fuel(i) => {
                if let Some(f) = lv.upgrades[tab.u].fuel.items.get_mut(i) {
                    *f = None;
                }
            }
            Cell::Real(k) => {
                let Some(s) = lv.upgrades[tab.u].slots.get(k).cloned().flatten() else { return };
                // 先回背包，放不下再进物品栏
                let left = self.merge_pack(lv, s.clone(), s.count as u32);
                let left = if left > 0 { self.merge_inv(inv, s.clone(), left) } else { 0 };
                lv.upgrades[tab.u].slots[k] = s.with(left as u8);
            }
            Cell::Result => {
                let to_inv = lv.upgrades[tab.u].flag(flag::SHIFT_INV);
                for _ in 0..64 {
                    let (Some(out), _) = result_in(tab.info.kind, &lv.upgrades[tab.u], &self.plain, &self.enchantments, &self.recipes) else { break };
                    // 放得下才做
                    let fits = if to_inv {
                        (0..36).any(|i| Some(i) != self.locked() && inv.slots[i].clone().is_none_or(|d| d.same(&out) && d.count as u32 + out.count as u32 <= d.max() as u32))
                    } else {
                        let mut probe = lv.backpacks[self.pack].clone();
                        probe.insert(out.clone(), out.count as u32) == 0
                    };
                    if !fits {
                        break;
                    }
                    let Some((out, back)) = self.take_result(lv, &tab) else { break };
                    let left = if to_inv { self.merge_inv(inv, out.clone(), out.count as u32) } else { self.merge_pack(lv, out.clone(), out.count as u32) };
                    if left > 0 {
                        let _ = add(inv, Stack { count: left as u8, ..out });
                    }
                    for b in back {
                        let _ = add(inv, b);
                    }
                    if tab.info.kind == Kind::Anvil {
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    /// 点页里的格子。
    fn click_tab(&mut self, lv: &mut Packs, inv: &mut PlayerItems, h: Cell, right: bool) {
        let Some(tab) = open_tab(lv, self.pack) else { return };
        let ghost = |c: Slot| c.map(|c| Stack { count: 1, ..c });
        match h {
            Cell::Filter(i) => {
                let u = &mut lv.upgrades[tab.u];
                if let Some(f) = u.filter.items.get_mut(i) {
                    *f = ghost(inv.carried.clone());
                }
                if tab.info.kind == Kind::Refill && i < u.filter.items.len() && u.targets.len() <= i {
                    u.targets.resize(i + 1, 0);
                }
            }
            Cell::Fuel(i) => {
                if let Some(f) = lv.upgrades[tab.u].fuel.items.get_mut(i) {
                    *f = ghost(inv.carried.clone());
                }
            }
            Cell::Real(k) if k < real(tab.info.kind) => {
                let u = &mut lv.upgrades[tab.u];
                if k >= u.slots.len() {
                    u.slots.resize(k + 1, None);
                }
                let ok = if take_only(tab.info.kind, k) { None } else { inv.carried.clone().map_or(Some(true), |c| accepts(tab.info.kind, k, &c, &self.recipes)) };
                slot_click(&mut u.slots[k], &mut inv.carried, right, ok);
                if tab.info.kind == Kind::Stonecutter {
                    let have = u.slots[0].clone().map(|s| s.id);
                    if have.is_none() {
                        u.set_num(num::RECIPE, 0);
                    }
                }
            }
            Cell::Result => {
                let (Some(r), _) = result_in(tab.info.kind, &lv.upgrades[tab.u], &self.plain, &self.enchantments, &self.recipes) else { return };
                let fits = inv.carried.clone().is_none_or(|c| c.same(&r) && c.count as u32 + r.count as u32 <= c.max() as u32);
                if fits && let Some((r, back)) = self.take_result(lv, &tab) {
                    inv.carried = Some(inv.carried.clone().map_or(r.clone(), |c| Stack { count: c.count + r.count, ..c }));
                    for b in back {
                        let _ = add(inv, b);
                    }
                    self.fx.extend(sound(tab.info.kind).map(Fx::Sound));
                }
            }
            _ => {}
        }
    }

    /// 拿着桶点储罐（TankClickPayload）：满桶倒进去，空桶装出来。
    fn tank_click(&self, lv: &mut Packs, inv: &mut PlayerItems, u: usize) {
        let cap = lv.tank_capacity(self.pack);
        let Some(c) = inv.carried.clone() else { return };
        let t = &mut lv.upgrades[u];
        if let Some(fl) = bucket_fluid(c.id) {
            let amount = t.num(num::TANK);
            if (amount == 0 || t.text == fl) && amount + 1000 <= cap {
                t.text = fl.to_string();
                t.set_num(num::TANK, amount + 1000);
                inv.carried = Stack::named("bucket", 1);
            }
        } else if name(c.id) == "bucket" && t.num(num::TANK) >= 1000 {
            let fl = t.text.clone();
            t.set_num(num::TANK, t.num(num::TANK) - 1000);
            inv.carried = Stack::named(&format!("{fl}_bucket"), 1);
        }
        lv.refresh_look(self.pack);
    }

    /// 配方序号只在本次加载有效，收起的升级页也要一起清空。
    pub fn set_recipes(&mut self, recipes: &WorldRules, lv: &mut Packs) {
        // 新开背包时即使回到了基础表，存下来的旧序号也不能再用。
        self.recipes = recipes.clone();
        for (_, s, info) in lv.backpacks[self.pack].installed() {
            if info.kind == Kind::Stonecutter
                && let Some(u) = bp::upgrade_index(s.tag).and_then(|i| lv.upgrades.get_mut(i))
            {
                u.set_num(num::RECIPE, 0);
            }
        }
    }

    /// 界面上做的一件事。
    pub fn act(&mut self, a: PackAct, creative: bool, inv: &mut PlayerItems, lv: &mut Packs) {
        let ok = |c: Cell| match c {
            Cell::Pack(i) => i < lv.backpacks[self.pack].items.len(),
            Cell::Inv(i) => i < 36,
            Cell::Up(k) => k < lv.backpacks[self.pack].upgrades.len(),
            _ => true,
        };
        if let PackAct::Click(c, _) | PackAct::Quick(c) | PackAct::QuickAll(c) | PackAct::Clone(c) | PackAct::Swap(c, _) | PackAct::Drop(c, _) = a
            && !ok(c)
        {
            return;
        }
        let tab = open_tab(lv, self.pack);
        match a {
            PackAct::Click(c, right) => self.click(lv, inv, c, right),
            PackAct::Quick(c) => self.quick_move(lv, inv, c),
            PackAct::Collect => self.collect(lv, inv),
            PackAct::QuickAll(c) => self.move_all(lv, inv, c),
            PackAct::Spread(button, cells) if button != 2 || creative => {
                if cells.iter().all(|&c| ok(c)) {
                    self.spread(lv, inv, button, cells);
                }
            }
            PackAct::Clone(c) if creative && inv.carried.is_none() => {
                let s = match c {
                    Cell::Pack(i) => lv.backpacks[self.pack].items[i].clone().map(|c| c.0),
                    Cell::Inv(i) => inv.slots[i].clone(),
                    _ => None,
                };
                inv.carried = s.and_then(|s| s.with(s.max()));
            }
            PackAct::Swap(c, j) if inv.carried.is_none() => self.swap(lv, inv, c, j),
            PackAct::Drop(c, all) if inv.carried.is_none() => self.drop(lv, inv, c, all),
            PackAct::Throw(one) => {
                if let Some(c) = inv.carried.clone() {
                    let k = if one { 1 } else { c.count };
                    self.fx.extend(c.with(k).map(Fx::Throw));
                    inv.carried = c.with(c.count - k);
                }
            }
            PackAct::PutBack => self.put_back(inv),
            PackAct::Sort(names) => {
                let p = &mut lv.backpacks[self.pack];
                let names: Vec<(Stack, String)> = names.into_iter().filter_map(|(i, n)| Some((p.items.get(i as usize).cloned().flatten()?.0, n))).collect();
                p.sort(&|s| names.iter().find(|n| n.0.same(s)).map_or(String::new(), |n| n.1.clone()));
            }
            PackAct::SortBy => {
                let p = &mut lv.backpacks[self.pack];
                p.sort_by = (p.sort_by + 1) % 4;
            }
            PackAct::ToPack(filter) => self.to_pack(lv, inv, filter),
            PackAct::ToInv(filter) => self.to_inv(lv, inv, filter),
            PackAct::Toggle(k) if k < lv.backpacks[self.pack].upgrades.len() => self.toggle(lv, k),
            PackAct::Search(t) => lv.backpacks[self.pack].search = t.chars().take(50).collect(),
            PackAct::Tab(t) => {
                lv.backpacks[self.pack].tab = t;
                self.plain.clear();
            }
            PackAct::Tank(u) => {
                let p = &lv.backpacks[self.pack];
                if u < lv.upgrades.len() && p.installed().any(|(_, s, f)| f.kind == Kind::Tank && bp::upgrade_index(s.tag) == Some(u)) {
                    self.tank_click(lv, inv, u);
                }
            }
            PackAct::Setting(page, i, b) if i < lv.backpacks[self.pack].items.len() => setting(page, &mut lv.backpacks[self.pack], i, b),
            PackAct::SettingButton(id, b) => setting_button(&mut lv.backpacks[self.pack], id, b),
            PackAct::Close => self.close(lv, inv),
            // 下面的改开着的那张卡
            a => {
                let Some(t) = tab else { return };
                let u = &mut lv.upgrades[t.u];
                match a {
                    PackAct::Press(b) => press(b, u),
                    PackAct::AddTag(t) => {
                        if !u.filter.tags.contains(&t) && t.len() <= 256 && u.filter.tags.len() < 256 {
                            u.filter.tags.push(t);
                            u.filter.tags.sort();
                        }
                    }
                    PackAct::RemoveTag(k) if k < u.filter.tags.len() => {
                        u.filter.tags.remove(k);
                    }
                    PackAct::Target(i, v) if i < u.filter.items.len() && v <= TARGET_MAX => {
                        if u.targets.len() <= i {
                            u.targets.resize(i + 1, 0);
                        }
                        u.targets[i] = v;
                    }
                    PackAct::Name { text, plain } => {
                        u.text = text.chars().take(50).collect();
                        self.plain = plain.chars().take(256).collect();
                    }
                    PackAct::Recipe(k) => u.set_num(num::RECIPE, k),
                    _ => {}
                }
            }
        }
    }

    fn put_back(&mut self, inv: &mut PlayerItems) {
        if let Some(s) = inv.carried.take() {
            let left = add(inv, s.clone());
            self.fx.extend(s.with(left).map(Fx::Throw));
        }
    }

    /// 关界面：手上拿着的放回物品栏，放不下的扔出去；设置里不保持开着就关页，不记搜索词就清掉。
    fn close(&mut self, lv: &mut Packs, inv: &mut PlayerItems) {
        self.put_back(inv);
        let p = &mut lv.backpacks[self.pack];
        if p.flags & NO_KEEP_TAB != 0 {
            p.tab = 0;
        }
        if p.flags & NO_KEEP_SEARCH != 0 {
            p.search.clear();
        }
        lv.refresh_look(self.pack);
    }
}
