//! 背包里装的东西（Sophisticated Backpacks 的 InventoryHandler、UpgradeHandler、设置）。
//!
//! - 整个服务器的背包和升级卡放在一起（[`Packs`]），由服务器上的附件 [`Store`] 存档；背包、升级卡物品的 `tag` 是第几份 + 1（0 = 还没用过）。
//!   升级卡拿出来再放回去设置还在（原版存在物品组件里）。背包的颜色在 `minecraft:custom_data` 里。
//! - 一格能装超过 255 个（堆叠升级），所以格子是 (东西, 数量 u32)。
// 照 Sophisticated Backpacks 3.26.19、Sophisticated Core 重写

use crate::defs as wb;
use modapi::building::sim::item::{dye_color, item_tags, max_stack, name, origin};
use modapi::building::sim::place::Edits;
use modapi::components::{self, Compound};
use modapi::{AIR, AttachKey, BlockId, IVec3, SavedStacks, Slot, Stack, WorldRules, rules};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

// ---------------------------------------------------------------- 编号

/// 背包物品指向 [`Packs::backpacks`] 的第几个。
pub fn pack_index(tag: u32) -> Option<usize> {
    tag.checked_sub(1).map(|i| i as usize)
}

/// 升级卡指向 [`Packs::upgrades`] 的第几个。
pub fn upgrade_index(tag: u32) -> Option<usize> {
    tag.checked_sub(1).map(|i| i as usize)
}

/// 是不是背包（第几档）。
pub fn tier(id: BlockId) -> Option<usize> {
    wb::tier(name(id))
}

pub fn is_backpack(id: BlockId) -> bool {
    tier(id).is_some()
}

// ---------------------------------------------------------------- 颜色

const DATA: &str = "minecraft:custom_data";
const COLORS: [(&str, u32); 2] = [("main_color", wb::MAIN), ("accent_color", wb::ACCENT)];

fn custom(s: &Stack) -> Compound {
    match components::get(s, DATA) {
        Some(components::Tag::Compound(c)) if !s.comps.is_empty() => c,
        _ => Compound::new(),
    }
}

/// 背包物品的 (主色, 边色)，0xRRGGBB。
pub fn colors(s: &Stack) -> [u32; 2] {
    let c = custom(s);
    COLORS.map(|(k, d)| c.get(k).map_or(d, |v| v.as_i64() as u32 & 0xFF_FFFF))
}

/// 染成这两种颜色；默认的不记。
pub fn with_colors(mut s: Stack, to: [u32; 2]) -> Stack {
    let mut c = custom(&s);
    for ((k, d), v) in COLORS.into_iter().zip(to) {
        if v == d {
            c.remove(k);
        } else {
            c.insert(k.to_string(), components::Tag::Int(v as i32));
        }
    }
    let patch = [(DATA.to_string(), (!c.is_empty()).then_some(components::Tag::Compound(c)))];
    components::apply(&mut s, &patch.into());
    s
}

/// ColorHelper.calculateColor：原来的颜色（不是默认色才算）和染料平均，再把亮度拉回各自最亮分量的平均。
pub fn mix(base: u32, default: u32, dyes: &[u32]) -> u32 {
    if dyes.is_empty() {
        return base;
    }
    let (mut rgb, mut sum_max, mut n) = ([0i64; 3], 0i64, 0i64);
    let mut add = |c: u32| {
        let p = [(c >> 16 & 255) as i64, (c >> 8 & 255) as i64, (c & 255) as i64];
        sum_max += *p.iter().max().unwrap();
        for i in 0..3 {
            rgb[i] += p[i];
        }
        n += 1;
    };
    if base != default {
        add(base);
    }
    dyes.iter().for_each(|&d| add(d));
    let avg = rgb.map(|v| v / n);
    let avg_max = sum_max as f32 / n as f32;
    let max_avg = *avg.iter().max().unwrap() as f32;
    let k = |v: i64| if max_avg > 0.0 { (v as f32 * avg_max / max_avg) as u32 } else { 0 };
    (k(avg[0]) << 16 | k(avg[1]) << 8 | k(avg[2])) & 0xFF_FFFF
}

/// BackpackDyeRecipe：一个背包 + 染料；背包那一列和左边的染料染主色，那一列和右边的染边色。
pub fn dye(grid: &[Slot], w: usize) -> Slot {
    let mut pack: Option<(usize, Stack)> = None;
    let mut dyes: Vec<(usize, u32)> = Vec::new();
    for (i, s) in grid.iter().enumerate() {
        let Some(s) = s else { continue };
        if is_backpack(s.id) {
            if pack.is_some() {
                return None;
            }
            pack = Some((i % w, s.clone()));
        } else {
            dyes.push((i % w, dye_color(s.name())?));
        }
    }
    let (col, s) = pack?;
    if dyes.is_empty() {
        return None;
    }
    let main: Vec<u32> = dyes.iter().filter(|d| d.0 <= col).map(|d| d.1).collect();
    let trim: Vec<u32> = dyes.iter().filter(|d| d.0 >= col).map(|d| d.1).collect();
    let [m, a] = colors(&s);
    let c = [mix(m, wb::MAIN, &main), mix(a, wb::ACCENT, &trim)];
    Some(Stack { count: 1, ..with_colors(s, c) })
}

// ---------------------------------------------------------------- 外观

/// 画背包要知道的（原版 BackpackRenderInfo，同步给客户端的那份）：两边储罐装的什么（1 水 2 岩浆）、装了几成（0.1 一档）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// 有储罐升级：(液体, 几成)；液体 0 = 空罐。
    pub tanks: [Option<(u8, f32)>; 2],
    /// 装了永恒升级：掉在地上不消失。
    pub forever: bool,
    /// 正面展示的东西（getSlotItemCopy：格子里的，空格就是记住的那种）、转了几个 45°、往外挪几格。
    #[serde(with = "one_shown")]
    pub shown: Option<(Stack, u8, i8)>,
}

// ---------------------------------------------------------------- 升级卡

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pickup,
    Filter,
    Magnet,
    Feeding,
    Compacting,
    Void,
    Restock,
    Deposit,
    Refill,
    Inception,
    Everlasting,
    Smelting,
    AutoSmelting,
    Crafting,
    Stonecutter,
    Anvil,
    Stack,
    ToolSwapper,
    Tank,
}

/// 一种升级卡的固定参数（Config 里的默认值）。
#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub kind: Kind,
    pub advanced: bool,
    /// 过滤格数、一行几格。
    pub filter: (usize, usize),
    /// 磁铁半径。
    pub radius: f64,
    /// 堆叠倍数。
    pub mult: f64,
}

pub fn info(name: &str) -> Option<Info> {
    let advanced = name.starts_with("advanced_");
    let base = name.strip_prefix("advanced_").unwrap_or(name);
    let f = |a: (usize, usize), b: (usize, usize)| if advanced { b } else { a };
    let (kind, filter, radius, mult) = match base {
        "pickup_upgrade" => (Kind::Pickup, f((9, 3), (16, 4)), 0.0, 1.0),
        "filter_upgrade" => (Kind::Filter, f((9, 3), (16, 4)), 0.0, 1.0),
        "magnet_upgrade" => (Kind::Magnet, f((9, 3), (16, 4)), if advanced { 5.0 } else { 3.0 }, 1.0),
        "feeding_upgrade" => (Kind::Feeding, f((9, 3), (16, 4)), 0.0, 1.0),
        "compacting_upgrade" => (Kind::Compacting, f((9, 3), (16, 4)), 0.0, 1.0),
        "void_upgrade" => (Kind::Void, f((9, 3), (16, 4)), 0.0, 1.0),
        "restock_upgrade" => (Kind::Restock, f((9, 3), (16, 4)), 0.0, 1.0),
        "deposit_upgrade" => (Kind::Deposit, f((9, 3), (16, 4)), 0.0, 1.0),
        "refill_upgrade" => (Kind::Refill, f((6, 3), (12, 4)), 0.0, 1.0),
        "tool_swapper_upgrade" => (Kind::ToolSwapper, (8, 4), 0.0, 1.0),
        "inception_upgrade" => (Kind::Inception, (0, 0), 0.0, 1.0),
        "everlasting_upgrade" => (Kind::Everlasting, (0, 0), 0.0, 1.0),
        "smelting_upgrade" => (Kind::Smelting, (0, 0), 0.0, 1.0),
        "auto_smelting_upgrade" => (Kind::AutoSmelting, (8, 4), 0.0, 1.0),
        "crafting_upgrade" => (Kind::Crafting, (0, 0), 0.0, 1.0),
        "stonecutter_upgrade" => (Kind::Stonecutter, (0, 0), 0.0, 1.0),
        "anvil_upgrade" => (Kind::Anvil, (0, 0), 0.0, 1.0),
        "tank_upgrade" => (Kind::Tank, (0, 0), 0.0, 1.0),
        "stack_upgrade_starter_tier" => (Kind::Stack, (0, 0), 0.0, 1.5),
        "stack_upgrade_tier_1" => (Kind::Stack, (0, 0), 0.0, 2.0),
        "stack_upgrade_tier_2" => (Kind::Stack, (0, 0), 0.0, 4.0),
        "stack_upgrade_tier_3" => (Kind::Stack, (0, 0), 0.0, 8.0),
        "stack_upgrade_tier_4" => (Kind::Stack, (0, 0), 0.0, 16.0),
        "stack_upgrade_omega_tier" => (Kind::Stack, (0, 0), 0.0, 2.147483647E9),
        "stack_downgrade_tier_1" => (Kind::Stack, (0, 0), 0.0, 0.125),
        "stack_downgrade_tier_2" => (Kind::Stack, (0, 0), 0.0, 0.0625),
        "stack_downgrade_tier_3" => (Kind::Stack, (0, 0), 0.0, 0.03125),
        _ => return None,
    };
    Some(Info { kind, advanced, filter, radius, mult })
}

pub fn upgrade_info(id: BlockId) -> Option<Info> {
    name(id).strip_prefix(wb::NS).and_then(info)
}

/// FilterAttributes。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter<I> {
    pub tags: Vec<String>,
    pub allow: bool,
    pub durability: bool,
    pub components: bool,
    /// 0 物品 1 模组 2 标签（PrimaryMatch）。
    pub primary: u8,
    pub any_tag: bool,
    pub items: Vec<Option<I>>,
    pub by_storage: bool,
    pub by_inventory: bool,
}

impl<I> Default for Filter<I> {
    fn default() -> Self {
        Self { tags: Vec::new(), allow: false, durability: false, components: false, primary: 0, any_tag: true, items: Vec::new(), by_storage: false, by_inventory: false }
    }
}

impl<I> Filter<I> {
    pub fn map<J>(&self, f: &mut dyn FnMut(&I) -> J) -> Filter<J> {
        Filter {
            tags: self.tags.clone(),
            allow: self.allow,
            durability: self.durability,
            components: self.components,
            primary: self.primary,
            any_tag: self.any_tag,
            items: self.items.iter().map(|s| s.as_ref().map(&mut *f)).collect(),
            by_storage: self.by_storage,
            by_inventory: self.by_inventory,
        }
    }
}

impl Filter<Stack> {
    /// FilterLogic.stackMatchesFilter。
    pub fn one(&self, s: &Stack, f: &Stack) -> bool {
        let same = match self.primary {
            1 => origin(s.id) == origin(f.id),
            _ => s.id == f.id,
        };
        same && (!self.durability || s.damage == f.damage) && (!self.components || (s.tag == f.tag && s.title == f.title))
    }

    fn tag_match(&self, s: &Stack) -> bool {
        let have = item_tags(s.id);
        if self.any_tag { have.iter().any(|t| self.tags.iter().any(|x| x == t)) } else { self.tags.iter().all(|t| have.contains(&t.as_str())) }
    }

    /// FilterLogic.matchesFilter；empty_all = 空的允许表算全部允许（setEmptyAllowListMatchesEverything）。
    pub fn matches(&self, s: &Stack, empty_all: bool) -> bool {
        let empty = self.items.iter().all(|f| f.is_none());
        if self.allow {
            if self.primary == 2 { self.tag_match(s) } else { empty && empty_all || self.items.iter().flatten().any(|f| self.one(s, f)) }
        } else if self.primary == 2 {
            !self.tag_match(s)
        } else {
            empty || !self.items.iter().flatten().any(|f| self.one(s, f))
        }
    }
}

/// Upgrade.flags 的位（默认都是 0）。
pub mod flag {
    /// 磁铁：不吸物品。
    pub const NO_PICKUP: u32 = 1;
    /// 压缩：什么配方都压（默认只压可逆的）。
    pub const COMPACT_ANY: u32 = 2;
    /// 压缩 / 销毁：在界面里也起作用。
    pub const WORK_IN_GUI: u32 = 4;
    /// 喂食：受伤时不提前喂。
    pub const NO_HURT: u32 = 8;
    /// 合成 / 切石：Shift 拿成品放进玩家物品栏（默认放进背包）。
    pub const SHIFT_INV: u32 = 16;
    /// 合成：自动重填合成格；切石：自动重填原料。
    pub const REFILL: u32 = 32;
    /// 递归：里面的背包的升级先生效。
    pub const INCEPTED_FIRST: u32 = 64;
    /// 工具切换：不换武器。
    pub const NO_SWAP_WEAPON: u32 = 128;
}

/// Upgrade.nums 的下标。
pub mod num {
    /// 储罐：里面多少 mB（液体名在 text）。
    pub const TANK: usize = 0;
    /// 喂食：0 稍饿就喂 1 饿一半 2 饿满（默认 1）。
    pub const HUNGER: usize = 1;
    /// 销毁：0 总是 1 单格溢出 2 背包溢出。
    pub const VOID: usize = 2;
    /// 过滤：0 进出 1 只进 2 只出。
    pub const DIR: usize = 3;
    /// 工具切换：0 任何时候 1 只拿着工具时 2 不换。
    pub const TOOL: usize = 4;
    /// 切石：选的配方 + 1（0 = 没选）。
    pub const RECIPE: usize = 5;
    /// 熔炼：烤了多久、要烤多久、还能烧多久、这块燃料总共烧多久（刻）。
    pub const COOK: usize = 6;
    pub const COOK_TOTAL: usize = 7;
    pub const BURN: usize = 8;
    pub const BURN_TOTAL: usize = 9;
    /// 储罐：下次能自动装 / 倒桶的时刻。
    pub const TANK_COOL: usize = 10;
}

/// 每种升级卡自己有几个真格子：熔炼 原料/燃料/产物，合成 9 格，切石 1 格，铁砧 2 格，储罐 进/出/进完/出完。
pub fn own_slots(k: Kind) -> usize {
    match k {
        Kind::Smelting | Kind::AutoSmelting => 3,
        Kind::Crafting => 9,
        Kind::Stonecutter => 1,
        Kind::Anvil => 2,
        Kind::Tank => 4,
        _ => 0,
    }
}

/// 一张升级卡的设置和它自己的格子。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Upgrade<I> {
    /// 被左边的开关关掉了。
    pub off: bool,
    pub filter: Filter<I>,
    /// 自动熔炼：燃料过滤（filter 是原料过滤）。
    pub fuel: Filter<I>,
    /// 熔炼 3 格（原料、燃料、产物）、合成 9 格、切石 1 格、铁砧 2 格、储罐 2 格（进、出）。
    pub slots: Vec<Option<I>>,
    /// 各种开关（见 [`flag`]）。
    pub flags: u32,
    /// 数值：熔炼的烧完、总燃烧、烤完、总时间；喂食的饥饿线；工具切换的模式；储罐里的量……
    pub nums: Vec<i64>,
    /// 铁砧起的名字、切石选的配方、储罐里的液体。
    pub text: String,
    /// 补货升级每个过滤格对应的目标格。
    pub targets: Vec<u8>,
}

impl<I> Default for Upgrade<I> {
    fn default() -> Self {
        Self { off: false, filter: Filter::default(), fuel: Filter::default(), slots: Vec::new(), flags: 0, nums: Vec::new(), text: String::new(), targets: Vec::new() }
    }
}

impl<I> Upgrade<I> {
    pub fn map<J>(&self, f: &mut dyn FnMut(&I) -> J) -> Upgrade<J> {
        Upgrade {
            off: self.off,
            filter: self.filter.map(f),
            fuel: self.fuel.map(f),
            slots: self.slots.iter().map(|s| s.as_ref().map(&mut *f)).collect(),
            flags: self.flags,
            nums: self.nums.clone(),
            text: self.text.clone(),
            targets: self.targets.clone(),
        }
    }

    pub fn num(&self, i: usize) -> i64 {
        self.nums.get(i).copied().unwrap_or(0)
    }

    pub fn set_num(&mut self, i: usize, v: i64) {
        if self.nums.len() <= i {
            self.nums.resize(i + 1, 0);
        }
        self.nums[i] = v;
    }

    pub fn flag(&self, bit: u32) -> bool {
        self.flags & bit != 0
    }

    pub fn set_flag(&mut self, bit: u32, on: bool) {
        if on { self.flags |= bit } else { self.flags &= !bit }
    }
}

// ---------------------------------------------------------------- 背包

/// 一个背包里的东西和设置。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pack<I> {
    /// (东西（数量不算）, 数量)。
    pub items: Vec<Option<(I, u32)>>,
    pub upgrades: Vec<Option<I>>,
    /// 0 名字 1 模组 2 数量 3 标签（SortBy）。
    pub sort_by: u8,
    /// 记住的格子：(格子, 只放这种)。
    pub memory: Vec<(u16, I)>,
    /// 整理时不动的格子。
    pub no_sort: Vec<u16>,
    /// 背包正面显示的格子（ItemDisplaySettings，最多一格）、转了几个 45°、往外挪几格（−16..16）、
    /// 格子标的颜色（存的是相对默认色的偏移：染料序号 = (存的 + 14) % 16，默认红）。
    pub display: Vec<u16>,
    pub display_rot: u8,
    pub display_z: i8,
    pub display_color: u8,
    /// 不整理格标的颜色（染料序号 = (存的 + 5) % 16，默认黄绿）。
    pub no_sort_color: u8,
    /// 记忆格连 NBT 一起比（MemorySettingsCategory.ignoreNbt 取反，默认不比）。
    pub memory_nbt: bool,
    /// 主设置的开关（MainSettingsCategory）：见 [`crate::menu`]。
    pub flags: u32,
    /// 打开着的升级页（升级格的下标 + 1，0 = 都收着）。
    pub tab: u8,
    pub search: String,
}

impl<I> Default for Pack<I> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            upgrades: Vec::new(),
            sort_by: 0,
            memory: Vec::new(),
            no_sort: Vec::new(),
            display: Vec::new(),
            display_rot: 0,
            display_z: 0,
            display_color: 0,
            no_sort_color: 0,
            memory_nbt: false,
            flags: 0,
            tab: 0,
            search: String::new(),
        }
    }
}

impl<I> Pack<I> {
    pub fn map<J>(&self, f: &mut dyn FnMut(&I) -> J) -> Pack<J> {
        Pack {
            items: self.items.iter().map(|c| c.as_ref().map(|(s, n)| (f(s), *n))).collect(),
            upgrades: self.upgrades.iter().map(|s| s.as_ref().map(&mut *f)).collect(),
            sort_by: self.sort_by,
            memory: self.memory.iter().map(|(k, s)| (*k, f(s))).collect(),
            no_sort: self.no_sort.clone(),
            display: self.display.clone(),
            display_rot: self.display_rot,
            display_z: self.display_z,
            display_color: self.display_color,
            no_sort_color: self.no_sort_color,
            memory_nbt: self.memory_nbt,
            flags: self.flags,
            tab: self.tab,
            search: self.search.clone(),
        }
    }
}

/// 升级格不让换：提示（语言键、参数：@ 开头的是语言键，"@title" = 背包名字）、标红的升级格、标红的格子。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refusal {
    pub key: String,
    pub args: Vec<String>,
    pub ups: Vec<usize>,
    pub cells: Vec<usize>,
}

/// 升级的组（UpgradeGroup）：堆叠一组、熔炼一组，别的各自一组。
fn k_group(k: Kind) -> u8 {
    match k {
        Kind::Stack => 1,
        Kind::Smelting | Kind::AutoSmelting => 2,
        _ => 0,
    }
}

/// 一格（东西 + 大数量）。
pub type Cell = Option<(Stack, u32)>;

/// 数量放进 Stack（界面显示、拿到手上用；超过 255 的按 255 截）。
pub fn as_stack(c: &Cell) -> Slot {
    c.clone().map(|(s, n)| Stack { count: n.min(255) as u8, ..s })
}

impl Pack<Stack> {
    pub fn new(tier: usize) -> Self {
        let (_, slots, ups) = wb::TIERS[tier];
        Self { items: vec![None; slots as usize], upgrades: vec![None; ups as usize], ..Default::default() }
    }

    /// 档次变了（升级配方）：格子跟着变多。
    pub fn fit(&mut self, tier: usize) {
        let (_, slots, ups) = wb::TIERS[tier];
        if self.items.len() < slots as usize {
            self.items.resize(slots as usize, None);
        }
        if self.upgrades.len() < ups as usize {
            self.upgrades.resize(ups as usize, None);
        }
    }

    /// 装着的升级卡（关掉的也算）：(第几格, 那张卡, 参数)。
    pub fn installed(&self) -> impl Iterator<Item = (usize, Stack, Info)> + '_ {
        self.upgrades.iter().enumerate().filter_map(|(i, s)| s.clone().and_then(|s| upgrade_info(s.id).map(|f| (i, s, f))))
    }

    pub fn has(&self, kind: Kind) -> bool {
        self.installed().any(|u| u.2.kind == kind)
    }

    /// 一行几格（不算储罐占的列）：≤81 格 9 列，多了 12 列。
    pub fn base_cols(&self) -> usize {
        if self.items.len() <= 81 { 9 } else { 12 }
    }

    /// BackpackWrapper.getNumberOfSlotRows。
    pub fn rows(&self) -> usize {
        self.items.len().div_ceil(self.base_cols())
    }

    /// 升级占掉的列（储罐每个 2 列，TankUpgradeItem.getInventoryColumnsTaken）。
    pub fn taken(&self) -> usize {
        self.installed().filter(|u| u.2.kind == Kind::Tank).count() * 2
    }

    /// 现在能用的格子数：后面被储罐占掉的不算。
    pub fn active(&self) -> usize {
        self.active_with(self.taken())
    }

    fn active_with(&self, taken: usize) -> usize {
        self.items.len().saturating_sub(self.rows() * taken)
    }

    /// 占的列变多以前把要让出来的格子里的东西挪到前面的空格（InventoryLayoutFitter）；挪不下 = false，什么都不动。
    pub fn make_room(&mut self, taken: usize) -> bool {
        let keep = self.active_with(taken);
        let out: Vec<usize> = (keep..self.items.len()).filter(|&i| self.items[i].is_some()).collect();
        let free: Vec<usize> = (0..keep).filter(|&i| self.items[i].is_none() && self.memorized(i).is_none()).collect();
        if out.len() > free.len() {
            return false;
        }
        for (o, f) in out.into_iter().zip(free) {
            self.items[f] = self.items[o].take();
        }
        true
    }

    /// 这张升级卡能不能开关（IUpgradeWrapper.canBeDisabled）。
    pub fn can_disable(kind: Kind) -> bool {
        !matches!(kind, Kind::Crafting | Kind::Anvil | Kind::Everlasting | Kind::Stack)
    }

    /// StackUpgradeItem.getInventorySlotLimit：64 × 各堆叠卡倍数，最多 i32::MAX。
    pub fn slot_limit(&self) -> u32 {
        let mut m = 1.0f64;
        for (.., f) in self.installed().filter(|u| u.2.kind == Kind::Stack) {
            if 2.147483647E9 / f.mult < m {
                return i32::MAX as u32;
            }
            m *= f.mult;
        }
        if 3.3554431984375E7 < m { i32::MAX as u32 } else { ((m * 64.0) as u32).max(1) }
    }

    /// InventoryHandler.getBaseStackLimit：这种东西一格最多几个。
    pub fn stack_limit(&self, id: BlockId) -> u32 {
        let max = max_stack(id) as u64;
        let n = name(id);
        if n == "bundle" || n.ends_with("shulker_box") {
            return max as u32;
        }
        let base = self.slot_limit() as u64;
        if base < 64 {
            return ((max * base) as f64 / 64.0).max(1.0) as u32;
        }
        let mut limit = (max * (base / 64)).min(i32::MAX as u64);
        let rem = base % 64;
        if rem > 0 {
            limit = (limit + rem * max / 64).min(i32::MAX as u64);
        }
        limit as u32
    }

    pub fn memorized(&self, slot: usize) -> Option<Stack> {
        self.memory.iter().find(|m| m.0 as usize == slot).map(|m| m.1.clone())
    }

    /// 记住的格子只放记住的那种（MemorySettingsCategory.matchesFilter）。
    pub fn slot_accepts(&self, slot: usize, s: &Stack) -> bool {
        self.memorized(slot).is_none_or(|m| m.id == s.id && (!self.memory_nbt || m.tag == s.tag && m.title == s.title && m.damage == s.damage))
    }

    /// BackpackInventoryHandler.isAllowed：背包里放背包要有递归升级，而且放进去的那个自己不能有递归升级。
    pub fn allowed(&self, s: &Stack, inner_has_inception: bool) -> bool {
        !is_backpack(s.id) || self.has(Kind::Inception) && !inner_has_inception
    }

    /// 往一格放：返回放不下的数量。
    pub fn put(&mut self, slot: usize, s: Stack, n: u32) -> u32 {
        if !self.slot_accepts(slot, &s) {
            return n;
        }
        let limit = self.stack_limit(s.id);
        let cell = &mut self.items[slot];
        let have = match cell {
            Some((c, k)) if c.same(&Stack { count: c.count, ..s.clone() }) => *k,
            Some(_) => return n,
            None => 0,
        };
        let k = limit.saturating_sub(have).min(n);
        if k > 0 {
            *cell = Some((Stack { count: 1, ..s }, have + k));
        }
        n - k
    }

    /// 整个背包放（InventoryHandlerSlotTracker.insertItemIntoHandler）：先叠到同种的格子、再放记住这种的空格、再放别的空格。
    /// 返回放不下的数量（销毁、压缩这些升级由调用方在前后处理）。
    pub fn insert(&mut self, s: Stack, mut n: u32) -> u32 {
        let probe = Stack { count: 1, ..s.clone() };
        let act = self.active();
        for i in 0..act {
            if n == 0 {
                return 0;
            }
            if self.items[i].clone().is_some_and(|(c, _)| c.same(&probe)) {
                n = self.put(i, s.clone(), n);
            }
        }
        for i in 0..act {
            if n == 0 {
                return 0;
            }
            if self.items[i].is_none() && self.memorized(i).is_some_and(|m| m.id == s.id) {
                n = self.put(i, s.clone(), n);
            }
        }
        for i in 0..act {
            if n == 0 {
                return 0;
            }
            if self.items[i].is_none() && self.memorized(i).is_none() {
                n = self.put(i, s.clone(), n);
            }
        }
        n
    }

    /// 背包里一共有几个这种东西。
    pub fn count(&self, probe: &Stack) -> u64 {
        self.items.iter().flatten().filter(|(c, _)| c.same(&Stack { count: c.count, ..probe.clone() })).map(|c| c.1 as u64).sum()
    }

    /// 从一格拿走最多 n 个。
    pub fn take(&mut self, slot: usize, n: u32) -> Option<(Stack, u32)> {
        let (s, have) = self.items[slot].clone()?;
        let k = n.min(have);
        self.items[slot] = (have > k).then_some((s.clone(), have - k));
        (k > 0).then_some((s, k))
    }

    /// 整个背包里拿走最多 n 个这种（从后往前，同 extractItem）。
    pub fn extract(&mut self, probe: &Stack, mut n: u32) -> u32 {
        let mut got = 0;
        for i in (0..self.active()).rev() {
            if n == 0 {
                break;
            }
            if self.items[i].clone().is_some_and(|(c, _)| c.same(&Stack { count: c.count, ..probe.clone() })) {
                let k = self.take(i, n).map_or(0, |t| t.1);
                n -= k;
                got += k;
            }
        }
        got
    }

    /// InventorySorter.sortHandler：合并同种、按方式排好，先放回记住的格子，再从头放别的格子；不整理的格子不动。
    pub fn sort(&mut self, name_of: &dyn Fn(&Stack) -> String) {
        let act = self.active();
        let skip: Vec<usize> = self.no_sort.iter().map(|&s| s as usize).chain(act..self.items.len()).collect();
        let mut stacks: Vec<(Stack, u64)> = Vec::new();
        for (i, c) in self.items.iter().enumerate() {
            if skip.contains(&i) {
                continue;
            }
            if let Some((s, n)) = c {
                match stacks.iter_mut().find(|(t, _)| t.same(s)) {
                    Some(t) => t.1 += *n as u64,
                    None => stacks.push((s.clone(), *n as u64)),
                }
            }
        }
        let key = |s: &Stack| name(s.id).to_string();
        match self.sort_by {
            1 => stacks.sort_by(|a, b| origin(a.0.id).cmp(origin(b.0.id)).then_with(|| name_of(&a.0).cmp(&name_of(&b.0)))),
            2 => stacks.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| key(&a.0).cmp(&key(&b.0)))),
            3 => stacks.sort_by(|a, b| {
                if a.0.id == b.0.id {
                    return std::cmp::Ordering::Equal;
                }
                let (mut ta, mut tb) = (item_tags(a.0.id), item_tags(b.0.id));
                ta.sort();
                tb.sort();
                tb.len().cmp(&ta.len()).then_with(|| ta.cmp(&tb)).then_with(|| key(&a.0).cmp(&key(&b.0)))
            }),
            _ => stacks.sort_by_key(|a| name_of(&a.0).to_lowercase()),
        };
        // 记住的格子
        let mem: Vec<usize> = {
            let mut m: Vec<usize> = self.memory.iter().map(|m| m.0 as usize).filter(|s| !skip.contains(s) && *s < self.items.len()).collect();
            m.sort();
            m
        };
        for &i in &mem {
            self.items[i] = None;
        }
        for (s, n) in stacks.iter_mut() {
            for &i in &mem {
                if *n == 0 {
                    break;
                }
                if self.items[i].is_none() && self.slot_accepts(i, s) {
                    let k = (self.stack_limit(s.id) as u64).min(*n);
                    self.items[i] = Some((s.clone(), k as u32));
                    *n -= k;
                }
            }
        }
        let mut it = stacks.into_iter().filter(|x| x.1 > 0);
        let mut cur: Option<(Stack, u64)> = None;
        for i in 0..self.items.len() {
            if skip.contains(&i) || mem.contains(&i) {
                continue;
            }
            if cur.clone().is_none_or(|c| c.1 == 0) {
                cur = it.next();
            }
            match &mut cur {
                Some((s, n)) if *n > 0 => {
                    let k = (self.stack_limit(s.id) as u64).min(*n);
                    self.items[i] = Some((s.clone(), k as u32));
                    *n -= k;
                }
                _ => self.items[i] = None,
            }
        }
    }
}

/// 读档后：认不得的东西（变成了空气）清掉。
pub fn clean(mut p: Pack<Stack>) -> Pack<Stack> {
    let air = |s: &Stack| s.id == AIR;
    p.items.iter_mut().for_each(|c| {
        if c.clone().is_some_and(|(s, _)| air(&s)) {
            *c = None
        }
    });
    p.upgrades.iter_mut().for_each(|c| {
        if c.clone().is_some_and(|s| air(&s)) {
            *c = None
        }
    });
    p.memory.retain(|m| !air(&m.1));
    p
}

pub fn clean_upgrade(mut u: Upgrade<Stack>) -> Upgrade<Stack> {
    for list in [&mut u.filter.items, &mut u.fuel.items, &mut u.slots] {
        list.iter_mut().for_each(|c| {
            if c.clone().is_some_and(|s| s.id == AIR) {
                *c = None
            }
        });
    }
    u
}

impl Packs {
    /// 背包物品对应的那份；还没有就新建一份，把编号写进 tag。档次变了（升级配方）格子跟着变多。
    pub fn pack_of(&mut self, s: &mut Stack) -> Option<usize> {
        let t = tier(s.id)?;
        let i = match pack_index(s.tag) {
            Some(i) if i < self.backpacks.len() => i,
            _ => {
                self.backpacks.push(Pack::new(t));
                let i = self.backpacks.len() - 1;
                s.tag = i as u32 + 1;
                i
            }
        };
        self.backpacks[i].fit(t);
        Some(i)
    }

    /// 已经有的那份（没打开过的背包 = None）。
    pub fn backpack(&self, s: &Stack) -> Option<&Pack<Stack>> {
        is_backpack(s.id).then(|| pack_index(s.tag).and_then(|i| self.backpacks.get(i))).flatten()
    }

    /// 升级卡的设置；还没有就按这种卡的默认值新建一份。
    pub fn upgrade_of(&mut self, s: &mut Stack) -> Option<usize> {
        let f = upgrade_info(s.id)?;
        if let Some(i) = upgrade_index(s.tag).filter(|&i| i < self.upgrades.len()) {
            return Some(i);
        }
        let mut u = Upgrade::<Stack>::default();
        u.filter.items = vec![None; f.filter.0];
        // 销毁、补货、自动熔炼默认是允许表（setAllowByDefault）
        u.filter.allow = matches!(f.kind, Kind::Void | Kind::Refill | Kind::AutoSmelting);
        if f.kind == Kind::AutoSmelting {
            u.fuel.allow = true;
            u.fuel.items = vec![None; 4];
        }
        u.slots = vec![None; own_slots(f.kind)];
        u.set_num(num::HUNGER, 1);
        self.upgrades.push(u);
        s.tag = self.upgrades.len() as u32;
        Some(self.upgrades.len() - 1)
    }

    pub fn upgrade(&self, s: &Stack) -> Option<&Upgrade<Stack>> {
        upgrade_info(s.id).and(upgrade_index(s.tag)).and_then(|i| self.upgrades.get(i))
    }

    /// 储罐容量（TankUpgradeItem.getTankCapacity：每行格子 4000，堆叠倍数也算）。
    pub fn tank_capacity(&self, i: usize) -> i64 {
        let p = &self.backpacks[i];
        let rows = p.items.len().div_ceil(9) as f64;
        let mult = (p.slot_limit() as f64 / 64.0).max(1.0);
        (4000.0 * rows * mult).min(i32::MAX as f64) as i64
    }

    /// 背包的样子跟着储罐变（每次改了升级、储罐进出以后调一下）；变了的记进 [`Self::changed`]。
    pub fn refresh_look(&mut self, i: usize) {
        let Some(p) = self.backpacks.get(i) else { return };
        let mut l = Look::default();
        let tanks: Vec<Stack> = p.installed().filter(|u| u.2.kind == Kind::Tank).map(|u| u.1).take(2).collect();
        let cap = self.tank_capacity(i).max(1) as f32;
        for (k, t) in tanks.iter().enumerate() {
            let u = self.upgrade(t);
            let amount = u.map_or(0, |u| u.num(num::TANK)) as f32;
            let fluid = match u.map_or("", |u| u.text.as_str()) {
                "water" => 1,
                "lava" => 2,
                _ => 0,
            };
            l.tanks[k] = Some((if amount > 0.0 { fluid } else { 0 }, (amount / cap * 10.0).round() / 10.0));
        }
        l.forever = p.has(Kind::Everlasting);
        l.shown = p.display.first().and_then(|&d| {
            let d = d as usize;
            let s = p.items.get(d).cloned().flatten().map(|c| c.0).or_else(|| p.memorized(d))?;
            Some((Stack { count: 1, ..s }, p.display_rot, p.display_z))
        });
        if self.looks.len() <= i {
            self.looks.resize(i + 1, Look::default());
        }
        if self.looks[i] != l {
            self.looks[i] = l;
            self.changed.push(i as u32);
        }
    }

    /// 升级格换东西之前看行不行（IUpgradeItem.canAddUpgradeTo / canRemoveUpgradeFrom / canSwapUpgradeFor 和堆叠倍数、储罐容量、占列的检查）。
    /// new = None 是拿走。行的话储罐占列要让出来的格子已经挪好了。
    pub fn upgrade_change(&mut self, i: usize, slot: usize, new: Option<Stack>) -> Result<(), Refusal> {
        let p = &self.backpacks[i];
        let old = p.upgrades[slot].clone();
        let (oi, ni) = (old.clone().and_then(|s| upgrade_info(s.id)), new.clone().and_then(|s| upgrade_info(s.id)));
        let same = old.zip(new.clone()).is_some_and(|(a, b)| a.id == b.id);
        let fail = |key: &'static str, args: Vec<String>, ups: Vec<usize>, cells: Vec<usize>| Err(Refusal { key: key.into(), args, ups, cells });
        let others = |k: Kind| p.installed().filter(|u| u.0 != slot && u.2.kind == k).map(|u| u.0).collect::<Vec<_>>();
        // 拿走递归升级：里面不能有背包
        if oi.is_some_and(|f| f.kind == Kind::Inception) && !same {
            let cells: Vec<usize> = p.items.iter().enumerate().filter(|c| c.1.clone().is_some_and(|(s, _)| is_backpack(s.id))).map(|c| c.0).collect();
            if !cells.is_empty() {
                return fail("gui.sophisticatedbackpacks.error.remove.inception_sub_backpack", vec![], vec![], cells);
            }
        }
        if let Some(f) = ni
            && !same
        {
            let group = |k: Kind| p.installed().filter(|u| u.0 != slot && k_group(u.2.kind) == k_group(k)).map(|u| u.0).collect::<Vec<_>>();
            match f.kind {
                Kind::Stack | Kind::Smelting | Kind::AutoSmelting => {
                    let (max, name) = if f.kind == Kind::Stack { (3, "upgrade_group.sophisticatedcore.stack_upgrades") } else { (1, "upgrade_group.sophisticatedcore.cooking_upgrades") };
                    let g = group(f.kind);
                    if g.len() >= max {
                        return fail("gui.sophisticatedcore.error.add.only_x_upgrades_allowed", vec![max.to_string(), format!("@{name}"), "@title".into()], g, vec![]);
                    }
                }
                Kind::Inception | Kind::ToolSwapper | Kind::Everlasting => {
                    let o = others(f.kind);
                    if !o.is_empty() {
                        let key = match f.kind {
                            Kind::Inception => "gui.sophisticatedbackpacks.error.add.inception_exists",
                            Kind::ToolSwapper => "gui.sophisticatedbackpacks.error.add.tool_swapper_exists",
                            _ => "gui.sophisticatedbackpacks.error.add.everlasting_exists",
                        };
                        return fail(key, vec![], o, vec![]);
                    }
                }
                Kind::Tank => {
                    let o = others(Kind::Tank);
                    if o.len() >= 2 {
                        return fail("gui.sophisticatedcore.error.add.two_tank_upgrades_present", vec![], o, vec![]);
                    }
                }
                _ => {}
            }
        }
        // 换了以后的堆叠倍数还装得下现有的东西
        let mut t = Pack::<Stack> { upgrades: p.upgrades.clone(), ..Default::default() };
        t.upgrades[slot] = new.clone();
        let (before, after) = (p.slot_limit(), t.slot_limit());
        if after < before {
            let cells: Vec<usize> = p.items.iter().enumerate().filter(|c| c.1.clone().is_some_and(|(s, n)| n > 1 && n > t.stack_limit(s.id))).map(|c| c.0).collect();
            if !cells.is_empty() {
                return fail("gui.sophisticatedcore.error.remove.stack_low_multiplier", vec![after.to_string()], vec![slot], cells);
            }
        }
        // 储罐：里面的量要装得下
        let rows = p.items.len().div_ceil(9) as f64;
        let cap = |limit: u32| (4000.0 * rows * (limit as f64 / 64.0).max(1.0)).min(i32::MAX as f64);
        let tanks: Vec<Stack> = t.installed().filter(|u| u.2.kind == Kind::Tank).map(|u| u.1).collect();
        for tk in tanks {
            let amount = self.upgrade(&tk).map_or(0, |u| u.num(num::TANK)) as f64;
            let need = amount / cap(after);
            if need > 1.0 {
                return fail("gui.sophisticatedcore.error.add.tank_capacity_high", vec![format!("{}", (need * 10.0).ceil() / 10.0)], vec![slot], vec![]);
            }
        }
        // 储罐占列
        let taken = t.taken();
        let p = &mut self.backpacks[i];
        if taken > p.taken() && !p.make_room(taken) {
            let keep = p.active_with(taken);
            let cells: Vec<usize> = (keep..p.items.len()).collect();
            let n = cells.len().to_string();
            let name = new.map_or(String::new(), |s| format!("@item.sophisticatedbackpacks.{}", wb::short(s.id)));
            return fail("gui.sophisticatedcore.error.add.needs_occupied_inventory_slots", vec![n, name], vec![], cells);
        }
        Ok(())
    }

    /// 复制一份（创造模式放下 / 中键拿）：里面的东西、升级卡的设置都各自一份，tag 改成新的那份。
    pub fn copy_pack(&mut self, s: &mut Stack) {
        let Some(i) = pack_index(s.tag).filter(|&i| is_backpack(s.id) && i < self.backpacks.len()) else { return };
        let mut p = self.backpacks[i].clone();
        for c in p.upgrades.iter_mut().flatten() {
            if let Some(u) = upgrade_index(c.tag).filter(|&u| u < self.upgrades.len()) {
                self.upgrades.push(self.upgrades[u].clone());
                c.tag = self.upgrades.len() as u32;
            }
        }
        self.backpacks.push(p);
        s.tag = self.backpacks.len() as u32;
        self.refresh_look(self.backpacks.len() - 1);
    }

    /// 背包里有没有装递归升级（放进别的背包要看）。
    pub fn has_inception(&self, s: &Stack) -> bool {
        self.backpack(s).is_some_and(|p| p.has(Kind::Inception))
    }
}

// ---------------------------------------------------------------- 整个服务器的背包

/// 整个服务器的背包和升级卡。
#[derive(Default)]
pub struct Packs {
    /// 背包物品的 tag 指这里。
    pub backpacks: Vec<Pack<Stack>>,
    /// 升级卡的设置：升级卡的 tag 指这里。
    pub upgrades: Vec<Upgrade<Stack>>,
    /// 每个背包现在的样子，和变了还没告诉客户端的。
    pub looks: Vec<Look>,
    pub changed: Vec<u32>,
    /// 各张卡的冷却，不存档。
    pub work: crate::work::Work,
}

/// 服务器上的附件：[`Packs`] 的句柄，克隆出来的是同一份。
#[derive(Clone, Default)]
pub struct Store(Arc<Mutex<Packs>>);

pub type StoreKey = AttachKey<Store>;

impl Store {
    pub fn lock(&self) -> MutexGuard<'_, Packs> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 存进附件、消息里的一件物品；认不出来的读成空气，由 [`clean`] 清掉。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Saved(pub Stack);

impl Serialize for Saved {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        SavedStacks(vec![self.0.clone()]).serialize(s)
    }
}

impl<'de> Deserialize<'de> for Saved {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self(SavedStacks::deserialize(d)?.0.first().cloned().unwrap_or(Stack::new(AIR, 1))))
    }
}

mod one_shown {
    use super::{Saved, Stack};
    use modapi::AIR;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<(Stack, u8, i8)>, s: S) -> Result<S::Ok, S::Error> {
        v.clone().map(|(x, r, z)| (Saved(x), r, z)).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<(Stack, u8, i8)>, D::Error> {
        let v = Option::<(Saved, u8, i8)>::deserialize(d)?;
        Ok(v.filter(|v| v.0.0.id != AIR).map(|(x, r, z)| (x.0, r, z)))
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct File {
    backpacks: Vec<Pack<Saved>>,
    upgrades: Vec<Upgrade<Saved>>,
}

impl Serialize for Store {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let p = self.lock();
        let f = &mut |s: &Stack| Saved(s.clone());
        File { backpacks: p.backpacks.iter().map(|p| p.map(f)).collect(), upgrades: p.upgrades.iter().map(|u| u.map(f)).collect() }.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Store {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let f = File::deserialize(d)?;
        let g = &mut |s: &Saved| s.0.clone();
        let mut p = Packs { backpacks: f.backpacks.iter().map(|p| clean(p.map(g))).collect(), upgrades: f.upgrades.iter().map(|u| clean_upgrade(u.map(g))).collect(), ..Default::default() };
        for i in 0..p.backpacks.len() {
            p.refresh_look(i);
        }
        Ok(Self(Arc::new(Mutex::new(p))))
    }
}

// ---------------------------------------------------------------- 存取（InventoryHandler + 升级的放入回调）

/// 压缩配方：N×N 个同样的东西合成什么、合出来的能不能拆回 N² 个（RecipeHelper.getCompactingResult、CompactingShape.*_UNCRAFTABLE）。
#[derive(Clone, Copy)]
struct Compact {
    out: Stack,
    n: u32,
    back: bool,
}

static COMPACT: LazyLock<Mutex<HashMap<BlockId, [Option<Compact>; 2]>>> = LazyLock::new(Default::default);

fn compact_shape(id: BlockId, w: usize) -> Option<Compact> {
    let r = rules();
    if r.remainder(id).is_some() {
        return None;
    }
    let out = r.craft(&vec![Some(Stack::new(id, 1)); w * w], w)?;
    let back = r.craft(&[Some(Stack { count: 1, ..out.clone() })], 1).is_some_and(|b| b.id == id && b.count as usize == w * w);
    Some(Compact { out, n: (w * w) as u32, back })
}

/// CompactingUpgradeWrapper.getCompactingDefinition：高级的先试 3×3；只压可逆的，除非开了“什么都压”。
fn compact_def(id: BlockId, three: bool, any: bool) -> Option<Compact> {
    let [two, nine] = COMPACT.lock().unwrap_or_else(PoisonError::into_inner).entry(id).or_insert_with(|| [compact_shape(id, 2), compact_shape(id, 3)]).clone();
    let ok = |c: &Compact| c.back || any;
    three.then_some(nine).flatten().filter(ok).or(two.filter(ok))
}

impl Pack<Stack> {
    /// 还能放进几个（不算销毁）。
    pub fn room(&self, s: &Stack) -> u64 {
        let probe = Stack { count: 1, ..s.clone() };
        let limit = self.stack_limit(s.id) as u64;
        (0..self.active())
            .filter(|&i| self.slot_accepts(i, &probe))
            .map(|i| match self.items[i].clone() {
                Some((c, k)) if c.same(&probe) => limit.saturating_sub(k as u64),
                Some(_) => 0,
                None => limit,
            })
            .sum()
    }
}

/// 背包里一个生效的升级：在哪个背包（递归时可能是里面那个）、哪一格、卡、参数、设置编号。
#[derive(Clone, Copy, Debug)]
pub struct Active {
    pub pack: usize,
    pub slot: usize,
    pub card: Stack,
    pub info: Info,
    pub up: usize,
}

impl Packs {
    /// 一个背包自己装着的、没关掉的升级。
    pub fn pack_upgrades(&self, i: usize) -> Vec<Active> {
        let Some(p) = self.backpacks.get(i) else { return vec![] };
        p.installed()
            .filter_map(|(slot, card, info)| {
                let up = upgrade_index(card.tag).filter(|&u| u < self.upgrades.len())?;
                (!self.upgrades[up].off).then_some(Active { pack: i, slot, card, info, up })
            })
            .collect()
    }

    /// 递归升级：这个背包和里面那些背包（InceptionInventoryHandler 的顺序；里面的背包还没建过就建一份）。
    pub fn pack_chain(&mut self, i: usize) -> Vec<usize> {
        let Some(inc) = self.pack_upgrades(i).into_iter().find(|a| a.info.kind == Kind::Inception) else { return vec![i] };
        let inner_first = self.upgrades[inc.up].flag(flag::INCEPTED_FIRST);
        let mut subs = Vec::new();
        for c in 0..self.backpacks[i].items.len() {
            let Some((mut s, n)) = self.backpacks[i].items[c].clone() else { continue };
            if !is_backpack(s.id) {
                continue;
            }
            if let Some(j) = self.pack_of(&mut s)
                && j != i
            {
                self.backpacks[i].items[c] = Some((s, n));
                subs.push(j);
            }
        }
        if inner_first {
            subs.push(i);
            subs
        } else {
            let mut v = vec![i];
            v.extend(subs);
            v
        }
    }

    /// 这个背包和递归进去的背包里所有生效的升级（里面背包的升级也起作用）。
    pub fn chain_upgrades(&mut self, i: usize) -> Vec<Active> {
        self.pack_chain(i).into_iter().flat_map(|j| self.pack_upgrades(j)).collect()
    }

    /// ContentsFilterLogic.matchesFilter：“按背包里有的”就看背包里（含记住的格子）有没有这种。
    pub fn contents_match(&self, a: &Active, s: &Stack) -> bool {
        let f = &self.upgrades[a.up].filter;
        if !f.by_storage {
            return f.matches(s, false);
        }
        let p = &self.backpacks[a.pack];
        p.items.iter().flatten().any(|(c, _)| f.one(s, c)) || p.memory.iter().any(|(_, m)| f.one(s, m))
    }

    /// 往一个背包放（InventoryHandler.insertItem）：销毁（总是 / 单格溢出 / 背包溢出）→ 放 → 压缩。返回放不下的数量。
    pub fn pack_put(&mut self, i: usize, s: Stack, n: u32) -> u32 {
        if n == 0 || i >= self.backpacks.len() {
            return n;
        }
        if is_backpack(s.id) && !self.backpacks[i].allowed(&s, self.has_inception(&s)) {
            return n;
        }
        let ups = self.pack_upgrades(i);
        let void = |lv: &Self, t: i64| ups.iter().any(|a| a.info.kind == Kind::Void && lv.upgrades[a.up].num(num::VOID) == t && lv.upgrades[a.up].filter.matches(&s, false));
        if void(self, 0) {
            return 0;
        }
        let slot_void = void(self, 1);
        let probe = Stack { count: 1, ..s.clone() };
        let p = &mut self.backpacks[i];
        let act = p.active();
        let mut left = n;
        let mut touched = Vec::new();
        for c in 0..act {
            if left > 0 && p.items[c].clone().is_some_and(|(x, _)| x.same(&probe)) {
                let l = p.put(c, s.clone(), left);
                if l < left {
                    touched.push(c);
                }
                left = l;
            }
        }
        let had = p.count(&probe) > 0;
        if left > 0 && !(slot_void && had) {
            let empties: Vec<usize> = (0..act)
                .filter(|&c| p.items[c].is_none() && p.memorized(c).is_some_and(|m| m.id == s.id))
                .chain((0..act).filter(|&c| p.items[c].is_none() && p.memorized(c).is_none()))
                .collect();
            for c in empties {
                if left == 0 {
                    break;
                }
                let l = p.put(c, s.clone(), left);
                if l < left {
                    touched.push(c);
                    // 单格溢出：一种东西只占一格，多的销毁
                    if slot_void {
                        left = 0;
                        break;
                    }
                }
                left = l;
            }
        }
        if left > 0 && (slot_void || void(self, 2)) {
            left = 0;
        }
        if !touched.is_empty() {
            for a in ups.iter().filter(|a| a.info.kind == Kind::Compacting) {
                for &c in &touched {
                    self.compact_slot(a, c);
                }
            }
        }
        left
    }

    /// CompactingUpgradeWrapper.tryCompacting：够 N² 个、放得下成品就一直压。
    pub fn compact_slot(&mut self, a: &Active, c: usize) {
        let Some((x, _)) = self.backpacks[a.pack].items.get(c).cloned().flatten() else { return };
        let u = &self.upgrades[a.up];
        if !u.filter.matches(&x, false) {
            return;
        }
        let Some(d) = compact_def(x.id, a.info.advanced, u.flag(flag::COMPACT_ANY)) else { return };
        let probe = Stack { count: 1, ..x };
        for _ in 0..4096 {
            let p = &self.backpacks[a.pack];
            if p.count(&probe) < d.n as u64 || p.room(&d.out) < d.out.count as u64 {
                break;
            }
            self.backpacks[a.pack].extract(&probe, d.n);
            self.pack_put(a.pack, d.out.clone(), d.out.count as u32);
        }
    }

    /// 往背包放，递归进去的背包也算（getInventoryForUpgradeProcessing）。返回放不下的数量。
    pub fn io_insert(&mut self, i: usize, s: Stack, mut n: u32) -> u32 {
        for j in self.pack_chain(i) {
            n = self.pack_put(j, s.clone(), n);
            if n == 0 {
                break;
            }
        }
        n
    }

    /// 从背包（含递归进去的）拿最多 n 个这种。
    pub fn io_extract(&mut self, i: usize, probe: &Stack, mut n: u32) -> u32 {
        let mut got = 0;
        for j in self.pack_chain(i) {
            let k = self.backpacks[j].extract(probe, n);
            got += k;
            n -= k;
            if n == 0 {
                break;
            }
        }
        got
    }
}

impl Packs {
    /// 对着有格子的方块用背包（Shift+右键拿着背包、C 键）：存放、补货升级各做一遍（InventoryInteractionHelper）。
    /// 背包里没有这两种升级 = None；有的话返回快捷栏上方提示的最后一条（语言键、几叠）。
    pub fn interact(&mut self, e: &mut Edits, p: IVec3, face: usize, s: &mut Stack) -> Option<(&'static str, usize)> {
        if !e.is_container(p) || e.ports(p, face).is_empty() {
            return None;
        }
        let i = self.pack_of(s)?;
        let ups: Vec<Active> = self.chain_upgrades(i).into_iter().filter(|a| matches!(a.info.kind, Kind::Deposit | Kind::Restock)).collect();
        let mut msg = None;
        for a in ups {
            let n = if a.info.kind == Kind::Deposit { self.deposit(e, &a, p, face) } else { self.restock(e, &a, p, face) };
            msg = Some(match (a.info.kind, n) {
                (Kind::Deposit, 0) => ("gui.sophisticatedbackpacks.status.nothing_to_deposit", 0),
                (Kind::Deposit, n) => ("gui.sophisticatedbackpacks.status.stacks_deposited", n),
                (_, 0) => ("gui.sophisticatedbackpacks.status.nothing_to_restock", 0),
                (_, n) => ("gui.sophisticatedbackpacks.status.stacks_restocked", n),
            });
        }
        msg
    }

    /// DepositUpgradeWrapper.depositToHandler：背包（含递归的）里合过滤的东西一叠一叠放进去。
    fn deposit(&mut self, e: &mut Edits, a: &Active, p: IVec3, face: usize) -> usize {
        let f = self.upgrades[a.up].filter.clone();
        let here: Vec<Stack> = if f.by_inventory { e.ports(p, face).into_iter().filter_map(|(q, k)| slot_at(e, q, k)).collect() } else { vec![] };
        let ok = |s: &Stack| if f.by_inventory { here.iter().any(|h| f.one(s, h)) } else { f.matches(s, false) };
        let mut moved = 0;
        for j in self.pack_chain(a.pack) {
            for c in 0..self.backpacks[j].items.len() {
                loop {
                    let Some((s, n)) = self.backpacks[j].items[c].clone() else { break };
                    if !ok(&s) {
                        break;
                    }
                    let k = n.min(s.max() as u32) as u8;
                    let left = e.put_into(p, face, Stack { count: k, ..s }).map_or(0, |r| r.count);
                    if left == k {
                        break;
                    }
                    self.backpacks[j].take(c, (k - left) as u32);
                    moved += 1;
                }
            }
        }
        moved
    }

    /// RestockUpgradeWrapper.restockFromHandler：箱子里合过滤的东西放进背包。
    fn restock(&mut self, e: &mut Edits, a: &Active, p: IVec3, face: usize) -> usize {
        let mut moved = 0;
        for (q, k) in e.ports(p, face) {
            let Some(s) = slot_at(e, q, k) else { continue };
            if !self.contents_match(a, &s) {
                continue;
            }
            let left = self.io_insert(a.pack, s.clone(), s.count as u32) as u8;
            if left < s.count {
                e.entity(q).items[k] = s.with(left);
                e.inventory_changed(q);
                moved += 1;
            }
        }
        moved
    }
}

fn slot_at(e: &Edits, p: IVec3, k: usize) -> Slot {
    e.lv.entities.get(&p).and_then(|b| b.items.get(k).cloned().flatten())
}

impl Upgrade<Stack> {
    /// 沿用基础配方表走一刻。
    pub fn cook(&mut self) -> bool {
        self.cook_in(&WorldRules::default())
    }

    /// 熔炼升级每刻（CookingLogic.tick；按刻数算，和原版熔炉一样）：0 原料、1 燃料、2 成品。返回烧着没有。
    pub fn cook_in(&mut self, recipes: &WorldRules) -> bool {
        if self.slots.len() < 3 {
            return false;
        }
        let (input, fuel, out) = (self.slots[0].clone(), self.slots[1].clone(), self.slots[2].clone());
        let mut burn = self.num(num::BURN);
        let mut cook = self.num(num::COOK);
        if burn > 0 {
            burn -= 1;
        }
        let fits = input.and_then(|s| recipes.cook_in("furnace", s.id)).filter(|(o, _)| {
            let limit = o.max() as u16;
            out.map_or(o.count as u16 <= limit, |s| s.same(o) && s.count as u16 + o.count as u16 <= limit)
        });
        if burn > 0 || fuel.is_some() && input.is_some() {
            if burn == 0
                && fits.is_some()
                && let Some(f) = fuel
            {
                let t = recipes.fuel_in("furnace", f.id) as i64;
                if t > 0 {
                    burn = t;
                    self.set_num(num::BURN_TOTAL, t);
                    self.slots[1] = f.with(f.count - 1).or_else(|| recipes.remainder(f.id));
                }
            }
            match fits {
                Some((o, time)) if burn > 0 => {
                    let time = recipes.nominal_time("furnace", time);
                    self.set_num(num::COOK_TOTAL, time as i64);
                    cook += 1;
                    if cook >= time as i64 {
                        cook = 0;
                        let s = input.unwrap();
                        // 湿海绵烘干时，燃料格里的空桶变成水桶
                        if s.name() == "wet_sponge" && self.slots[1].clone().is_some_and(|f| f.name() == "bucket" && f.count == 1) {
                            self.slots[1] = Stack::named("water_bucket", 1);
                        }
                        self.slots[0] = s.with(s.count - 1);
                        let n = out.map_or(0, |x| x.count);
                        self.slots[2] = Some(Stack { count: n + o.count, ..o });
                    }
                }
                _ => cook = 0,
            }
        } else if cook > 0 {
            cook = (cook - 2).max(0);
        }
        self.set_num(num::BURN, burn);
        self.set_num(num::COOK, cook);
        burn > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defs::short;
    use crate::testkit::{install, own};
    use modapi::reg;

    #[test]
    fn mix_like_original() {
        install();
        // 默认色 + 一个红染料 = 红染料本身
        assert_eq!(mix(wb::MAIN, wb::MAIN, &[0xB02E26]), 0xB02E26);
        // 黄 + 黄绿
        let c = mix(wb::MAIN, wb::MAIN, &[0xFED83D, 0x80C71F]);
        assert!(c >> 16 & 255 > 150 && c >> 8 & 255 > 150, "{c:06X}");
    }

    /// 装一个背包、给它装上这些升级卡（返回背包编号和每张卡的设置编号）。
    fn rig(lv: &mut Packs, tier_name: &str, cards: &[&str]) -> (usize, Vec<usize>) {
        let mut b = own(tier_name).unwrap();
        let i = lv.pack_of(&mut b).unwrap();
        let mut ups = Vec::new();
        for (k, c) in cards.iter().enumerate() {
            let mut s = own(c).unwrap();
            ups.push(lv.upgrade_of(&mut s).unwrap());
            lv.backpacks[i].upgrades[k] = Some(s);
        }
        (i, ups)
    }

    #[test]
    fn compacting_nuggets() {
        install();
        let mut lv = Packs::default();
        let (i, _) = rig(&mut lv, "diamond_backpack", &["advanced_compacting_upgrade"]);
        let nug = Stack::named("iron_nugget", 1).unwrap();
        assert_eq!(lv.pack_put(i, nug.clone(), 20), 0);
        let p = &lv.backpacks[i];
        assert_eq!(p.count(&nug), 2, "18 个压成 2 锭，剩 2 粒");
        assert_eq!(p.count(&Stack::named("iron_ingot", 1).unwrap()), 2);
    }

    #[test]
    fn void_modes() {
        install();
        let mut lv = Packs::default();
        let (i, ups) = rig(&mut lv, "backpack", &["void_upgrade"]);
        let dirt = Stack::named("dirt", 1).unwrap();
        lv.upgrades[ups[0]].filter.items[0] = Some(dirt.clone());
        // 总是：放不进去
        assert_eq!(lv.pack_put(i, dirt.clone(), 10), 0);
        assert_eq!(lv.backpacks[i].count(&dirt), 0);
        // 单格溢出：只占一格
        lv.upgrades[ups[0]].set_num(num::VOID, 1);
        assert_eq!(lv.pack_put(i, dirt.clone(), 200), 0);
        assert_eq!(lv.backpacks[i].count(&dirt), 64);
        // 背包溢出：塞满以后多的销毁
        lv.upgrades[ups[0]].set_num(num::VOID, 2);
        assert_eq!(lv.pack_put(i, dirt.clone(), 27 * 64), 0);
        assert_eq!(lv.backpacks[i].count(&dirt), 27 * 64);
    }

    #[test]
    fn smelting_upgrade() {
        install();
        let mut u = Upgrade::<Stack> { slots: vec![None; 3], ..Default::default() };
        u.slots[0] = Stack::named("raw_iron", 2);
        u.slots[1] = Stack::named("coal", 1);
        for _ in 0..400 {
            u.cook();
        }
        assert_eq!(u.slots[2].clone().map(|s| (s.name(), s.count)), Some(("iron_ingot", 2)));
        assert!(u.slots[1].is_none());
    }

    #[test]
    fn smelting_upgrade_uses_world_recipe() {
        let hooks = install();
        let pack = modtest::RulesDir::new();
        std::fs::create_dir_all(pack.path().join("data/backpack_test/recipe")).unwrap();
        pack.write(
            "data/backpack_test/recipe/flint.json",
            r#"{"type":"minecraft:smelting","ingredient":"minecraft:flint","result":{"id":"minecraft:glass","count":2},"cookingtime":4}"#,
        );
        let mut commands = sim::commands::Commands::new(None, hooks);
        commands.load_packs(vec![modjar::pack::Pack::open(pack.path()).unwrap()], hooks);
        let recipes = commands.world_rules();
        let input = Stack::named("flint", 2).unwrap();
        let fuel = Stack::named("coal", 1).unwrap();
        assert_eq!(recipes.cook_in("furnace", input.id), Some((Stack::named("glass", 2).unwrap(), 4)));

        let mut u = Upgrade::<Stack> { slots: vec![Some(input), Some(fuel), Stack::named("glass", 63)], ..Default::default() };
        u.cook_in(recipes);
        assert_eq!(u.slots, [Some(input), Some(fuel), Stack::named("glass", 63)]);

        u.slots[2] = Stack::named("glass", 62);
        for _ in 0..3 {
            u.cook_in(recipes);
        }
        assert_eq!(u.slots[0], Some(input));
        assert_eq!(u.slots[2], Stack::named("glass", 62));
        u.cook_in(recipes);
        assert_eq!(u.slots, [input.with(1), None, Stack::named("glass", 64)]);
    }

    #[test]
    fn stack_limits() {
        install();
        let mut p = Pack::new(0);
        assert_eq!(p.slot_limit(), 64);
        p.upgrades[0] = own("stack_upgrade_tier_2");
        assert_eq!(p.slot_limit(), 256);
        let stone = reg().item("stone").unwrap();
        assert_eq!(p.stack_limit(stone), 256);
        let sword = reg().item("iron_sword").unwrap();
        assert_eq!(p.stack_limit(sword), 4);
        // 放 300 个石头：一格 256，再一格 44
        assert_eq!(p.insert(Stack::new(stone, 1), 300), 0);
        assert_eq!(p.items[0].clone().unwrap().1, 256);
        assert_eq!(p.items[1].clone().unwrap().1, 44);
        p.upgrades[0] = own("stack_upgrade_omega_tier");
        assert_eq!(p.slot_limit(), i32::MAX as u32);
    }

    #[test]
    fn memory_and_sort() {
        install();
        let mut p = Pack::new(0);
        let stone = reg().item("stone").unwrap();
        let dirt = reg().item("dirt").unwrap();
        p.memory.push((5, Stack::new(stone, 1)));
        p.insert(Stack::new(dirt, 1), 10);
        p.insert(Stack::new(stone, 1), 10);
        assert_eq!(p.items[0].clone().unwrap().0.id, dirt);
        assert_eq!(p.items[5].clone().unwrap().0.id, stone);
        p.items[3] = Some((Stack::new(dirt, 1), 5));
        p.sort(&|s| name(s.id).to_string());
        assert_eq!(p.items[0].clone().unwrap().1, 15);
        assert_eq!(p.items[5].clone().unwrap().0.id, stone);
        assert!(p.items[1].is_none() && p.items[3].is_none());
    }

    #[test]
    fn upgrade_recipe_keeps_contents() {
        use modapi::building::sim::item::Name;
        install();
        let c = Stack::named("copper_ingot", 1);
        let b = with_colors(Stack { tag: 7, title: Name::new("二"), ..own("backpack").unwrap() }, [0xB02E26, 0x3C44AA]);
        let grid = [c.clone(), c.clone(), c.clone(), c.clone(), Some(b), c.clone(), c.clone(), c.clone(), c];
        let out = rules().craft(&grid, 3).unwrap();
        assert_eq!((short(out.id), out.tag, out.title.clone(), colors(&out)), ("copper_backpack", 7, Name::new("二"), [0xB02E26, 0x3C44AA]));
        let s = Stack::named("string", 1);
        let l = Stack::named("leather", 1);
        let grid = [s.clone(), l.clone(), s.clone(), s.clone(), Stack::named("chest", 1), s, l.clone(), l.clone(), l];
        assert_eq!(short(rules().craft(&grid, 3).unwrap().id), "backpack");
    }

    #[test]
    fn dye_columns() {
        install();
        let b = own("backpack").unwrap();
        let red = Stack::named("red_dye", 1);
        let blue = Stack::named("blue_dye", 1);
        // 红在左边一列 → 主色；蓝在右边 → 边色
        let grid = [red, Some(b.clone()), blue, None, None, None, None, None, None];
        let out = dye(&grid, 3).unwrap();
        assert_eq!(colors(&out), [0xB02E26, 0x3C44AA]);
        assert!(dye(&[Some(b), None, None, None], 2).is_none());
    }
}
