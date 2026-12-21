//! 物品栏界面（原版交互参考 第 9、10 章）：生存的 InventoryScreen、创造的 CreativeModeInventoryScreen。
//! 点击规则照 AbstractContainerMenu.doClick / InventoryMenu.quickMoveStack / CreativeModeInventoryScreen.slotClicked。
//! 方块的界面（箱子、熔炉、工作台、切石机、漏斗、发射器、合成器、铁砧）也在这里：格子和背包一样走同一套点击规则。
//! 方块里的东西每次处理输入、每次画之前从 Level 抄一份到 bag，处理完写回去。
//! 物品页、顺序照原版 CreativeModeTabs（导出在 blocks.bin 里）。没有的：已保存的快捷栏页。配方书在 recipe_book.rs。

use std::time::Instant;

use super::Gui;
use super::canvas::Canvas;
use super::jei::{self, Jei};
use super::menu::edit::Edit;
use super::recipe_book::{self, Book, Ghost, Reply};
use crate::home::{Do, panel::Panel};
use crate::inventory::{Inventory, Slot, Stack, max_stack};
use glam::IVec3;
use sim::level::{BlockEntity, Kind, Level, kind};
use sim::rules::{Recipe, rules};
use sim::uses::Menu;
use world::BlockId;
use crate::curio;
use world::blocks::reg;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlotRef {
    /// 玩家物品栏 0..36（0..9 快捷栏）
    Inv(usize),
    /// 0 脚 1 腿 2 胸 3 头
    Armor(usize),
    Offhand,
    Craft(usize),
    Result,
    /// 创造模式物品网格第 k 格（显示的那一页）
    Grid(usize),
    /// 创造“生存模式物品栏”页的摧毁物品格
    Bin,
    /// 方块里的第 k 格
    Box(usize),
    /// 合成器的结果：只看不能拿
    Show,
    /// 饰品栏第 k 格
    Curio(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    /// 物品页：reg().tabs 的下标（建筑、染色、自然、功能、红石）。
    Items(usize),
    Search,
    Inventory,
}

/// 物品页的先后（reg().tabs 的下标）。照 NeoForge 的 CreativeTabsScreenPage 分页：每页 10 个，前 5 个在上排；
/// 搜索、物品栏每页都有（第 7 列）。第 1 页是原版的 10 页，模组的从第 2 页起（枪械、家具、食物模组）。
fn order() -> &'static [usize] {
    static O: std::sync::LazyLock<Vec<usize>> = std::sync::LazyLock::new(|| (0..reg().tabs.len()).collect());
    &O
}
const PER_PAGE: usize = 10;

impl Tab {
    /// 全部页签。
    pub fn all() -> Vec<Tab> {
        order().iter().map(|&i| Tab::Items(i)).chain([Tab::Search, Tab::Inventory]).collect()
    }
    pub fn pages() -> usize {
        order().len().div_ceil(PER_PAGE)
    }
    /// 第几页的页签（搜索、物品栏每页都有）。
    fn on(page: usize) -> Vec<Tab> {
        order().iter().skip(page * PER_PAGE).take(PER_PAGE).map(|&i| Tab::Items(i)).chain([Tab::Search, Tab::Inventory]).collect()
    }
    /// 在第几页（搜索、物品栏 = None，哪页都有）。
    fn page(self) -> Option<usize> {
        match self {
            Tab::Items(i) => order().iter().position(|&k| k == i).map(|p| p / PER_PAGE),
            _ => None,
        }
    }
    fn top(self) -> bool {
        match self {
            Tab::Items(i) => order().iter().position(|&k| k == i).unwrap_or(0) % PER_PAGE < PER_PAGE / 2,
            Tab::Search => true,
            Tab::Inventory => false,
        }
    }
    fn column(self) -> u32 {
        match self {
            Tab::Items(i) => (order().iter().position(|&k| k == i).unwrap_or(0) % (PER_PAGE / 2)) as u32,
            Tab::Search | Tab::Inventory => 6,
        }
    }
    fn right(self) -> bool {
        matches!(self, Tab::Search | Tab::Inventory)
    }
    fn key(self) -> &'static str {
        match self {
            Tab::Items(i) if i >= world::food::FIRST_TAB => world::food::mod_tab(i - world::food::FIRST_TAB).0,
            Tab::Items(i) => ["itemGroup.buildingBlocks", "itemGroup.coloredBlocks", "itemGroup.natural", "itemGroup.functional", "itemGroup.redstone", "itemGroup.tools", "itemGroup.combat", "itemGroup.foodAndDrink", "itemGroup.ingredients", "itemGroup.spawnEggs", "itemGroup.guns", "furniture.itemGroup.refurbished_furniture"][i],
            Tab::Search => "itemGroup.search",
            Tab::Inventory => "itemGroup.inventory",
        }
    }
    /// 页签上画的物品（CreativeModeTabs）。
    fn icon(self) -> Option<BlockId> {
        let n = match self {
            Tab::Items(i) if i >= world::food::FIRST_TAB => world::food::mod_tab(i - world::food::FIRST_TAB).3,
            Tab::Items(i) => ["bricks", "cyan_wool", "grass_block", "oak_sign", "redstone", "diamond_pickaxe", "diamond_sword", "golden_apple", "iron_ingot", "pig_spawn_egg", "ak47", "oak_table"][i],
            Tab::Search => return None,
            Tab::Inventory => "chest",
        };
        reg().item(n)
    }
    /// 这一页的物品，按原版顺序。搜索页 = 各页合起来去重。
    pub fn items(self) -> Vec<BlockId> {
        let r = reg();
        let page = |i: usize| r.tabs[i].iter().map(|&k| r.items[k as usize].id);
        match self {
            Tab::Items(i) => page(i).collect(),
            Tab::Search => {
                let mut seen = std::collections::HashSet::new();
                order().iter().copied().flat_map(page).filter(|&id| seen.insert(id)).collect()
            }
            Tab::Inventory => vec![],
        }
    }
    /// 创造模式物品栏里摆的：工程师蓝图按类别各一张（EngineersBlueprintItem.fillCreativeTab，没类别的不摆）。
    fn stacks(self) -> Vec<Stack> {
        self.items()
            .into_iter()
            .flat_map(|id| {
                if sim::item::name(id) == "blueprint" {
                    sim::tech::workbench::categories().into_iter().filter_map(sim::tech::workbench::blueprint).collect()
                } else {
                    vec![Stack::new(id, 1)]
                }
            })
            .collect()
    }
    fn tab_x(self) -> f32 {
        let c = self.column() as f32;
        if self.right() { 195.0 - 27.0 * (7.0 - c) + 1.0 } else { 27.0 * c }
    }
}

pub enum Action {
    Throw(Stack),
    Sound(&'static str),
    /// 按钮的咔哒声。
    Click,
    /// 铁砧用了一次（有可能变旧）。
    Forged(IVec3),
    /// 家具的机器。
    Home(Do),
    /// 右键便当袋（BundleItem.overrideStackedOnOther / overrideOtherStackedOnMe），要动 Level 的打包表。
    Lunch(SlotRef),
    /// 拿着东西右键物品栏里的工具箱：塞进去（ToolboxItem.overrideOtherStackedOnMe）。
    Toolbox(SlotRef),
    /// 按着 Caps Lock 把手上的热食并到这一格上（HotFoodMerge），要动 Level 的打包表。
    HotMerge(SlotRef),
}

/// 这个界面能摆哪种配方（JEI 的 “+”）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Station {
    None,
    /// 几格宽的合成格。
    Craft(usize),
    /// 炉子：smelting / blasting / smoking。
    Furnace(&'static str),
}

struct Quick {
    button: u8,
    kind: u8,
    set: Vec<usize>,
}

pub struct Screen {
    pub creative: bool,
    pub tab: Tab,
    w: f32,
    h: f32,
    left: f32,
    top: f32,
    slots: Vec<(SlotRef, f32, f32)>,
    scroll: f32,
    pub search: String,
    /// 现在这一页显示的物品，和它是按哪一页、哪个搜索词算的。
    grid: Vec<Stack>,
    grid_for: Option<(Tab, String)>,
    quick: Option<Quick>,
    skip_release: bool,
    last_click: Option<(Instant, Option<usize>, u8)>,
    double: bool,
    scrolling: bool,
    pressed_tab: Option<Tab>,
    /// 页签翻到第几页。
    pub page: usize,
    pub actions: Vec<Action>,
    /// 打开的是哪个方块；None = 自己的物品栏。
    pub menu: Option<Menu>,
    /// 方块的名字（贴图、标题、规则都看它）。
    block: &'static str,
    /// 方块里的东西、进度（熔炉：剩余燃烧、总共、烧了多久、要多久；合成器：停用的格子）。
    bag: Vec<Slot>,
    data: [u16; 4],
    powered: bool,
    /// 合成 / 切石 / 铁砧的结果。
    result: Slot,
    /// 切石机选了第几个、列表滚到哪；铁砧要用掉几个材料。
    pick: Option<usize>,
    pick_for: Option<BlockId>,
    used: u8,
    /// 铁砧的名字框、它对应的是哪一叠、那东西本来的名字。
    name: Edit,
    name_for: Slot,
    plain: String,
    /// 容器自己的名字（Stack::title）。
    title: u32,
    /// 邮箱起的名字。
    label: String,
    /// 配方书：背包、工作台、熔炉类才有。
    pub book: Option<Book>,
    /// 家具的机器：格子以外的东西。
    pub panel: Option<Panel>,
    gui: (f32, f32),
    /// 开着饰品栏（CuriosScreen）。
    pub worn: bool,
    /// 从创造物品栏翻过来的：留着配方书，翻回去时换回来。
    spare: Option<Option<Book>>,
    books: [bool; 2],
    /// 合成格上次是什么样、那时能合出哪几种、挑了哪一种（Polymorph）。
    grid_was: Option<Vec<Slot>>,
    outs: Vec<Stack>,
    chosen: Slot,
    /// 正开着那排可选的结果。
    choosing: bool,
    /// Mouse Tweaks：拖着的是哪个键、上次在哪一格、右键有没有离开过第一格、没凑够一格的滚轮。
    tweak: Option<(u8, Option<usize>, bool)>,
    rolled: f32,
    /// 手上拿着开的（工具箱）：快捷栏这一格动不了（ToolboxMenu.setBlockedSlot）。
    pub held: Option<usize>,
}

const OUTSIDE: Option<usize> = None;


impl Screen {
    pub fn open(creative: bool, tab: Tab, gui_size: (f32, f32), books: &[[bool; 2]; 4]) -> Self {
        let mut s = Self {
            creative,
            tab,
            w: 0.0,
            h: 0.0,
            left: 0.0,
            top: 0.0,
            slots: Vec::new(),
            scroll: 0.0,
            search: String::new(),
            grid: Vec::new(),
            grid_for: None,
            quick: None,
            skip_release: false,
            last_click: None,
            double: false,
            scrolling: false,
            pressed_tab: None,
            page: tab.page().unwrap_or(0),
            actions: Vec::new(),
            menu: None,
            block: "",
            bag: Vec::new(),
            data: [0; 4],
            powered: false,
            result: None,
            pick: None,
            pick_for: None,
            used: 0,
            name: Edit::new("", 50),
            name_for: None,
            plain: String::new(),
            title: 0,
            label: String::new(),
            book: (!creative).then(|| Book::new(0, 2, books[0])),
            panel: None,
            gui: gui_size,
            worn: false,
            spare: None,
            books: books[0],
            grid_was: None,
            outs: Vec::new(),
            chosen: None,
            choosing: false,
            tweak: None,
            rolled: 0.0,
            held: None,
        };
        s.layout(gui_size);
        s
    }

    /// 打开一个方块的界面。
    pub fn block(menu: Menu, block: BlockId, lv: &Level, gui_size: (f32, f32), books: &[[bool; 2]; 4]) -> Self {
        let mut s = Self::open(true, Tab::Inventory, gui_size, books);
        s.creative = false;
        (s.menu, s.block) = (Some(menu), reg().block(block).name);
        let k = match (menu, s.block) {
            (Menu::Craft(_), _) => Some(0),
            (Menu::Furnace(_), "blast_furnace") => Some(2),
            (Menu::Furnace(_), "smoker") => Some(3),
            (Menu::Furnace(_), _) => Some(1),
            _ => None,
        };
        s.book = k.map(|k| Book::new(k, 3, books[k]));
        if let Menu::Device(p) = menu {
            s.panel = Some(Panel::new(p, block));
        }
        s.load(lv, block);
        s.layout(gui_size);
        s
    }

    /// /trashcan：一个 4 行的空箱子，关掉就没了。
    pub fn trash(&mut self, label: String) {
        self.label = label;
        self.bag = vec![None; 36];
    }

    /// 这个界面里的东西存在哪几个方块里。
    fn boxes(&self) -> Vec<IVec3> {
        match self.menu {
            Some(Menu::Chest(a, b)) => [Some(a), b].into_iter().flatten().collect(),
            Some(Menu::Furnace(p) | Menu::Hopper(p) | Menu::Dispenser(p) | Menu::Crafter(p) | Menu::Cage(p) | Menu::Device(p)) => vec![p],
            _ => vec![],
        }
    }

    /// 把方块里的东西抄过来。
    pub fn load(&mut self, lv: &Level, block: BlockId) {
        if let Some(Menu::Ender(_)) = self.menu {
            self.bag = lv.ender.clone();
            return;
        }
        if self.menu.is_some_and(|m| m.pos() == crate::essentials::HERE) {
            return;
        }
        // 货架：8 个箱子各 27 格，东西在箱子物品自己的那包里
        if let Some((m, list)) = self.panel.as_ref().and_then(|p| p.ie()).and_then(|ie| ie.shelf) {
            let crates = lv.entities.get(&m).map_or(&[][..], |b| &b.items[..]);
            self.bag = list.iter().flat_map(|&i| crates.get(i).copied().flatten().map_or_else(|| vec![None; 27], |c| sim::tech::crates::contents(&lv.packs, &c))).collect();
            return;
        }
        let each = self.panel.as_ref().and_then(|p| p.slot_count()).unwrap_or_else(|| sim::level::slot_count(block));
        self.bag.clear();
        self.title = self.boxes().iter().find_map(|p| lv.entities.get(p).map(|b| b.title).filter(|&t| t != 0)).unwrap_or(0);
        for p in self.boxes() {
            let be = lv.entities.get(&p);
            (0..each).for_each(|i| self.bag.push(be.and_then(|b| b.items.get(i).copied()).flatten()));
            self.data = be.map_or([0; 4], |b| b.data);
            self.label = lv.home_at(p).name.clone();
        }
        self.powered = reg().is(block, "triggered", "true");
    }

    /// 改过的写回去。返回哪几个方块变了。
    pub fn store(&self, lv: &mut Level, block: BlockId) -> Vec<IVec3> {
        if let Some(Menu::Ender(_)) = self.menu {
            lv.ender.clone_from(&self.bag);
            return vec![];
        }
        if self.menu.is_some_and(|m| m.pos() == crate::essentials::HERE) {
            return vec![];
        }
        if let Some((m, list)) = self.panel.as_ref().and_then(|p| p.ie()).and_then(|ie| ie.shelf) {
            return if lv.shelf_store(m, list, &self.bag) { vec![m] } else { vec![] };
        }
        let k = kind(block);
        let each = self.panel.as_ref().and_then(|p| p.slot_count()).unwrap_or_else(|| sim::level::slot_count(block));
        let mut out = Vec::new();
        // 木箱改了名字（CrateMenu.receiveMessageFromScreen）
        if let (Some(Menu::Device(p)), Some(n)) = (self.menu, self.panel.as_ref().and_then(|p| p.ie()).and_then(|ie| ie.new_name()))
            && let Some(be) = lv.entities.get_mut(&p)
        {
            let t = sim::item::title_id(&n);
            if be.title != t {
                be.title = t;
                out.push(p);
            }
        }
        for (p, new) in self.boxes().into_iter().zip(self.bag.chunks(each.max(1))) {
            if !lv.entities.contains_key(&p) {
                lv.restore(p, k, BlockEntity { items: vec![None; each], ..Default::default() });
            }
            let be = lv.entities.get_mut(&p).unwrap();
            let mask = k == Kind::Crafter && be.data[0] != self.data[0];
            if be.items != new || mask {
                be.items = new.to_vec();
                if mask {
                    be.data[0] = self.data[0];
                }
                out.push(p);
            }
        }
        out
    }

    /// 合成格几格：背包 2×2，工作台 3×3。
    fn grid_size(&self) -> usize {
        if matches!(self.menu, Some(Menu::Craft(_))) { 9 } else { 4 }
    }

    /// 重算结果格、名字框、配方书。
    pub fn update(&mut self, gui: &Gui, inv: &Inventory) {
        if matches!(self.menu, Some(Menu::Anvil(_))) && self.name_for != inv.craft[0] {
            self.name_for = inv.craft[0];
            self.plain = inv.craft[0].map_or(String::new(), |s| gui.item_name(s.id));
            self.name = Edit::new(&inv.craft[0].map_or(String::new(), |s| gui.stack_name(&s)), 50);
        }
        self.calc(inv);
        let n = self.grid_size();
        if let Some(b) = &mut self.book {
            b.update(gui, &inv.items, if b.kind == 0 { &inv.craft[..n] } else { &self.bag[..1] });
        }
    }

    /// 正在打字的框。
    pub fn field(&mut self) -> Option<&mut Edit> {
        if matches!(self.menu, Some(Menu::Anvil(_))) && self.name_for.is_some() {
            return Some(&mut self.name);
        }
        if let Some(p) = &mut self.panel {
            return p.field();
        }
        self.book.as_mut().filter(|b| b.open && b.focused).map(|b| &mut b.search)
    }

    /// 在打字吗；是的话输入框在哪。
    pub fn typing(&self) -> Option<[f32; 4]> {
        if matches!(self.menu, Some(Menu::Anvil(_))) && self.name_for.is_some() {
            return Some([self.left + 58.0, self.top + 20.0, 111.0, 16.0]);
        }
        if let Some([x, y, w, h]) = self.panel.as_ref().and_then(|p| p.typing()) {
            return Some([self.left + x, self.top + y, w, h]);
        }
        if self.creative && self.tab == Tab::Search {
            return Some([self.left + 82.0, self.top + 6.0, 80.0, 9.0]);
        }
        self.book.as_ref().filter(|b| b.open && b.focused).map(|_| Book::field(self.gui))
    }

    /// 屏幕太窄，配方书盖住了界面。
    fn hidden(&self) -> bool {
        Book::narrow(self.gui) && self.book.as_ref().is_some_and(|b| b.open)
    }

    /// Esc：窄屏时先关配方书。返回 true = 关的是配方书。
    pub fn escape(&mut self) -> bool {
        let h = self.hidden();
        if h && let Some(b) = &mut self.book {
            b.set_open(false);
        }
        h
    }

    /// 回车：再摆一次上次点的配方。
    pub fn again(&mut self, inv: &mut Inventory, shift: bool, creative: bool) -> bool {
        let Some(r) = self.book.as_ref().filter(|b| b.open).and_then(|b| b.again) else { return false };
        if let Reply::Place(r, max) = self.book.as_mut().unwrap().choose(r, shift) {
            self.place_recipe(inv, &rules().book[r], max, creative);
        }
        self.actions.push(Action::Click);
        true
    }

    /// 照配方把原料从物品栏挪进格子（ServerPlaceRecipe）。不够就显示红色虚影。
    fn place_recipe(&mut self, inv: &mut Inventory, recipe: &Recipe, max: bool, creative: bool) {
        let n = self.grid_size();
        let cook = recipe.cook > 0;
        if !cook {
            (self.chosen, self.grid_was) = (Some(recipe.out), None);
        }
        let input: Vec<SlotRef> = if cook { vec![SlotRef::Box(0)] } else { (0..n).map(SlotRef::Craft).collect() };
        let mut clear = input.clone();
        if cook {
            clear.push(SlotRef::Box(2));
        }
        let grid: Vec<Slot> = input.iter().map(|&r| self.get(inv, r)).collect();
        // 格子里的收不回来就不动（创造模式可以丢掉）
        if !creative {
            let mut test = inv.clone();
            if grid.iter().flatten().any(|&s| test.add(s, false) > 0) {
                return;
            }
        }
        let have = recipe_book::stock(inv.items.iter().chain(&grid));
        let best = recipe_book::biggest(&recipe.key, &have);
        let spots = if cook { vec![(0, 0)] } else { let w = if n == 9 { 3 } else { 2 }; recipe_book::spots(recipe, w, w) };
        let used = if best > 0 {
            let same = if cook { grid[0].is_some_and(|s| recipe.key[0].contains(&s.id)) } else { self.result.is_some_and(|s| s.id == recipe.out.id) };
            if same && grid.iter().flatten().any(|s| best.min(s.max() as u32) < s.count as u32 + 1) {
                return;
            }
            let want = match (max, same) {
                (true, _) => best,
                (_, true) => grid.iter().flatten().map(|s| s.count as u32 + 1).min().unwrap_or(1),
                _ => 1,
            };
            let Some(used) = recipe_book::assign(&recipe.key, &have, want) else { return };
            let cap = used.iter().flatten().map(|&id| max_stack(id) as u32).min().unwrap_or(64).min(want);
            let Some(used) = recipe_book::assign(&recipe.key, &have, cap) else { return };
            Some((used, cap))
        } else {
            None
        };
        for r in clear {
            if let Some(s) = self.get(inv, r) {
                let left = inv.add(s, false);
                if left > 0 {
                    self.actions.push(Action::Throw(Stack { count: left, ..s }));
                }
                self.set(inv, r, None);
            }
        }
        match used {
            Some((used, count)) => {
                for (cell, k) in spots {
                    let Some(id) = used[k] else { continue };
                    let mut got = 0;
                    while got < count as u8 {
                        let Some(s) = inv.items.iter_mut().find(|s| s.is_some_and(|s| s.id == id && recipe_book::plain(&s))) else { break };
                        got += sim::item::take(s, count as u8 - got).map_or(0, |s| s.count);
                    }
                    self.set(inv, input[cell], Stack::new(id, got).with(got));
                }
            }
            None => {
                let list = |ids: &[BlockId]| ids.iter().map(|&i| Stack::new(i, 1)).collect::<Vec<_>>();
                let mut ghost = vec![Ghost { slot: if cook { SlotRef::Box(2) } else { SlotRef::Result }, items: vec![recipe.out] }];
                ghost.extend(spots.iter().map(|&(cell, k)| Ghost { slot: input[cell], items: list(&recipe.key[k]) }));
                if cook && self.get(inv, SlotRef::Box(1)).is_none() {
                    ghost.push(Ghost { slot: SlotRef::Box(1), items: list(&rules().fuels()) });
                }
                if let Some(b) = &mut self.book {
                    b.ghost = ghost;
                }
            }
        }
        self.calc(inv);
    }

    pub fn station(&self) -> Station {
        match self.menu {
            None if !self.creative => Station::Craft(2),
            Some(Menu::Craft(_)) => Station::Craft(3),
            Some(Menu::Furnace(_)) => Station::Furnace(match self.block {
                "blast_furnace" => "blasting",
                "smoker" => "smoking",
                _ => "smelting",
            }),
            _ => Station::None,
        }
    }

    /// 进度箭头在哪、点了看哪几类配方（JEI 的 addRecipeClickArea）。
    pub fn arrow(&self) -> Option<([f32; 4], Vec<&'static str>)> {
        if self.hidden() {
            return None;
        }
        let ([x, y, w, h], l) = match (self.station(), self.menu) {
            (Station::Craft(2), _) => ([137.0, 29.0, 10.0, 13.0], vec!["crafting"]),
            (Station::Craft(_), _) => ([88.0, 32.0, 28.0, 23.0], vec!["crafting"]),
            (Station::Furnace(u), _) => ([78.0, 32.0, 28.0, 23.0], vec![u, match u { "blasting" => "blasting_fuel", "smoking" => "smoking_fuel", _ => "smelting_fuel" }]),
            (_, Some(Menu::Device(_))) => self.panel.as_ref()?.arrow()?,
            (_, Some(Menu::Anvil(_))) => ([102.0, 48.0, 22.0, 15.0], vec!["anvil"]),
            _ => return None,
        };
        Some(([self.left + x, self.top + y, w, h], l))
    }

    /// 界面左右边到哪（连同配方书）：两边空出来的地方给 JEI。
    pub fn bounds(&self) -> (f32, f32) {
        let (l, r) = (self.left, self.left + self.w + if self.panel.is_some() { 25.0 } else { 0.0 });
        match &self.book {
            Some(b) if b.open => {
                let x = Book::origin(self.gui).0;
                (l.min(x - 32.0), r.max(x + 149.0))
            }
            _ if self.curios() => (l - 33.0, r),
            _ => (l, r),
        }
    }

    /// 鼠标下面那一格的东西。
    pub fn under(&self, inv: &Inventory, mx: f32, my: f32) -> Slot {
        self.get(inv, self.slots[self.hovered(mx, my)?].0)
    }

    /// 摆配方能用的：物品栏，加上已经在格子里的。
    pub fn stock(&self, inv: &Inventory) -> Vec<Slot> {
        let own: &[Slot] = match self.station() {
            Station::Craft(n) => &inv.craft[..n * n],
            Station::Furnace(_) => &self.bag[..1],
            Station::None => &[],
        };
        inv.items.iter().chain(own).copied().collect()
    }

    /// JEI 的 “+”：摆配方，或者往炉子里添燃料。
    pub fn jei_place(&mut self, inv: &mut Inventory, p: jei::recipes::Place, max: bool, creative: bool) {
        if let Some(b) = &mut self.book {
            b.forget();
        }
        match p {
            jei::recipes::Place::Recipe(r) => self.place_recipe(inv, r, max, creative),
            jei::recipes::Place::Fuel(id) => {
                let now = self.bag.get(1).copied().flatten();
                let mut n = now.map_or(0, |s| s.count);
                if now.is_some_and(|s| s.id != id) {
                    return;
                }
                let want = if max { max_stack(id) } else { (n + 1).min(max_stack(id)) };
                while n < want {
                    let Some(s) = inv.items.iter_mut().find(|s| s.is_some_and(|s| s.id == id && recipe_book::plain(&s))) else { break };
                    n += sim::item::take(s, want - n).map_or(0, |s| s.count);
                }
                self.set(inv, SlotRef::Box(1), Stack::new(id, n).with(n));
            }
        }
    }

    fn calc(&mut self, inv: &Inventory) {
        self.result = match self.menu {
            None if self.creative => None,
            None | Some(Menu::Craft(_)) => {
                // 每帧都会来问，摆的东西没变就不用再翻一遍配方
                let n = self.grid_size();
                if self.grid_was.as_deref() != Some(&inv.craft[..n]) {
                    self.outs = rules().craft_all(&inv.craft[..n], if n == 9 { 3 } else { 2 });
                    self.grid_was = Some(inv.craft[..n].to_vec());
                }
                let pick = self.outs.iter().find(|o| self.chosen.is_some_and(|c| c.id == o.id));
                let out = pick.or(self.outs.first()).copied();
                self.choosing &= self.outs.len() > 1;
                out
            }
            Some(Menu::Cutter(_)) => {
                let id = inv.craft[0].map(|s| s.id);
                if id != self.pick_for {
                    (self.pick_for, self.pick, self.scroll) = (id, None, 0.0);
                }
                id.zip(self.pick).and_then(|(id, k)| rules().cut(id).get(k).copied())
            }
            Some(Menu::Anvil(_)) => {
                let (out, n) = forge(inv.craft[0], inv.craft[1], &self.name.text(), &self.plain);
                self.used = n;
                out
            }
            Some(Menu::Crafter(_)) => rules().craft(&self.bag, 3),
            Some(Menu::Device(_)) => self.panel.as_ref().and_then(|p| p.result()),
            _ => None,
        };
    }

    /// 拿走结果：用掉材料。
    fn take_result(&mut self, inv: &mut Inventory) -> Slot {
        let out = self.result?;
        if self.panel.is_some() {
            return None; // 工作站的材料在方块里，交给 Do::Make
        }
        match self.menu {
            Some(Menu::Cutter(_)) => {
                inv.craft[0] = inv.craft[0].and_then(|s| s.with(s.count - 1));
                self.actions.push(Action::Sound("ui.stonecutter.take_result"));
            }
            Some(Menu::Anvil(p)) => {
                inv.craft[0] = None;
                inv.craft[1] = inv.craft[1].and_then(|s| s.with(s.count - self.used.min(s.count)));
                self.actions.push(Action::Forged(p));
            }
            _ => {
                let n = self.grid_size();
                for s in rules().consume(&mut inv.craft[..n]) {
                    let left = inv.add(s, false);
                    if left > 0 {
                        self.actions.push(Action::Throw(Stack { count: left, ..s }));
                    }
                }
            }
        }
        self.calc(inv);
        Some(out)
    }

    /// 鸡笼里有鸡：画在哪。
    pub fn hen(&self) -> Option<[f32; 4]> {
        let (l, t) = (self.left, self.top);
        (matches!(self.menu, Some(Menu::Cage(_))) && self.data[1] > 0).then_some([l + 108.0, t, l + 174.0, t + 62.0])
    }

    /// 方块自己的格子摆在哪（各个 Menu 类的 addSlot）和界面高度。
    fn block_slots(&self) -> (Vec<(SlotRef, f32, f32)>, f32) {
        let grid = |n: usize, w: usize, x: f32, y: f32, f: fn(usize) -> SlotRef| (0..n).map(move |k| (f(k), x + (k % w) as f32 * 18.0, y + (k / w) as f32 * 18.0)).collect::<Vec<_>>();
        use SlotRef::*;
        match self.menu {
            Some(Menu::Chest(..) | Menu::Ender(_)) => (grid(self.bag.len(), 9, 8.0, 18.0, Box), if self.shulker() { 167.0 } else { 114.0 + self.bag.len().div_ceil(9) as f32 * 18.0 }),
            Some(Menu::Furnace(_)) => (vec![(Box(0), 56.0, 17.0), (Box(1), 56.0, 53.0), (Box(2), 116.0, 35.0)], 166.0),
            Some(Menu::Craft(_)) => ([vec![(Result, 124.0, 35.0)], grid(9, 3, 30.0, 17.0, Craft)].concat(), 166.0),
            Some(Menu::Cutter(_)) => (vec![(Craft(0), 20.0, 33.0), (Result, 143.0, 33.0)], 166.0),
            Some(Menu::Hopper(_)) => (grid(5, 5, 44.0, 20.0, Box), 133.0),
            Some(Menu::Dispenser(_)) => (grid(9, 3, 62.0, 17.0, Box), 166.0),
            Some(Menu::Crafter(_)) => ([grid(9, 3, 26.0, 17.0, Box), vec![(Show, 134.0, 35.0)]].concat(), 166.0),
            Some(Menu::Cage(_)) => (grid(3, 3, 0.0, 31.0, Box).into_iter().enumerate().map(|(k, s)| (s.0, 24.0 + k as f32 * 36.0, s.2)).collect(), 156.0),
            Some(Menu::Anvil(_)) => (vec![(Craft(0), 27.0, 47.0), (Craft(1), 76.0, 47.0), (Result, 134.0, 47.0)], 166.0),
            _ => (vec![], 166.0),
        }
    }

    fn shulker(&self) -> bool {
        self.block.ends_with("shulker_box")
    }

    pub fn layout(&mut self, gui: (f32, f32)) {
        self.gui = gui;
        self.place(gui);
        if self.book.as_ref().is_some_and(|b| b.open) && !Book::narrow(gui) {
            self.left = 177.0 + ((gui.0 - self.w - 200.0) / 2.0).floor();
        }
    }

    /// 饰品栏现在看得见吗（配方书打开时让位）。
    fn curios(&self) -> bool {
        self.worn && self.menu.is_none() && !self.creative && !self.book.as_ref().is_some_and(|b| b.open)
    }

    /// 打开 / 关上饰品栏。创造模式的物品栏翻到生存那一面，关上再翻回来。
    pub fn wear(&mut self, on: bool) {
        if on == self.worn || self.menu.is_some() {
            return;
        }
        self.worn = on;
        if on {
            if self.creative {
                self.creative = false;
                self.spare = Some(self.book.replace(Book::new(0, 2, self.books)));
            }
            if let Some(b) = self.book.as_mut().filter(|b| b.open) {
                b.set_open(false);
            }
        } else if let Some(b) = self.spare.take() {
            (self.creative, self.tab, self.book) = (true, Tab::Inventory, b);
        }
        self.layout(self.gui);
    }

    /// 第 k 格右上角的小圆点（RenderButton）：显不显示。
    fn eye(&self, k: usize) -> [f32; 4] {
        let (x, y) = curio::spot(k);
        [self.left + x + 12.0, self.top + y - 1.0, 8.0, 8.0]
    }

    /// 饰品栏按钮（CuriosButton，左上角）。
    fn curio_button(&self) -> Option<[f32; 4]> {
        let [x, y] = match self.menu {
            None if !self.creative => [28.0, 10.0],
            None if self.tab == Tab::Inventory => [75.0, 8.0],
            _ => return None,
        };
        (!self.hidden()).then_some([self.left + x, self.top + y, 10.0, 10.0])
    }

    /// 配方书按钮的位置。
    fn book_button(&self) -> [f32; 4] {
        let m = (self.gui.1 / 2.0).floor();
        let (x, y) = match self.menu {
            None => (104.0, m - 22.0),
            Some(Menu::Craft(_)) => (5.0, m - 49.0),
            _ => (20.0, m - 49.0),
        };
        [self.left + x, y, 20.0, 18.0]
    }

    fn place(&mut self, gui: (f32, f32)) {
        if self.menu.is_some() {
            let (w, h, mut v, [x0, y]) = match &self.panel {
                Some(p) => p.layout(),
                None => {
                    let (v, h) = self.block_slots();
                    (176.0, h, v, [8.0, if self.shulker() { 84.0 } else { h - 82.0 }])
                }
            };
            (self.w, self.h) = (w, h);
            let (nudge, gap) = self.panel.as_ref().map_or((0.0, 58.0), |p| (p.nudge(), p.hotbar_gap()));
            (self.left, self.top) = (((gui.0 - w) / 2.0).floor() + nudge, ((gui.1 - h) / 2.0).floor());
            for k in 0..27 {
                v.push((SlotRef::Inv(k + 9), x0 + (k % 9) as f32 * 18.0, y + (k / 9) as f32 * 18.0));
            }
            for k in 0..9 {
                v.push((SlotRef::Inv(k), x0 + k as f32 * 18.0, y + gap));
            }
            self.slots = v;
            return;
        }
        let (w, h) = if self.creative { (195.0, 136.0) } else { (176.0, 166.0) };
        self.w = w;
        self.h = h;
        self.left = ((gui.0 - w) / 2.0).floor();
        self.top = ((gui.1 - h) / 2.0).floor();
        let mut v = Vec::new();
        if !self.creative || self.tab == Tab::Inventory {
            // InventoryMenu 的槽号顺序：0 结果，1–4 合成，5–8 头胸腿脚，9–35 背包，36–44 快捷栏，45 副手
            let ci = self.creative;
            v.push((SlotRef::Result, if ci { -2000.0 } else { 154.0 }, if ci { -2000.0 } else { 28.0 }));
            for k in 0..4 {
                let (c, r) = ((k % 2) as f32, (k / 2) as f32);
                v.push((SlotRef::Craft(k), if ci { -2000.0 } else { 98.0 + c * 18.0 }, if ci { -2000.0 } else { 18.0 + r * 18.0 }));
            }
            for i in 0..4 {
                let a = SlotRef::Armor(3 - i);
                if ci {
                    v.push((a, 54.0 + (i / 2) as f32 * 54.0, 6.0 + (i % 2) as f32 * 27.0));
                } else {
                    v.push((a, 8.0, 8.0 + i as f32 * 18.0));
                }
            }
            for r in 0..3 {
                for c in 0..9 {
                    let y0 = if ci { 54.0 } else { 84.0 };
                    let x0 = if ci { 9.0 } else { 8.0 };
                    v.push((SlotRef::Inv(c + (r + 1) * 9), x0 + c as f32 * 18.0, y0 + r as f32 * 18.0));
                }
            }
            for c in 0..9 {
                v.push((SlotRef::Inv(c), if ci { 9.0 } else { 8.0 } + c as f32 * 18.0, if ci { 112.0 } else { 142.0 }));
            }
            v.push((SlotRef::Offhand, if ci { 35.0 } else { 77.0 }, if ci { 20.0 } else { 62.0 }));
            if ci {
                v.push((SlotRef::Bin, 173.0, 112.0));
            } else if self.curios() {
                (0..curio::COUNT).for_each(|k| {
                    let (x, y) = curio::spot(k);
                    v.push((SlotRef::Curio(k), x, y));
                });
            }
        } else {
            for y in 0..5 {
                for x in 0..9 {
                    v.push((SlotRef::Grid(x + y * 9), 9.0 + x as f32 * 18.0, 18.0 + y as f32 * 18.0));
                }
            }
            for x in 0..9 {
                v.push((SlotRef::Inv(x), 9.0 + x as f32 * 18.0, 112.0));
            }
        }
        self.slots = v;
    }

    /// 换了页、改了搜索词：重算显示哪些。搜索词对名字和英文编号都有效。
    fn refresh(&mut self, gui: &Gui) {
        if self.grid_for.as_ref().is_some_and(|(t, q)| *t == self.tab && *q == self.search) {
            return;
        }
        if self.grid_for.is_some() {
            self.scroll = 0.0;
        }
        self.grid = self.tab.stacks();
        let q = self.search.trim().to_lowercase();
        if self.tab == Tab::Search && !q.is_empty() {
            self.grid.retain(|&Stack { id, .. }| gui.item_name(id).to_lowercase().contains(&q) || reg().item_of(id).is_some_and(|i| i.name.contains(&q)));
        }
        self.grid_for = Some((self.tab, self.search.clone()));
    }

    fn rows(&self) -> usize {
        self.grid.len().div_ceil(9).saturating_sub(5)
    }

    fn get(&self, inv: &Inventory, r: SlotRef) -> Slot {
        match r {
            SlotRef::Inv(i) => inv.items[i],
            SlotRef::Armor(i) => inv.armor[i],
            SlotRef::Curio(i) => inv.curios.slots[i],
            SlotRef::Offhand => inv.offhand,
            SlotRef::Craft(i) => inv.craft[i],
            SlotRef::Result | SlotRef::Show => self.result,
            SlotRef::Box(i) => self.bag.get(i).copied().flatten(),
            SlotRef::Bin => None,
            SlotRef::Grid(k) => {
                let row = (self.scroll * self.rows() as f32 + 0.5) as usize;
                self.grid.get(k + row * 9).copied()
            }
        }
    }

    fn set(&mut self, inv: &mut Inventory, r: SlotRef, s: Slot) {
        let s = s.filter(|s| s.count > 0);
        match r {
            SlotRef::Inv(i) => inv.items[i] = s,
            SlotRef::Armor(i) => inv.armor[i] = s,
            SlotRef::Curio(i) => {
                let old = std::mem::replace(&mut inv.curios.slots[i], s);
                if let Some(s) = s.filter(|s| old.is_none_or(|o| !o.same(s))) {
                    self.actions.push(Action::Sound(if s.name() == "elytra" { "item.armor.equip_elytra" } else { "item.armor.equip_generic" }));
                }
            }
            SlotRef::Offhand => inv.offhand = s,
            SlotRef::Craft(i) => inv.craft[i] = s,
            SlotRef::Box(i) => {
                if let Some(b) = self.bag.get_mut(i) {
                    *b = s;
                }
            }
            _ => {}
        }
    }

    /// RackKeyHandler.mousePressed / AbstractContainerScreenHotMergeMixin：按着 Caps Lock、手上拿着东西、
    /// 这格（背包、箱子、木桶）里是能并上去的同一种（都热或都凉）、还没满。
    fn hot_target(&self, inv: &Inventory, r: SlotRef) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        if !crate::kgrack::CAPS.load(Relaxed) {
            return false;
        }
        let place = match (r, self.menu) {
            (SlotRef::Inv(k), None) => k < 36,
            (SlotRef::Inv(k) | SlotRef::Box(k), Some(Menu::Chest(..))) => !self.shulker() && cabinet(self.block).is_none() && (matches!(r, SlotRef::Box(_)) || k < 36),
            _ => false,
        };
        let (Some(c), Some(s)) = (inv.carried, self.get(inv, r)) else { return false };
        place && s.count < max_stack(s.id) && sim::food::kg::hot_same(&crate::gui::PACKS.read().unwrap(), crate::gui::NOW.load(Relaxed), &s, &c)
    }

    /// 合并热食（FoodState.mergeHot）。
    pub fn hot_merge(&mut self, inv: &mut Inventory, lv: &mut Level, r: SlotRef) {
        let Some(mut s) = self.get(inv, r) else { return };
        if sim::food::kg::merge_hot(lv, &mut s, &mut inv.carried) > 0 {
            self.set(inv, r, Some(s));
        }
    }

    /// 便当袋右键：手上是袋子就从格子装进去 / 往空格子倒出一组；格子里是袋子就装手上的 / 拿出一组到手上。
    /// ToolboxItem.overrideOtherStackedOnMe：手上的东西按类塞进工具箱，塞进去了返回 true。
    pub fn toolbox_add(&mut self, inv: &mut Inventory, lv: &mut Level, r: SlotRef) -> bool {
        let (Some(b), Some(c)) = (self.get(inv, r), inv.carried) else { return false };
        let mut items = sim::tech::toolbox::contents(&lv.packs, &b);
        let n = sim::tech::toolbox::add_item(&mut items, &c);
        if n == 0 {
            return false;
        }
        inv.carried = c.with(c.count - n);
        self.set(inv, r, Some(Stack { tag: lv.pack(items), ..b }));
        true
    }

    pub fn lunch(&mut self, inv: &mut Inventory, lv: &mut Level, r: SlotRef) {
        use sim::food::kc::{lunch_add, lunch_items, lunch_take};
        let is_bag = |s: Slot| s.is_some_and(|s| s.name() == "transmutation_lunch_bag");
        let cur = self.get(inv, r);
        if let Some(b) = inv.carried.filter(|_| is_bag(inv.carried)) {
            let mut items = lunch_items(&lv.packs, b.tag);
            match cur {
                None => {
                    let Some(t) = lunch_take(&mut items) else { return };
                    let n = if self.may_place(r, t.id) { t.count.min(self.max_for(r, t.id)) } else { 0 };
                    if n == 0 {
                        lunch_add(&mut items, t);
                        return;
                    }
                    self.set(inv, r, t.with(n));
                    if t.count > n {
                        sim::item::insert(&mut items, Stack { count: t.count - n, ..t });
                    }
                    self.actions.push(Action::Sound("item.bundle.remove_one"));
                }
                Some(s) => {
                    let n = lunch_add(&mut items, s);
                    if n == 0 {
                        return;
                    }
                    self.set(inv, r, s.with(s.count - n));
                    self.actions.push(Action::Sound("item.bundle.insert"));
                }
            }
            inv.carried = Some(Stack { tag: lv.pack(items), ..b });
        } else if let Some(b) = cur.filter(|_| is_bag(cur)) {
            let mut items = lunch_items(&lv.packs, b.tag);
            match inv.carried {
                None => {
                    let Some(t) = lunch_take(&mut items) else { return };
                    inv.carried = Some(t);
                    self.actions.push(Action::Sound("item.bundle.remove_one"));
                }
                Some(c) => {
                    let n = lunch_add(&mut items, c);
                    if n == 0 {
                        return;
                    }
                    inv.carried = c.with(c.count - n);
                    self.actions.push(Action::Sound("item.bundle.insert"));
                }
            }
            self.set(inv, r, Some(Stack { tag: lv.pack(items), ..b }));
        }
    }

    /// 只能看不能拿的格子（厨锅里盛好的饭：CookingPotMealSlot.mayPickup）。
    fn locked(&self, r: SlotRef) -> bool {
        matches!((r, self.held), (SlotRef::Inv(k), Some(h)) if k == h) || r == SlotRef::Box(6) && self.panel.as_ref().is_some_and(|p| p.kind == sim::level::Kind::FdPot) || self.ghost(r)
    }

    /// 幽灵格（IESlot.ItemHandlerGhost，装配机的配方格）：只记样子，拿不走。
    fn ghost(&self, r: SlotRef) -> bool {
        matches!(r, SlotRef::Box(k) if matches!(self.menu, Some(Menu::Device(_))) && self.panel.as_ref().is_some_and(|p| p.ghost(k)))
    }

    /// 能不能往这一格放：盔甲格放 WarBorn 护甲，胸口还能放鞘翅、背包；结果格、网格、摧毁格不能直接放；方块的格子各有规矩。
    /// 这一格最多放几个（Slot.getMaxStackSize）。
    fn max_for(&self, r: SlotRef, id: BlockId) -> u8 {
        match r {
            SlotRef::Armor(_) | SlotRef::Curio(_) => 1,
            SlotRef::Box(k) if matches!(self.menu, Some(Menu::Device(_))) => {
                self.panel.as_ref().and_then(|p| p.slot_max(k)).map_or(max_stack(id), |m| m.min(max_stack(id)))
            }
            _ => max_stack(id),
        }
    }

    fn may_place(&self, r: SlotRef, id: BlockId) -> bool {
        match r {
            SlotRef::Inv(_) | SlotRef::Offhand | SlotRef::Craft(_) => true,
            SlotRef::Armor(2) if Some(id) == reg().item("elytra") || sim::backpack::is_backpack(id) => true,
            SlotRef::Armor(k) => crate::warborn::fits_armor(k, id),
            SlotRef::Curio(k) => curio::fits(k, id),
            SlotRef::Box(k) => match self.menu {
                Some(Menu::Furnace(_)) => k == 0 || k == 1 && (rules().fuel(id) > 0 || Some(id) == reg().item("bucket")),
                Some(Menu::Crafter(_)) => self.data[0] >> k & 1 == 0,
                Some(Menu::Device(_)) => self.panel.as_ref().is_some_and(|p| p.may_place(k, id)),
                Some(Menu::Cage(_)) => k == 0 && sim::farm::SEEDS.contains(&sim::item::name(id)),
                _ => !(self.shulker() && sim::item::name(id).ends_with("shulker_box")),
            },
            _ => false,
        }
    }

    fn hovered(&self, mx: f32, my: f32) -> Option<usize> {
        if self.hidden() {
            return None;
        }
        let (x, y) = (mx - self.left, my - self.top);
        if self.panel.as_ref().is_some_and(|p| p.blocks(x, y)) {
            return None;
        }
        self.slots.iter().position(|&(_, sx, sy)| sx > -1000.0 && x >= sx - 1.0 && x < sx + 17.0 && y >= sy - 1.0 && y < sy + 17.0)
    }

    fn outside(&self, mx: f32, my: f32) -> bool {
        let (x, y) = (mx - self.left, my - self.top);
        let out = x < 0.0 || y < 0.0 || x >= self.w || y >= self.h;
        if self.panel.as_ref().is_some_and(|p| p.covers(x, y)) {
            return false;
        }
        if self.curios() && (curio::left()..0.0).contains(&x) && (0.0..14.0 + 18.0 * curio::ROWS as f32).contains(&y) {
            return false;
        }
        out && !self.book.as_ref().is_some_and(|b| b.covers(self.gui, (mx, my))) && !(self.creative && self.tab_at(mx, my) == Some(self.tab))
    }

    fn tab_at(&self, mx: f32, my: f32) -> Option<Tab> {
        if !self.creative {
            return None;
        }
        let (x, y) = (mx - self.left, my - self.top);
        Tab::on(self.page).into_iter().find(|t| {
            let tx = t.tab_x();
            let (y0, y1) = if t.top() { (-32.0, 0.0) } else { (136.0, 168.0) };
            x >= tx && x <= tx + 26.0 && y >= y0 && y <= y1
        })
    }

    // ---------------- 一种摆法能合出好几样时挑一样（Polymorph 的 AbstractRecipesWidget） ----------------

    /// 结果格上面的小按钮。
    fn choose_button(&self) -> Option<[f32; 4]> {
        if self.outs.len() < 2 || self.creative || self.hidden() || !matches!(self.menu, None | Some(Menu::Craft(_))) {
            return None;
        }
        let &(_, x, y) = self.slots.iter().find(|s| s.0 == SlotRef::Result)?;
        Some([self.left + x, self.top + y - 22.0, 16.0, 16.0])
    }

    /// 展开后的第 k 个。
    fn choice(&self, k: usize) -> [f32; 4] {
        let [x, y, ..] = self.choose_button().unwrap_or_default();
        let n = self.outs.len();
        let off = -25.0 * (n / 2) as f32 + if n % 2 == 0 { 13.0 } else { 0.0 };
        [x - 4.0 + off + 25.0 * k as f32, y - 26.0, 25.0, 25.0]
    }

    // ---------------- 鼠标手势（Mouse Tweaks 的 Main） ----------------

    /// 能不能碰这一格：创造模式的物品网格、摧毁格不算。
    fn tweakable(&self, i: usize) -> bool {
        !self.ghost(self.slots[i].0) && !matches!(self.slots[i].0, SlotRef::Grid(_) | SlotRef::Bin | SlotRef::Show) && !(self.creative && self.tab != Tab::Inventory) && !(matches!(self.slots[i].0, SlotRef::Result) && self.panel.is_some())
    }

    fn mine(&self, i: usize) -> bool {
        !matches!(self.slots[i].0, SlotRef::Craft(_) | SlotRef::Result | SlotRef::Box(_))
    }

    /// 右键拖：划过一格放一个。
    fn tweak_put(&mut self, inv: &mut Inventory, i: Option<usize>) {
        let (Some(i), Some(c)) = (i, inv.carried) else { return };
        let r = self.slots[i].0;
        if !self.tweakable(i) || r == SlotRef::Result || !self.may_place(r, c.id) {
            return;
        }
        if self.get_raw(inv, r).is_none_or(|s| s.same(&c) && s.count < self.max_for(r, c.id)) {
            self.pickup(inv, Some(i), 1);
        }
    }

    fn tweak_drag(&mut self, inv: &mut Inventory, mx: f32, my: f32, shift: bool) {
        let Some((button, old, left)) = self.tweak else { return };
        let i = self.hovered(mx, my);
        if i == old {
            return;
        }
        self.tweak = Some((button, i, true));
        if button == 1 {
            if !left {
                // 第一次离开起点：原版那种“松手才平分”换成边划边放
                self.quick = None;
                self.skip_release = true;
                self.tweak_put(inv, old);
            }
            self.tweak_put(inv, i);
            return;
        }
        let Some(i) = i.filter(|&i| self.tweakable(i)) else { return };
        let r = self.slots[i].0;
        let Some(s) = self.get(inv, r) else { return };
        match inv.carried {
            None if shift => self.quick_move(inv, i),
            None => {}
            Some(c) if !c.same(&s) => {}
            Some(_) if shift => self.quick_move(inv, i),
            Some(c) => {
                if c.count as u32 + s.count as u32 <= c.max() as u32 {
                    self.pickup(inv, Some(i), 0);
                    if r != SlotRef::Result {
                        self.pickup(inv, Some(i), 0);
                    }
                }
            }
        }
    }

    /// 滚轮：往下把指着的那格推到另一边，往上拉过来，一格滚轮一个。返回 true = 用掉了。
    fn tweak_wheel(&mut self, inv: &mut Inventory, mx: f32, my: f32, dy: f32) -> bool {
        let Some(i) = self.hovered(mx, my).filter(|&i| self.tweakable(i)) else { return false };
        // 工位、切石机的列表也用滚轮，但那在格子外面
        if self.rolled != 0.0 && self.rolled.signum() != dy.signum() {
            self.rolled = 0.0;
        }
        self.rolled += dy;
        let n = self.rolled.trunc();
        self.rolled -= n;
        for _ in 0..n.abs() as u32 {
            let r = self.slots[i].0;
            let Some(s) = self.get(inv, r) else { break };
            if r == SlotRef::Result {
                self.wheel_result(inv, i, s, n < 0.0);
            } else if n < 0.0 {
                // 推出去：先凑没满的，再找空格
                let Some(to) = self.push_to(inv, i, s, 1).and_then(|v| v.first().map(|t| t.0)) else { break };
                self.give(inv, to, s, 1);
                self.set(inv, r, s.with(s.count - 1));
            } else {
                if s.count >= self.max_for(r, s.id) {
                    break;
                }
                // 拉过来：从后往前找
                let from = (0..self.slots.len()).rev().find(|&k| k != i && self.tweakable(k) && self.mine(k) != self.mine(i) && self.get(inv, self.slots[k].0).is_some_and(|o| o.same(&s)));
                let Some(k) = from else { break };
                let kr = self.slots[k].0;
                let Some(o) = self.get(inv, kr) else { break };
                if kr == SlotRef::Result {
                    if s.count + o.count > self.max_for(r, s.id) {
                        break;
                    }
                    self.take_result(inv);
                    self.set(inv, r, s.with(s.count + o.count));
                } else {
                    self.set(inv, kr, o.with(o.count - 1));
                    self.set(inv, r, s.with(s.count + 1));
                }
            }
            self.calc(inv);
        }
        true
    }

    /// 在结果格上滚：往下做一份放进背包；手上拿着同样的就叠到手上。
    fn wheel_result(&mut self, inv: &mut Inventory, i: usize, s: Stack, push: bool) {
        if inv.carried.is_some() {
            self.pickup(inv, Some(i), 0);
        } else if push && let Some(to) = self.push_to(inv, i, s, s.count) {
            self.take_result(inv);
            for (k, n) in to {
                self.give(inv, k, s, n);
            }
        }
    }

    /// n 个东西能分到另一边的哪几格、各几个；放不下 = None。
    fn push_to(&self, inv: &Inventory, i: usize, s: Stack, n: u8) -> Option<Vec<(usize, u8)>> {
        let mut left = n;
        let mut out = Vec::new();
        for empty in [false, true] {
            for k in 0..self.slots.len() {
                let r = self.slots[k].0;
                if left == 0 {
                    break;
                }
                if self.mine(k) == self.mine(i) || !self.tweakable(k) || r == SlotRef::Result || !self.may_place(r, s.id) {
                    continue;
                }
                let have = match self.get_raw(inv, r) {
                    None if empty => 0,
                    Some(o) if !empty && o.same(&s) => o.count,
                    _ => continue,
                };
                let m = self.max_for(r, s.id).saturating_sub(have).min(left);
                if m > 0 {
                    out.push((k, m));
                    left -= m;
                }
            }
        }
        (left == 0).then_some(out)
    }

    fn give(&mut self, inv: &mut Inventory, k: usize, s: Stack, n: u8) {
        let r = self.slots[k].0;
        let have = self.get_raw(inv, r).map_or(0, |o| o.count);
        self.set(inv, r, s.with(have + n));
    }

    // ---------------- 点击逻辑（AbstractContainerMenu.doClick） ----------------

    fn pickup(&mut self, inv: &mut Inventory, slot: Option<usize>, button: u8) {
        let Some(i) = slot else {
            // 点窗外：左键丢整组，右键丢 1 个
            if let Some(c) = inv.carried {
                if button == 0 {
                    self.actions.push(Action::Throw(c));
                    inv.carried = None;
                } else {
                    self.actions.push(Action::Throw(Stack { count: 1, ..c }));
                    inv.carried = c.with(c.count - 1);
                }
            }
            return;
        };
        let r = self.slots[i].0;
        if self.locked(r) {
            return;
        }
        if let (SlotRef::Result, Some(p)) = (r, &self.panel) {
            self.actions.push(Action::Home(Do::Make(p.pos, false)));
            return;
        }
        if r == SlotRef::Result {
            // 结果只能整份拿，叠到手上同样的东西上
            if let Some(o) = self.result {
                let have = inv.carried.map_or(0, |c| c.count);
                if inv.carried.is_none_or(|c| c.same(&o) && have + o.count <= o.max()) {
                    self.take_result(inv);
                    inv.carried = o.with(have + o.count);
                }
            }
            return;
        }
        if let (Some(Menu::Crafter(_)), SlotRef::Box(k)) = (self.menu, r)
            && self.bag[k].is_none()
            && (inv.carried.is_none() || self.data[0] >> k & 1 != 0)
        {
            // 合成器：点空格子 = 停用 / 启用
            self.data[0] ^= 1 << k;
            self.actions.push(Action::Sound("ui.button.click"));
            return;
        }
        let cur = self.get(inv, r);
        if button == 0 && self.hot_target(inv, r) {
            self.actions.push(Action::HotMerge(r));
            return;
        }
        if button == 1 && cur.is_some_and(|s| s.name() == "toolbox") && inv.carried.is_some() && !matches!(r, SlotRef::Grid(_) | SlotRef::Show | SlotRef::Bin) {
            self.actions.push(Action::Toolbox(r));
            return;
        }
        let bag = |s: Slot| s.is_some_and(|s| s.count == 1 && s.name() == "transmutation_lunch_bag");
        if button == 1 && (bag(inv.carried) || bag(cur)) && !matches!(r, SlotRef::Grid(_) | SlotRef::Show | SlotRef::Bin) {
            self.actions.push(Action::Lunch(r));
            return;
        }
        let max = |id| self.max_for(r, id);
        match (cur, inv.carried) {
            (None, Some(c)) => {
                if self.may_place(r, c.id) {
                    let n = if button == 0 { c.count } else { 1 }.min(max(c.id));
                    self.set(inv, r, c.with(n));
                    inv.carried = c.with(c.count - n);
                }
            }
            (Some(s), None) => {
                let n = if button == 0 { s.count } else { s.count.div_ceil(2) };
                inv.carried = s.with(n);
                self.set(inv, r, s.with(s.count - n));
            }
            (Some(s), Some(c)) => {
                if self.may_place(r, c.id) {
                    if s.same(&c) {
                        let room = max(s.id).saturating_sub(s.count);
                        let n = if button == 0 { c.count.min(room) } else { 1u8.min(room) };
                        self.set(inv, r, s.with(s.count + n));
                        inv.carried = c.with(c.count - n);
                    } else if c.count <= max(c.id) {
                        self.set(inv, r, Some(c));
                        inv.carried = Some(s);
                    }
                } else if s.same(&c) {
                    let n = s.count.min(max_stack(c.id) - c.count);
                    inv.carried = c.with(c.count + n);
                    self.set(inv, r, s.with(s.count - n));
                }
            }
            (None, None) => {}
        }
    }

    /// InventoryMenu.quickMoveStack 的目标范围（菜单槽号，左闭右开，是否倒序）。
    fn quick_ranges(&self, i: usize, id: BlockId) -> Vec<(usize, usize, bool)> {
        if self.menu.is_none() {
            let own = Self::own_ranges(i);
            // 护甲先穿到空着的那个盔甲格（InventoryMenu.quickMoveStack：第 8 − 格子号），能戴的再往饰品栏放（CuriosMenu.quickMoveStack）
            let mut v: Vec<_> = crate::warborn::piece(id).filter(|_| !self.creative && (9..46).contains(&i)).map(|p| (8 - p.slot, 9 - p.slot, false)).into_iter().collect();
            if self.worn && !self.creative && (9..45).contains(&i) && self.slots.len() > 46 {
                v.push((46, self.slots.len(), false));
            }
            v.push(own);
            return v;
        }
        let all = self.slots.len();
        let n = all - 36;
        if i < n {
            let front = matches!(self.slots[i].0, SlotRef::Craft(_)) || matches!(self.menu, Some(Menu::Furnace(_))) && i < 2;
            return vec![(n, all, !front)];
        }
        let shuffle = if i < n + 27 { (n + 27, all, false) } else { (n, n + 27, false) };
        if let Some(p) = &self.panel {
            return p.goes(id).map(|(a, b)| (a, b, false)).into_iter().chain([shuffle]).collect();
        }
        match self.menu {
            Some(Menu::Furnace(_)) => {
                if rules().smelt_in(self.block, id).is_some() {
                    vec![(0, 1, false)]
                } else if rules().fuel(id) > 0 {
                    vec![(1, 2, false)]
                } else {
                    vec![shuffle]
                }
            }
            Some(Menu::Cage(_)) => if sim::farm::SEEDS.contains(&sim::item::name(id)) { vec![(0, 1, false), shuffle] } else { vec![shuffle] },
            Some(Menu::Cutter(_)) if rules().cut(id).is_empty() => vec![shuffle],
            Some(Menu::Craft(_) | Menu::Cutter(_) | Menu::Anvil(_)) => vec![(0, n, false), shuffle],
            _ => vec![(0, n, false)],
        }
    }

    fn own_ranges(i: usize) -> (usize, usize, bool) {
        match i {
            0 => (9, 45, true),
            1..=8 => (9, 45, false),
            9..=35 => (36, 45, false),
            36..=44 => (9, 36, false),
            _ => (9, 45, false),
        }
    }

    /// moveItemStackTo：先补满同种的，再放进第一个空格。返回剩下的。
    fn move_to(&mut self, inv: &mut Inventory, mut s: Stack, start: usize, end: usize, rev: bool) -> Stack {
        let order: Vec<usize> = if rev { (start..end).rev().collect() } else { (start..end).collect() };
        for &k in &order {
            if s.count == 0 {
                break;
            }
            let r = self.slots[k].0;
            if let Some(d) = self.get_raw(inv, r)
                && d.same(&s)
                && d.count < self.max_for(r, d.id)
                && self.may_place(r, s.id)
            {
                let n = (self.max_for(r, d.id) - d.count).min(s.count);
                self.set(inv, r, d.with(d.count + n));
                s.count -= n;
            }
        }
        if s.count > 0 {
            for &k in &order {
                let r = self.slots[k].0;
                if self.get_raw(inv, r).is_none() && self.may_place(r, s.id) {
                    let n = s.count.min(self.max_for(r, s.id));
                    self.set(inv, r, s.with(n));
                    s.count -= n;
                    break;
                }
            }
        }
        s
    }

    fn get_raw(&self, inv: &Inventory, r: SlotRef) -> Slot {
        match r {
            SlotRef::Inv(i) => inv.items[i],
            SlotRef::Armor(i) => inv.armor[i],
            SlotRef::Curio(i) => inv.curios.slots[i],
            SlotRef::Offhand => inv.offhand,
            SlotRef::Craft(i) => inv.craft[i],
            SlotRef::Box(i) => self.bag.get(i).copied().flatten(),
            _ => None,
        }
    }

    fn quick_move(&mut self, inv: &mut Inventory, i: usize) {
        let r = self.slots[i].0;
        if self.creative && self.tab != Tab::Inventory {
            // 创造物品页：Shift 点快捷栏 = 清空该格
            if let SlotRef::Inv(_) = r {
                self.set(inv, r, None);
            }
            return;
        }
        if self.locked(r) {
            return;
        }
        if let (SlotRef::Result, Some(p)) = (r, &self.panel) {
            self.actions.push(Action::Home(Do::Make(p.pos, true)));
            return;
        }
        if r == SlotRef::Result {
            // 一直做到材料用完或放不下
            let first = self.result;
            while let Some(o) = self.result.filter(|o| first.is_some_and(|f| f.same(o))) {
                let (a, b, rev) = self.quick_ranges(i, o.id)[0];
                let left = self.move_to(inv, o, a, b, rev);
                if left.count == o.count {
                    return;
                }
                self.take_result(inv);
                if left.count > 0 {
                    self.actions.push(Action::Throw(left));
                }
            }
            return;
        }
        for _ in 0..64 {
            let Some(s) = self.get_raw(inv, r) else { return };
            let mut left = s;
            for (a, b, rev) in self.quick_ranges(i, s.id) {
                left = self.move_to(inv, s, a, b, rev);
                if left.count < s.count {
                    break;
                }
            }
            if left.count == s.count {
                return;
            }
            self.set(inv, r, Some(left));
            if left.count == 0 {
                return;
            }
        }
    }

    /// SWAP：数字键 1–9（key 0..8）/ F（40）对悬停的槽。
    fn swap(&mut self, inv: &mut Inventory, i: usize, key: usize) {
        let r = self.slots[i].0;
        if self.held == Some(key) || matches!((r, self.held), (SlotRef::Inv(k), Some(h)) if k == h) {
            return;
        }
        if r == SlotRef::Result {
            let free = if key == 40 { inv.offhand.is_none() } else { inv.items[key].is_none() };
            if free && let Some(o) = self.take_result(inv) {
                *(if key == 40 { &mut inv.offhand } else { &mut inv.items[key] }) = Some(o);
            }
            return;
        }
        let src = if key == 40 { inv.offhand } else { inv.items[key] };
        let tgt = self.get_raw(inv, r);
        let set_src = |inv: &mut Inventory, s: Slot| {
            if key == 40 {
                inv.offhand = s
            } else {
                inv.items[key] = s
            }
        };
        match (src, tgt) {
            (None, Some(t)) => {
                set_src(inv, Some(t));
                self.set(inv, r, None);
            }
            (Some(s), None) => {
                if self.may_place(r, s.id) {
                    let n = s.count.min(self.max_for(r, s.id));
                    self.set(inv, r, s.with(n));
                    set_src(inv, s.with(s.count - n));
                }
            }
            (Some(s), Some(t)) => {
                if self.may_place(r, s.id) {
                    self.set(inv, r, Some(s));
                    set_src(inv, Some(t));
                }
            }
            (None, None) => {}
        }
    }

    fn throw(&mut self, inv: &mut Inventory, i: usize, all: bool) {
        if inv.carried.is_some() {
            return;
        }
        let r = self.slots[i].0;
        let Some(s) = self.get(inv, r) else { return };
        if let SlotRef::Grid(_) = r {
            self.actions.push(Action::Throw(Stack { count: if all { max_stack(s.id) } else { 1 }, ..s }));
            return;
        }
        if r == SlotRef::Show {
            return;
        }
        if r == SlotRef::Result {
            if let Some(o) = self.take_result(inv) {
                self.actions.push(Action::Throw(o));
            }
            return;
        }
        let n = if all { s.count } else { 1 };
        self.actions.push(Action::Throw(Stack { count: n, ..s }));
        self.set(inv, r, s.with(s.count - n));
    }

    fn pickup_all(&mut self, inv: &mut Inventory, i: usize, button: u8) {
        let Some(c) = inv.carried else { return };
        let r = self.slots[i].0;
        if self.get_raw(inv, r).is_some() && !matches!(r, SlotRef::Result) {
            return;
        }
        let order: Vec<usize> = if button == 0 { (0..self.slots.len()).collect() } else { (0..self.slots.len()).rev().collect() };
        let full = max_stack(c.id);
        let mut have = c.count;
        for pass in 0..2 {
            for &k in &order {
                if have >= full {
                    break;
                }
                let rr = self.slots[k].0;
                if matches!(rr, SlotRef::Result | SlotRef::Show | SlotRef::Grid(_) | SlotRef::Bin) || self.ghost(rr) {
                    continue;
                }
                if let Some(s) = self.get_raw(inv, rr)
                    && s.same(&c)
                    && (pass == 1 || s.count < full)
                {
                    let n = s.count.min(full - have);
                    have += n;
                    self.set(inv, rr, s.with(s.count - n));
                }
            }
        }
        inv.carried = c.with(have);
    }

    /// 创造模式网格、摧毁格、生存页 Q 的特殊点击（CreativeModeInventoryScreen.slotClicked）。返回 true = 已处理。
    fn creative_click(&mut self, inv: &mut Inventory, slot: Option<usize>, button: u8, shift: bool, clone: bool) -> bool {
        if !self.creative {
            return false;
        }
        let Some(i) = slot else {
            if self.tab != Tab::Inventory || inv.carried.is_some() {
                self.pickup(inv, None, button);
            }
            return true;
        };
        let r = self.slots[i].0;
        match r {
            SlotRef::Bin => {
                if shift {
                    *inv = Inventory { selected: inv.selected, ..Default::default() };
                } else {
                    inv.carried = None;
                }
                true
            }
            SlotRef::Grid(_) => {
                let s = self.get(inv, r);
                if clone {
                    if inv.carried.is_none()
                        && let Some(s) = s
                    {
                        inv.carried = s.with(max_stack(s.id));
                    }
                    return true;
                }
                match (inv.carried, s) {
                    (Some(c), Some(s)) if c.same(&s) => {
                        if button == 0 {
                            inv.carried = c.with(if shift { max_stack(c.id) } else { (c.count + 1).min(max_stack(c.id)) });
                        } else {
                            inv.carried = c.with(c.count - 1);
                        }
                    }
                    (None, Some(s)) => inv.carried = s.with(if shift { max_stack(s.id) } else { s.count }),
                    (Some(c), _) => {
                        if button == 0 {
                            inv.carried = None;
                        } else {
                            inv.carried = c.with(c.count - 1);
                        }
                    }
                    (None, None) => {}
                }
                true
            }
            _ => false,
        }
    }

    fn clone_slot(&mut self, inv: &mut Inventory, i: usize) {
        if !self.creative || inv.carried.is_some() {
            return;
        }
        if let Some(s) = self.get(inv, self.slots[i].0) {
            inv.carried = s.with(max_stack(s.id));
        }
    }

    // ---------------- 鼠标 / 键盘（AbstractContainerScreen） ----------------

    /// button：0 左 1 右 2 中。
    pub fn mouse_down(&mut self, gui: &mut Gui, inv: &mut Inventory, mx: f32, my: f32, button: u8, shift: bool, creative: bool) {
        if let Some(b) = &mut self.book {
            let reply = b.click(gui, (mx, my), button, shift);
            let mut used = !matches!(reply, Reply::Ignored);
            if matches!(reply, Reply::Clicked | Reply::Place(..)) {
                self.actions.push(Action::Click);
            }
            if let Reply::Place(r, max) = reply {
                self.place_recipe(inv, &rules().book[r], max, creative);
                self.escape();
            } else if !used && button == 0 && !self.hidden() {
                let [x, y, w, h] = self.book_button();
                if mx >= x && my >= y && mx < x + w && my < y + h {
                    let b = self.book.as_mut().unwrap();
                    b.set_open(!b.open);
                    self.layout(self.gui);
                    self.actions.push(Action::Click);
                    used = true;
                }
            }
            if used || self.hidden() {
                (self.skip_release, self.double, self.last_click) = (true, false, None);
                return;
            }
        }
        let on = |[x, y, w, h]: [f32; 4]| mx >= x && my >= y && mx < x + w && my < y + h;
        if self.choosing || button == 0 && self.choose_button().is_some_and(on) {
            // 点了哪个就换成哪个，点别处收起来
            if self.choosing
                && let Some(k) = (0..self.outs.len()).find(|&k| on(self.choice(k)))
            {
                self.chosen = Some(self.outs[k]);
                self.calc(inv);
            }
            self.choosing ^= true;
            self.actions.push(Action::Click);
            (self.skip_release, self.double, self.last_click) = (true, false, None);
            return;
        }
        if button == 0 && self.curio_button().is_some_and(on) {
            self.wear(!self.worn);
            self.actions.push(Action::Click);
            (self.skip_release, self.double, self.last_click) = (true, false, None);
            return;
        }
        if button == 0 && self.curios()
            && let Some(k) = (0..curio::COUNT).find(|&k| on(self.eye(k)))
        {
            inv.curios.hidden[k] ^= true;
            self.actions.push(Action::Click);
            (self.skip_release, self.double, self.last_click) = (true, false, None);
            return;
        }
        if let Some([x, y, w, h]) = self.typing().filter(|_| matches!(self.menu, Some(Menu::Anvil(_))))
            && mx >= x && my >= y && mx < x + w && my < y + h
        {
            self.name.click(gui, mx - x - 4.0, shift);
            self.skip_release = true;
            return;
        }
        if let Some(p) = self.panel.as_mut().filter(|p| button == 0 || button == 1 && p.right_clicks()) {
            p.carrying = inv.carried.is_some();
            let mut todo = Vec::new();
            let hit = p.click(gui, mx - self.left, my - self.top, shift, button == 1, &mut todo);
            if hit {
                self.actions.push(Action::Click);
            }
            // 没点到控件也可能有要发的（电路台的名字）
            self.actions.extend(todo.into_iter().map(Action::Home));
            if hit {
                (self.skip_release, self.double, self.last_click) = (true, false, None);
                return;
            }
        }
        if self.creative {
            if let Some(t) = self.tab_at(mx, my) {
                self.pressed_tab = Some(t);
                return;
            }
            // 翻页（NeoForge：两个 20×20 的按钮在界面上方 50 处）
            if Tab::pages() > 1 && button == 0 && (self.top - 50.0..self.top - 30.0).contains(&my) {
                let step = if (self.left..self.left + 20.0).contains(&mx) {
                    -1
                } else if (self.left + 175.0..self.left + 195.0).contains(&mx) {
                    1
                } else {
                    0
                };
                if step != 0 {
                    self.page = (self.page as i32 + step).clamp(0, Tab::pages() as i32 - 1) as usize;
                    self.actions.push(Action::Click);
                    return;
                }
            }
            // 滚动条
            let (x, y) = (mx - self.left, my - self.top);
            if self.tab != Tab::Inventory && x >= 175.0 && x < 189.0 && y >= 18.0 && y < 130.0 {
                self.scrolling = self.rows() > 0;
                self.drag_scroll(my);
                return;
            }
        }
        if let (Some(Menu::Cutter(_)), Some(s)) = (self.menu, inv.craft[0]) {
            let (x, y) = (mx - self.left, my - self.top);
            if (52.0..116.0).contains(&x) && (14.0..68.0).contains(&y) {
                let k = self.cut_first(s.id) + ((y - 14.0) / 18.0) as usize * 4 + ((x - 52.0) / 16.0) as usize;
                if k < rules().cut(s.id).len() {
                    self.pick = Some(k);
                    self.actions.push(Action::Sound("ui.stonecutter.select_recipe"));
                }
                return;
            }
            if (119.0..131.0).contains(&x) && (9.0..63.0).contains(&y) {
                self.scrolling = self.cut_rows(s.id) > 0;
                return;
            }
        }
        let slot = self.hovered(mx, my);
        let out = self.outside(mx, my);
        if slot.is_none() && !out {
            return;
        }
        // 工程师工作台的蓝图产物格（IESlot.BlueprintOutput）：拿走一份才扣料，交给 sim
        if let Some(i) = slot
            && let SlotRef::Box(k) = self.slots[i].0
            && let Some(p) = self.panel.as_ref().filter(|_| button < 2)
            && let Some(n) = p.bp_out(k)
        {
            self.actions.push(Action::Home(Do::IeBlueprint(p.pos, n, shift)));
            (self.skip_release, self.double, self.last_click) = (true, false, None);
            return;
        }
        // IEContainerMenu.clicked 的幽灵格：左键记手上那么多（右键 1 个），同样的往上加，空手点 / 中键 = 清掉；不超过格子上限
        if let Some(i) = slot
            && self.ghost(self.slots[i].0)
        {
            let r = self.slots[i].0;
            let cur = self.get_raw(inv, r);
            let new = match (button, cur, inv.carried) {
                (2, _, _) => None,
                (0 | 1, Some(_), None) => None,
                (0 | 1, c, Some(h)) => {
                    let max = self.max_for(r, h.id).max(1);
                    let n = if button == 1 { 1 } else { h.count.min(max) };
                    match c {
                        _ if !self.may_place(r, h.id) => c,
                        Some(c) if c.id == h.id => c.with(c.count.saturating_add(n).min(max)),
                        _ => Some(Stack { count: n, ..h }),
                    }
                }
                _ => cur,
            };
            self.set(inv, r, new);
            (self.skip_release, self.double, self.last_click) = (true, false, None);
            return;
        }
        if let (Some(i), Some(b)) = (slot, &mut self.book)
            && matches!((self.slots[i].0, b.kind), (SlotRef::Craft(_) | SlotRef::Result, _) | (SlotRef::Box(_), 1..))
        {
            b.forget();
        }
        self.tweak = match button {
            0 if inv.carried.is_none() => Some((0, slot, false)),
            1 if inv.carried.is_some() => Some((1, slot, false)),
            _ => None,
        };
        let now = Instant::now();
        self.double = self.last_click.is_some_and(|(t, s, b)| now.duration_since(t).as_millis() < 250 && s == slot && b == button);
        self.last_click = Some((now, slot, button));
        if inv.carried.is_none() {
            let clone = button == 2 && self.creative;
            if self.creative_click(inv, if out { OUTSIDE } else { slot }, button, shift, clone) {
            } else if clone {
                if let Some(i) = slot {
                    self.clone_slot(inv, i);
                }
            } else if shift && slot.is_some() {
                self.quick_move(inv, slot.unwrap());
            } else if out {
                // THROW（手上空，服务端不处理）
            } else {
                self.pickup(inv, slot, button);
            }
            self.skip_release = true;
        } else {
            let kind = match button {
                0 => 0,
                1 => 1,
                _ if self.creative => 2,
                _ => 9,
            };
            if kind != 9 {
                self.quick = Some(Quick { button, kind, set: Vec::new() });
            }
        }
    }

    pub fn mouse_move(&mut self, inv: &mut Inventory, mx: f32, my: f32, shift: bool) {
        let top = self.top;
        if self.panel.as_mut().is_some_and(|p| p.slide(my - top)) {
            return;
        }
        let left = self.left;
        if let Some(p) = &mut self.panel {
            let mut todo = Vec::new();
            if p.drag_ie(mx - left, my - top, &mut todo) {
                self.actions.extend(todo.into_iter().map(Action::Home));
                return;
            }
        }
        if self.scrolling {
            self.drag_scroll(my);
            return;
        }
        self.tweak_drag(inv, mx, my, shift);
        let Some(q) = &self.quick else { return };
        let Some(i) = self.hovered(mx, my) else { return };
        let Some(c) = inv.carried else { return };
        let r = self.slots[i].0;
        if q.set.contains(&i) || !self.may_place(r, c.id) {
            return;
        }
        let cur = self.get_raw(inv, r);
        let ok = cur.is_none_or(|s| s.same(&c) && s.count <= self.max_for(r, c.id));
        if ok && (q.kind == 2 || c.count as usize > q.set.len()) {
            self.quick.as_mut().unwrap().set.push(i);
        }
    }

    pub fn mouse_up(&mut self, gui: &Gui, inv: &mut Inventory, mx: f32, my: f32, button: u8, shift: bool) {
        if self.panel.as_mut().is_some_and(|p| p.release()) {
            self.skip_release = false;
            return;
        }
        if self.scrolling {
            self.scrolling = false;
            return;
        }
        if let Some(t) = self.pressed_tab.take() {
            if self.tab_at(mx, my) == Some(t) && t != self.tab {
                self.tab = t;
                self.scroll = 0.0;
                self.layout((gui.size.0, gui.size.1));
            }
            return;
        }
        if self.tweak.is_some_and(|t| t.0 == button) {
            self.tweak = None;
        }
        let slot = self.hovered(mx, my);
        let out = self.outside(mx, my);
        if self.double && button == 0 && slot.is_some() && self.quick.as_ref().is_none_or(|q| q.set.len() <= 1) {
            self.double = false;
            self.quick = None;
            self.skip_release = false;
            let i = slot.unwrap();
            if !matches!(self.slots[i].0, SlotRef::Grid(_)) {
                self.pickup_all(inv, i, 0);
            }
            return;
        }
        if let Some(q) = &self.quick
            && q.button != button
        {
            self.quick = None;
            return;
        }
        if self.skip_release {
            self.skip_release = false;
            return;
        }
        if let Some(q) = self.quick.take()
            && !q.set.is_empty()
        {
            if q.set.len() == 1 {
                if q.kind <= 1 {
                    self.pickup(inv, Some(q.set[0]), q.kind);
                }
                return;
            }
            let Some(c) = inv.carried else { return };
            if (c.count as usize) < q.set.len() && q.kind != 2 {
                return;
            }
            let per = match q.kind {
                0 => c.count / q.set.len() as u8,
                1 => 1,
                _ => max_stack(c.id),
            };
            let mut left = c.count as i32;
            for &k in &q.set {
                let r = self.slots[k].0;
                let have = self.get_raw(inv, r).map_or(0, |s| s.count);
                let new = (per as u32 + have as u32).min(self.max_for(r, c.id) as u32) as u8;
                left -= new as i32 - have as i32;
                self.set(inv, r, c.with(new));
            }
            inv.carried = c.with(left.max(0) as u8);
            return;
        }
        if inv.carried.is_some() {
            let tgt = if out { OUTSIDE } else { slot };
            if tgt.is_none() && !out {
                return;
            }
            if button == 2 && self.creative {
                if let Some(i) = tgt {
                    self.clone_slot(inv, i);
                }
            } else if self.creative_click(inv, tgt, button, shift, false) {
            } else if shift && tgt.is_some() {
                self.quick_move(inv, tgt.unwrap());
            } else {
                self.pickup(inv, tgt, button);
            }
        }
    }

    fn drag_scroll(&mut self, my: f32) {
        let (y, h) = if self.menu.is_some() { (14.0, 54.0) } else { (18.0, 112.0) };
        self.scroll = ((my - self.top - y - 7.5) / (h - 15.0)).clamp(0.0, 1.0);
    }

    /// 切石机列表比 3 行多出几行、现在从第几个开始。
    fn cut_rows(&self, id: BlockId) -> usize {
        rules().cut(id).len().div_ceil(4).saturating_sub(3)
    }

    fn cut_first(&self, id: BlockId) -> usize {
        (self.scroll * self.cut_rows(id) as f32 + 0.5) as usize * 4
    }

    pub fn wheel(&mut self, inv: &mut Inventory, mx: f32, my: f32, dy: f32) {
        if self.tweak_wheel(inv, mx, my, dy) {
            return;
        }
        if let Some(p) = &mut self.panel {
            let mut todo = Vec::new();
            p.wheel(dy, &mut todo);
            self.actions.extend(todo.into_iter().map(Action::Home));
            return;
        }
        if let (Some(Menu::Cutter(_)), Some(id)) = (self.menu, self.pick_for) {
            let rows = self.cut_rows(id);
            if rows > 0 {
                self.scroll = (self.scroll - dy / rows as f32).clamp(0.0, 1.0);
            }
            return;
        }
        if !self.creative || self.tab == Tab::Inventory {
            return;
        }
        let rows = self.rows();
        if rows == 0 {
            return;
        }
        self.scroll = (self.scroll - dy / rows as f32).clamp(0.0, 1.0);
    }

    /// 数字键 / F / Q。返回 true = 用掉了这个键。
    pub fn key_slot(&mut self, inv: &mut Inventory, mx: f32, my: f32, key: SlotKey, ctrl: bool) -> bool {
        let Some(i) = self.hovered(mx, my) else { return false };
        if inv.carried.is_some() {
            return false;
        }
        let r = self.slots[i].0;
        match key {
            SlotKey::Hotbar(k) => {
                if let SlotRef::Grid(_) = r {
                    if let Some(s) = self.get(inv, r) {
                        inv.items[k] = s.with(max_stack(s.id));
                    }
                } else {
                    self.swap(inv, i, k);
                }
            }
            SlotKey::Offhand => self.swap(inv, i, 40),
            SlotKey::Drop => self.throw(inv, i, ctrl),
        }
        true
    }

    /// 关掉界面：手上的和合成格里的放回物品栏，放不下就丢出（placeItemBackInInventory）。
    /// 电路台寄存器按钮上打字。
    pub fn circuit_char(&mut self, g: &Gui, text: Option<&str>) -> bool {
        let Some(ch) = text.and_then(|t| t.chars().next()).filter(|c| !c.is_control()) else { return false };
        let mut todo = Vec::new();
        let hit = self.panel.as_mut().is_some_and(|p| p.circuit_char(g, ch, &mut todo));
        self.actions.extend(todo.into_iter().map(Action::Home));
        hit
    }

    /// 电路台名字框改了就发。
    pub fn circuit_flush(&mut self) {
        let mut todo = Vec::new();
        if let Some(p) = &mut self.panel {
            p.circuit_flush(&mut todo);
        }
        self.actions.extend(todo.into_iter().map(Action::Home));
    }

    pub fn close(&mut self, inv: &mut Inventory) {
        let mut back: Vec<Stack> = inv.carried.take().into_iter().collect();
        for k in 0..9 {
            if let Some(s) = inv.craft[k].take() {
                back.push(s);
            }
        }
        for s in back {
            let left = inv.add(s, false);
            if left > 0 {
                self.actions.push(Action::Throw(Stack { count: left, ..s }));
            }
        }
    }

    // ---------------- 画 ----------------

    pub fn draw(&mut self, gui: &mut Gui, cv: &mut Canvas, inv: &Inventory, jei: &mut Jei, preview: &mut dyn FnMut(&mut Gui, &mut Canvas, [f32; 4], f32, (f32, f32))) {
        let (gw, gh) = gui.size;
        let (mx, my) = gui.mouse;
        self.layout((gw, gh));
        self.refresh(gui);
        cv.gradient(0.0, 0.0, gw, gh, 0xC010_1010, 0xD010_1010);
        jei.layout(gui, self, inv);
        jei.draw(gui, cv);
        if jei.open() {
            jei.tooltip(gui, cv, inv);
            return;
        }
        let (l, t) = (self.left, self.top);
        if self.creative {
            // 没选中的页签在背景下面
            for tab in Tab::on(self.page) {
                if tab != self.tab {
                    self.draw_tab(gui, cv, tab, false);
                }
            }
            let bg = match self.tab {
                Tab::Search => "gui/container/creative_inventory/tab_item_search",
                Tab::Inventory => "gui/container/creative_inventory/tab_inventory",
                _ => "gui/container/creative_inventory/tab_items",
            };
            if let Some(r) = gui.tex(bg) {
                cv.blit_sub(r, l, t, 195.0, 136.0, 0.0, 0.0, 195.0, 136.0, 0xFFFF_FFFF);
            }
            if self.tab == Tab::Search {
                let s = format!("{}_", self.search);
                gui.text(cv, &s, l + 82.0, t + 6.0, 0xFFFF_FFFF, true);
            }
            if self.tab != Tab::Inventory {
                let name = if self.rows() > 0 { "container/creative_inventory/scroller" } else { "container/creative_inventory/scroller_disabled" };
                if let Some(r) = gui.sprite(name) {
                    let y = t + 18.0 + ((112.0 - 17.0) * self.scroll).floor();
                    cv.blit(r, l + 175.0, y, 12.0, 15.0);
                }
            }
            // 选中的页签不在这一页就不画（NeoForge 同）
            if self.tab.page().is_none_or(|p| p == self.page) {
                self.draw_tab(gui, cv, self.tab, true);
            }
            if Tab::pages() > 1 {
                gui.button(cv, "<", [l, t - 50.0, 20.0, 20.0]);
                gui.button(cv, ">", [l + 175.0, t - 50.0, 20.0, 20.0]);
                let s = format!("{} / {}", self.page + 1, Tab::pages());
                let w = gui.text_width(&s);
                gui.text(cv, &s, l + 97.0 - (w / 2.0).floor(), t - 44.0, 0xFFFF_FFFF, false);
            }
            if self.tab == Tab::Inventory {
                preview(gui, cv, [l + 73.0, t + 6.0, l + 105.0, t + 49.0], 20.0, (mx, my));
            } else {
                let name = gui.tr(self.tab.key());
                gui.text(cv, &name, l + 8.0, t + 6.0, 0xFF40_4040, false);
            }
        } else if self.hidden() {
        } else if self.menu.is_some() {
            self.draw_block(gui, cv, inv, (mx, my));
        } else {
            if let Some(r) = gui.tex("gui/container/inventory") {
                cv.blit_sub(r, l, t, 176.0, 166.0, 0.0, 0.0, 176.0, 166.0, 0xFFFF_FFFF);
            }
            preview(gui, cv, [l + 26.0, t + 8.0, l + 75.0, t + 78.0], 30.0, (mx, my));
            let title = gui.tr("container.crafting");
            gui.text(cv, &title, l + 97.0, t + 6.0, 0xFF40_4040, false);
            if self.curios()
                && let Some(r) = gui.tex("curios/inventory")
            {
                // CuriosScreen：每列一块背板（第一列带左边框），一列的时候再盖一块右边框；然后每列的格子底
                let cols = curio::COLUMNS;
                let n = 18.0 * curio::ROWS as f32;
                let mut x = l + curio::left();
                for c in 0..cols {
                    let u = if c == 0 { 91.0 } else { 98.0 };
                    let mut strips = vec![(x, u)];
                    if cols == 1 {
                        strips.push((x + 7.0, 98.0));
                    }
                    for (x, u) in strips {
                        cv.blit_sub(r, x, t, 25.0, 7.0 + n, u, 0.0, 25.0, 7.0 + n, 0xFFFF_FFFF);
                        cv.blit_sub(r, x, t + 7.0 + n, 25.0, 7.0, u, 159.0, 25.0, 7.0, 0xFFFF_FFFF);
                    }
                    x += if c == 0 { 25.0 } else { 18.0 };
                }
                x -= cols as f32 * 18.0;
                for c in 0..cols {
                    let h = 18.0 * (curio::COUNT - c).div_ceil(cols) as f32;
                    cv.blit_sub(r, x, t + 7.0, 18.0, h, 7.0, 7.0, 18.0, h, 0xFFFF_FFFF);
                    x += 18.0;
                }
            }
        }
        if let Some([x, y, w, h]) = self.curio_button() {
            let on = mx >= x && my >= y && mx < x + w && my < y + h;
            if let Some(r) = gui.tex(if on { "curios/button_highlighted" } else { "curios/button" }) {
                cv.blit(r, x, y, w, h);
            }
        }
        if self.book.is_some() && !self.hidden() {
            let [x, y, w, h] = self.book_button();
            let on = mx >= x && my >= y && mx < x + w && my < y + h;
            if let Some(r) = gui.sprite(if on { "recipe_book/button_highlighted" } else { "recipe_book/button" }) {
                cv.blit(r, x, y, w, h);
            }
        }
        if let Some(b) = &mut self.book {
            b.draw(gui, cv);
        }
        if let Some([x, y, w, h]) = self.choose_button() {
            let on = mx >= x && my >= y && mx < x + w && my < y + h;
            if let Some(r) = gui.tex(if on { "polymorph/selector_button_highlighted" } else { "polymorph/selector_button" }) {
                cv.blit(r, x, y, w, h);
            }
        }

        let hovered = if self.choosing { None } else { self.hovered(mx, my) };
        if let Some(i) = hovered
            && let Some(r) = gui.sprite("container/slot_highlight_back")
        {
            let (_, x, y) = self.slots[i];
            cv.blit(r, l + x - 4.0, t + y - 4.0, 24.0, 24.0);
        }
        let quick_set: Vec<usize> = self.quick.as_ref().map(|q| q.set.clone()).unwrap_or_default();
        let mut remainder = inv.carried.map(|c| c.count as i32).unwrap_or(0);
        for (k, &(r, x, y)) in self.slots.iter().enumerate() {
            if x < -1000.0 || self.hidden() {
                continue;
            }
            let (px, py) = (l + x, t + y);
            let s = self.get(inv, r);
            if let (Some(Menu::Crafter(_)), SlotRef::Box(b)) = (self.menu, r)
                && self.data[0] >> b & 1 != 0
            {
                if let Some(r) = gui.sprite("container/crafter/disabled_slot") {
                    cv.blit(r, px - 1.0, py - 1.0, 18.0, 18.0);
                }
                continue;
            }
            if quick_set.len() > 1
                && quick_set.contains(&k)
                && let (Some(c), Some(q)) = (inv.carried, &self.quick)
            {
                let have = s.map_or(0, |s| s.count);
                let per = match q.kind {
                    0 => c.count / quick_set.len() as u8,
                    1 => 1,
                    _ => max_stack(c.id),
                };
                let n = (per as u32 + have as u32).min(self.max_for(r, c.id) as u32) as u8;
                remainder -= n as i32 - have as i32;
                cv.fill(px, py, px + 16.0, py + 16.0, 0x80FF_FFFF);
                gui.item(cv, Stack { count: n, ..c }, px, py, 0.0);
                continue;
            }
            match s {
                Some(s) => {
                    gui.item(cv, s, px, py, 0.0);
                    // 按着 Caps Lock 时能并上去的格子描个边（hot_food_merge_border）
                    if self.hot_target(inv, r)
                        && let Some(b) = gui.tex("grilling/gui/hot_food_merge_border")
                    {
                        cv.blit(b, px, py, 16.0, 16.0);
                    }
                }
                None => {
                    let icon = match r {
                        SlotRef::Armor(3) => Some("container/slot/helmet"),
                        SlotRef::Armor(2) => Some("container/slot/chestplate"),
                        SlotRef::Armor(1) => Some("container/slot/leggings"),
                        SlotRef::Armor(0) => Some("container/slot/boots"),
                        SlotRef::Offhand => Some("container/slot/shield"),
                        _ => None,
                    };
                    if let SlotRef::Curio(k) = r
                        && let Some(rr) = gui.tex(&format!("curios/{}", curio::name(k)))
                    {
                        cv.blit(rr, px, py, 16.0, 16.0);
                    }
                    if let Some(n) = icon
                        && let Some(rr) = gui.sprite(n)
                    {
                        cv.blit(rr, px, py, 16.0, 16.0);
                    }
                }
            }
        }
        if let Some(p) = self.panel.as_ref().filter(|p| p.kind == sim::level::Kind::KgRack) {
            p.draw_rack_counts(gui, cv, l, t);
        }
        if let Some(p) = &mut self.panel {
            p.draw_over(gui, cv, l, t);
        }
        if let Some(b) = self.book.as_ref().filter(|_| !self.hidden()) {
            for g in &b.ghost {
                let Some(&(r, x, y)) = self.slots.iter().find(|s| s.0 == g.slot) else { continue };
                let (px, py) = (l + x, t + y);
                let big = if matches!(r, SlotRef::Result) && self.menu.is_some() || matches!(r, SlotRef::Box(2)) { 4.0 } else { 0.0 };
                cv.fill(px - big, py - big, px + 16.0 + big, py + 16.0 + big, 0x30FF_0000);
                let s = b.ghost_item(g);
                gui.item(cv, Stack { count: 1, ..s }, px, py, 0.0);
                cv.fill(px, py, px + 16.0, py + 16.0, 0x30FF_FFFF);
                gui.count(cv, s.count, px, py, 0xFFFF_FFFF);
            }
        }
        if let Some(i) = hovered
            && let Some(r) = gui.sprite("container/slot_highlight_front")
        {
            let (_, x, y) = self.slots[i];
            cv.blit(r, l + x - 4.0, t + y - 4.0, 24.0, 24.0);
        }
        let mut dot = None;
        if self.curios()
            && let Some(r) = gui.tex("curios/inventory")
        {
            for k in 0..curio::COUNT {
                let [x, y, w, h] = self.eye(k);
                cv.blit_sub(r, x, y, w, h, if inv.curios.hidden[k] { 83.0 } else { 75.0 }, 0.0, w, h, 0xFFFF_FFFF);
                if mx >= x && my >= y && mx < x + w && my < y + h {
                    dot = Some(());
                }
            }
        }
        let mut choice = None;
        for k in 0..if self.choosing { self.outs.len() } else { 0 } {
            let [x, y, w, h] = self.choice(k);
            let on = mx >= x && my >= y && mx < x + w && my < y + h;
            let o = self.outs[k];
            let now = self.result.is_some_and(|r| r.id == o.id);
            let name = ["output_button", "output_button_highlighted", "current_output", "current_output_highlighted"][now as usize * 2 + on as usize];
            if let Some(r) = gui.tex(&format!("polymorph/{name}")) {
                cv.blit(r, x, y, w, h);
            }
            gui.item(cv, o, x + 4.0, y + 4.0, 0.0);
            if on {
                choice = Some(o);
            }
        }
        // 手上拿的
        if let Some(o) = choice {
            let lines = stack_lines(gui, &o);
            tooltip(gui, cv, &lines, mx, my, true);
        } else if let Some(c) = inv.carried {
            if quick_set.len() > 1 {
                let n = remainder.max(0) as u8;
                let r = gui.icons.item(c.id, gui.scale, &mut gui.atlas);
                cv.blit(r, mx - 8.0, my - 8.0, 16.0, 16.0);
                if n == 0 {
                    let w = gui.text_width("0");
                    gui.text(cv, "0", mx - 8.0 + 17.0 - w, my - 8.0 + 9.0, 0xFFFF_FF55, true);
                } else {
                    gui.count(cv, n, mx - 8.0, my - 8.0, 0xFFFF_FFFF);
                }
            } else {
                gui.item(cv, c, mx - 8.0, my - 8.0, 0.0);
            }
        } else if dot.is_some() {
            let s = gui.tr("gui.curios.toggle");
            tooltip(gui, cv, &[(s, 0xFFFF_FFFF)], mx, my, true);
        } else if let Some(i) = hovered
            && let Some(s) = self.get(inv, self.slots[i].0)
        {
            let mut lines = stack_lines(gui, &s);
            if let SlotRef::Box(k) = self.slots[i].0
                && matches!(self.menu, Some(Menu::Device(_)))
                && let Some(v) = self.panel.as_ref().and_then(|p| p.slot_lines(gui, k, &s))
            {
                lines = v;
            }
            // ArcFurnaceScreen.getTooltipFromContainerItem：标题后面接进度
            if let SlotRef::Box(k) = self.slots[i].0
                && matches!(self.menu, Some(Menu::Device(_)))
                && let Some(x) = self.panel.as_ref().and_then(|p| p.slot_suffix(k))
                && let Some(first) = lines.first_mut()
            {
                first.0.push_str(&x);
            }
            if self.creative && matches!(self.tab, Tab::Search | Tab::Inventory) {
                for t in Tab::all().iter().filter(|t| matches!(t, Tab::Items(_))) {
                    if t.items().contains(&s.id) {
                        lines.push((gui.tr(t.key()), 0xFF55_55FF));
                    }
                }
            }
            tooltip(gui, cv, &lines, mx, my, true);
        } else if let Some(i) = hovered
            && let SlotRef::Curio(k) = self.slots[i].0
        {
            let s = gui.tr(&format!("curios.identifier.{}", curio::name(k)));
            tooltip(gui, cv, &[(s, 0xFFFF_FFFF)], mx, my, true);
        } else if let Some(i) = hovered
            && self.slots[i].0 == SlotRef::Bin
        {
            let s = gui.tr("inventory.binSlot");
            tooltip(gui, cv, &[(s, 0xFFFF_FFFF)], mx, my, true);
        } else if let Some(g) = hovered.and_then(|i| self.book.as_ref()?.ghost.iter().find(|g| g.slot == self.slots[i].0)) {
            let n = gui.item_name(self.book.as_ref().unwrap().ghost_item(g).id);
            tooltip(gui, cv, &[(n, 0xFFFF_FFFF)], mx, my, true);
        } else if let Some(p) = &self.panel {
            p.tooltip(gui, cv, l, t, (mx, my));
        } else if let Some(b) = &self.book {
            b.tooltip(gui, cv);
        } else if let Some(tab) = self.tab_at(mx, my) {
            let s = gui.tr(tab.key());
            tooltip(gui, cv, &[(s, 0xFFFF_FFFF)], mx, my, false);
        }
        jei.tooltip(gui, cv, inv);
    }

    /// 方块界面的底图、标题、进度。
    fn draw_block(&mut self, gui: &mut Gui, cv: &mut Canvas, inv: &Inventory, (mx, my): (f32, f32)) {
        let (l, t) = (self.left, self.top);
        const WHITE: u32 = 0xFFFF_FFFF;
        let Some(menu) = self.menu else { return };
        if let Some(p) = &mut self.panel {
            return p.draw(gui, cv, l, t, (mx, my));
        }
        let furnace = if ["blast_furnace", "smoker"].contains(&self.block) { self.block } else { "furnace" };
        let (tex, title) = match menu {
            Menu::Chest(_, b) => match self.block {
                _ if self.shulker() => ("shulker_box", "container.shulkerBox"),
                "barrel" => ("generic_54", "container.barrel"),
                _ if b.is_some() => ("generic_54", "container.chestDouble"),
                n if cabinet(n).is_some() => ("generic_54", cabinet(n).unwrap()),
                _ => ("generic_54", "container.chest"),
            },
            Menu::Ender(_) => ("generic_54", "container.enderchest"),
            Menu::Furnace(_) => (furnace, ["container.furnace", "container.blast_furnace", "container.smoker"][["furnace", "blast_furnace", "smoker"].iter().position(|x| *x == furnace).unwrap_or(0)]),
            Menu::Craft(_) => ("crafting_table", "container.crafting"),
            Menu::Cutter(_) => ("stonecutter", "container.stonecutter"),
            Menu::Hopper(_) => ("hopper", "container.hopper"),
            Menu::Dispenser(_) => ("dispenser", if self.block == "dropper" { "container.dropper" } else { "container.dispenser" }),
            Menu::Crafter(_) => ("crafter", "container.crafter"),
            Menu::Cage(_) => ("chicken_cage", "farm.gui.chicken_cage"),
            Menu::Print(_) | Menu::Device(_) | Menu::Computer(_) | Menu::Paint(_) | Menu::Name(_) | Menu::Pack(_) | Menu::Text(_) | Menu::Config(_) => return,
            Menu::Anvil(_) | Menu::Sign(..) => ("anvil", "container.repair"),
        };
        if let Some(r) = gui.tex(&format!("gui/container/{tex}")) {
            if tex == "generic_54" {
                // 上半截按行数截，下半截是自己的物品栏
                let h = self.h - 97.0;
                cv.blit_sub(r, l, t, 176.0, h, 0.0, 0.0, 176.0, h, WHITE);
                cv.blit_sub(r, l, t + h, 176.0, 96.0, 0.0, 126.0, 176.0, 96.0, WHITE);
            } else {
                cv.blit_sub(r, l, t, 176.0, self.h, 0.0, 0.0, 176.0, self.h, WHITE);
            }
        }
        match menu {
            Menu::Furnace(_) => {
                let [lit, total, cook, need] = self.data.map(|v| v as f32);
                if lit > 0.0
                    && let Some(r) = gui.sprite(&format!("container/{furnace}/lit_progress"))
                {
                    let h = (lit / if total > 0.0 { total } else { 200.0 } * 13.0).min(13.0).ceil() + 1.0;
                    cv.blit_sub(r, l + 56.0, t + 50.0 - h, 14.0, h, 0.0, 14.0 - h, 14.0, h, WHITE);
                }
                if cook > 0.0
                    && let Some(r) = gui.sprite(&format!("container/{furnace}/burn_progress"))
                {
                    let w = (cook / need.max(1.0) * 24.0).min(24.0).ceil();
                    cv.blit_sub(r, l + 79.0, t + 34.0, w, 16.0, 0.0, 0.0, w, 16.0, WHITE);
                }
            }
            Menu::Crafter(_) => {
                let n = if self.powered { "container/crafter/powered_redstone" } else { "container/crafter/unpowered_redstone" };
                if let Some(r) = gui.sprite(n) {
                    cv.blit(r, l + 97.0, t + 35.0, 16.0, 16.0);
                }
            }
            Menu::Anvil(_) => {
                if let Some(r) = gui.sprite(if inv.craft[0].is_some() { "container/anvil/text_field" } else { "container/anvil/text_field_disabled" }) {
                    cv.blit(r, l + 59.0, t + 20.0, 110.0, 16.0);
                }
                if inv.craft[0].is_some() {
                    self.name.draw_bare(gui, cv, [l + 58.0, t + 20.0, 111.0, 16.0], true, "");
                }
                if (inv.craft[0].is_some() || inv.craft[1].is_some()) && self.result.is_none()
                    && let Some(r) = gui.sprite("container/anvil/error")
                {
                    cv.blit(r, l + 99.0, t + 45.0, 28.0, 21.0);
                }
            }
            Menu::Cage(_) => {
                cv.fill(l + 15.0, t + 17.0, l + 115.0, t + 50.0, 0xFFC6_C6C6);
                for (k, key) in ["feed", "egg", "dung"].into_iter().enumerate() {
                    let (x, y) = (l + 24.0 + k as f32 * 36.0, t + 31.0);
                    cv.fill(x - 1.0, y - 1.0, x + 17.0, y + 17.0, 0xFF37_3737);
                    cv.fill(x, y, x + 17.0, y + 17.0, WHITE);
                    cv.fill(x, y, x + 16.0, y + 16.0, 0xFF8B_8B8B);
                    let s = gui.tr(&format!("farm.gui.cage_{key}_slot"));
                    let w = gui.text_width(&s);
                    gui.text(cv, &s, x + 8.0 - (w / 2.0).floor(), t + 20.0, WHITE, true);
                }
                if self.data[1] > 0 {
                    if let Some((_, _, r)) = gui.hen {
                        cv.blit(r, l + 108.0, t, 66.0, 62.0);
                    }
                    let (food, full) = (self.data[0] as u32, sim::farm::CHICKEN_FULL as u32);
                    let key = ["empty", "hungry", "normal", "full"][super::hunger_band(food, full)];
                    let s = gui.tr(&format!("farm.gui.hunger_{key}"));
                    gui.text(cv, &s, l + 8.0, t + 50.0, super::hunger_color(food, full), true);
                }
            }
            Menu::Cutter(_) => {
                let list = self.pick_for.map_or(&[][..], |id| rules().cut(id));
                let (rows, first) = self.pick_for.map_or((0, 0), |id| (self.cut_rows(id), self.cut_first(id)));
                if let Some(r) = gui.sprite(if rows > 0 { "container/stonecutter/scroller" } else { "container/stonecutter/scroller_disabled" }) {
                    cv.blit(r, l + 119.0, t + 15.0 + (41.0 * self.scroll).floor(), 12.0, 15.0);
                }
                for (k, s) in list.iter().enumerate().skip(first).take(12) {
                    let (x, y) = (l + 52.0 + ((k - first) % 4) as f32 * 16.0, t + 14.0 + ((k - first) / 4) as f32 * 18.0);
                    let over = mx >= x && my >= y && mx < x + 16.0 && my < y + 18.0;
                    let n = if self.pick == Some(k) { "recipe_selected" } else if over { "recipe_highlighted" } else { "recipe" };
                    if let Some(r) = gui.sprite(&format!("container/stonecutter/{n}")) {
                        cv.blit(r, x, y + 1.0, 16.0, 18.0);
                    }
                    gui.item(cv, *s, x, y + 2.0, 0.0);
                }
            }
            _ => {}
        }
        let name = match () {
            _ if self.title != 0 => sim::item::title_text(self.title).to_string(),
            _ if !self.label.is_empty() => self.label.clone(),
            _ => gui.tr(title),
        };
        let w = gui.text_width(&name);
        let center = ((176.0 - w) / 2.0).floor();
        let (x, y) = match menu {
            Menu::Furnace(_) | Menu::Dispenser(_) | Menu::Crafter(_) => (center, 6.0),
            Menu::Craft(_) => (29.0, 6.0),
            Menu::Cutter(_) => (8.0, 5.0),
            Menu::Anvil(_) => (60.0, 6.0),
            _ => (8.0, 6.0),
        };
        gui.text(cv, &name, l + x, t + y, 0xFF40_4040, false);
        let own = gui.tr("container.inventory");
        gui.text(cv, &own, l + 8.0, t + self.h - if self.shulker() { 95.0 } else { 94.0 }, 0xFF40_4040, false);
    }

    fn draw_tab(&self, gui: &mut Gui, cv: &mut Canvas, tab: Tab, selected: bool) {
        let x = self.left + tab.tab_x();
        let y = if tab.top() { self.top - 28.0 } else { self.top + 136.0 - 4.0 };
        let name = format!(
            "container/creative_inventory/tab_{}_{}_{}",
            if tab.top() { "top" } else { "bottom" },
            if selected { "selected" } else { "unselected" },
            tab.column() + 1
        );
        if let Some(r) = gui.sprite(&name) {
            cv.blit(r, x, y, 26.0, 32.0);
        }
        let (ix, iy) = (x + 5.0, y + 8.0 + if tab.top() { 1.0 } else { -1.0 });
        let r = match tab.icon() {
            Some(id) => Some(gui.icons.item(id, gui.scale, &mut gui.atlas)),
            None => gui.tex("item/compass_16"),
        };
        if let Some(r) = r {
            cv.blit(r, ix, iy, 16.0, 16.0);
        }
    }
}

/// 能放东西的家具：界面标题的键。
/// Polymorph 的几张小图（client/data/polymorph）。
pub fn choice_png(name: &str) -> Option<assets::Rgba> {
    macro_rules! pics {
        ($($n:literal),*) => { match name { $($n => Some(&include_bytes!(concat!("../../data/polymorph/", $n, ".png"))[..]),)* _ => None } };
    }
    let b = pics!("selector_button", "selector_button_highlighted", "output_button", "output_button_highlighted", "current_output", "current_output_highlighted")?;
    assets::decode_png(b).ok()
}

fn cabinet(block: &str) -> Option<&'static str> {
    const ALL: [(&str, &str); 7] = [
        ("kitchen_drawer", "furniture.container.kitchen_drawer"),
        ("drawer", "furniture.container.drawer"),
        ("storage_cabinet", "furniture.container.storage_cabinet"),
        ("crate", "furniture.container.crate"),
        ("cooler", "furniture.container.cooler"),
        ("fridge", "furniture.container.fridge"),
        ("mail_box", "furniture.container.mailbox"),
    ];
    ALL.iter().find(|a| block.ends_with(a.0)).map(|a| a.1)
}

#[derive(Clone, Copy)]
pub enum SlotKey {
    Hotbar(usize),
    Offhand,
    Drop,
}

/// 一叠东西的提示：名字、耐久、烟花配方……
pub fn stack_lines(gui: &Gui, s: &Stack) -> Vec<(String, u32)> {
    let package = s.name() == "package";
    let mut lines = vec![(if s.title != 0 && !package { format!("§o{}", gui.stack_name(s)) } else { gui.item_name(s.id) }, 0xFFFF_FFFFu32)];
    // SurveyResultItem.getName：金色
    if s.name() == "survey_result" && s.title == 0 {
        lines[0].1 = 0xFFFF_AA00;
    }
    // ProjectorItem.getName：金色；选了多方块是“投影仪：名字”
    if s.name() == "projector" && s.title == 0 {
        if let Some(n) = crate::projector::name(gui, s) {
            lines[0].0 = n;
        }
        lines[0].1 = 0xFFFF_AA00;
    }
    // 石墨电极的耐久登记成一半（见 sim::tech::arcfurnace），显示照原版的 96000
    let k = if s.name() == "graphite_electrode" { 2 } else { 1 };
    if s.damage > 0 {
        let t = gui.tr("item.durability").replacen("%s", &((s.durability() - s.damage) as u32 * k).to_string(), 1).replacen("%s", &(s.durability() as u32 * k).to_string(), 1);
        lines.push((t, 0xFFFF_FFFF));
    }
    match s.name() {
        // ItemCraftingFormula：编过的名字后面绿色（已编码），列出原料（同样的合在一起）
        "crafting_formula" if s.tag != 0 => {
            let items = sim::tech::mek::asm::Formula::stored(&super::PACKS.read().unwrap(), s);
            if let Some(items) = items {
                lines[0].0 = format!("{} §2{}", lines[0].0, gui.tr("crafting_formula.mekanism.encoded"));
                let mut sum: Vec<(Stack, u32)> = Vec::new();
                for x in items.iter().flatten() {
                    match sum.iter_mut().find(|(k, _)| k.same(x)) {
                        Some(e) => e.1 += x.count as u32,
                        None => sum.push((*x, x.count as u32)),
                    }
                }
                lines.push((gui.tr("crafting_formula.mekanism.ingredients"), 0xFFAA_AAAA));
                for (k, n) in sum {
                    lines.push((gui.fill("generic.mekanism.transfer", &[&gui.stack_name(&k), &n.to_string()]), 0xFFAA_AAAA));
                }
            }
        }
        // EngineersBlueprintItem.appendHoverText：类别；按 Shift 列出能做什么
        "blueprint" => {
            if let Some(cat) = sim::tech::workbench::category(s) {
                let k = format!("desc.immersiveengineering.info.blueprint.{cat}");
                let t = gui.tr(&k);
                lines.push((if t == k { cat.to_string() } else { t }, 0xFFAA_AAAA));
                let rs = sim::tech::workbench::recipes(cat);
                if !rs.is_empty() {
                    if gui.shift {
                        lines.push((gui.tr("desc.immersiveengineering.info.blueprint.creates1"), 0xFFAA_AAAA));
                        for r in rs {
                            lines.push((format!(" {}", gui.item_name(sim::tech::workbench::BLUEPRINT[r].out.id)), 0xFF55_5555));
                        }
                    } else {
                        lines.push((gui.tr("desc.immersiveengineering.info.blueprint.creates0"), 0xFFAA_AAAA));
                    }
                }
            }
        }
        "projector" => crate::projector::lines(gui, s, &mut lines),
        // OilCanItem.appendHoverText
        "oil_can" => match sim::tech::item_data(s.tag) {
            Some(sim::tech::ItemData::Fluid(t)) if !t.is_empty() => {
                lines.push((format!("{}: {}/8000mB", crate::home::ie::fluid_title(gui, t.fluid), t.amount), 0xFFAA_AAAA));
            }
            _ => lines.push((gui.tr("gui.immersivepetroleum.empty"), 0xFFFF_FFFF)),
        },
        // SurveyResultItem.appendHoverText（名字金色见上）
        "survey_result" => {
            use sim::tech::reservoir::Survey;
            const DARK: u32 = 0xFF55_5555;
            let d = match sim::tech::item_data(s.tag) {
                Some(sim::tech::ItemData::Survey(d)) => d,
                _ => return lines,
            };
            let (x, z) = match d {
                Survey::Scan { x, z, .. } => {
                    lines.push((gui.tr("desc.immersivepetroleum.flavour.surveytool.rightclickme"), 0xFFFF_FFFF));
                    (*x, *z)
                }
                Survey::Info { x, z, percentage, amount, fluid, expected } => {
                    let (ns, path) = fluid.split_once(':').unwrap_or(("minecraft", fluid));
                    let key = if ns == "minecraft" { format!("block.minecraft.{path}") } else { format!("fluid_type.{ns}.{path}") };
                    lines.push((gui.tr(&key), DARK));
                    // String.format("%,.3f", amount / 1000D)
                    let v = *amount as f64 / 1000.0;
                    let t = format!("{:.3}", v);
                    let (ip, fp) = t.split_once('.').unwrap_or((&t, "000"));
                    let neg = ip.starts_with('-');
                    let digits = ip.trim_start_matches('-');
                    let mut g = String::new();
                    for (i, c) in digits.chars().enumerate() {
                        if i > 0 && (digits.len() - i) % 3 == 0 {
                            g.push(',');
                        }
                        g.push(c);
                    }
                    let amt = format!("{}{g}.{fp}", if neg { "-" } else { "" });
                    lines.push((gui.fill("desc.immersivepetroleum.info.survey_result.amount", &[&amt, &percentage.to_string()]).replace("%%", "%"), DARK));
                    lines.push((gui.fill("desc.immersivepetroleum.info.survey_result.expected", &[&expected.to_string()]), DARK));
                    (*x, *z)
                }
            };
            lines.push((gui.tr("desc.immersivepetroleum.flavour.surveytool.location").replacen("%d", &x.to_string(), 1).replacen("%d", &z.to_string(), 1), DARK));
        }
        // CoresampleItem.appendHoverText（getCoresampleInfo，灰色；产量、饱和度深灰）
        "coresample" => {
            if let Some(d) = sim::tech::item_data(s.tag) {
                lines.extend(crate::coresample::lines(gui, d, gui.time, 0xFFAA_AAAA));
            }
        }
        // LogicCircuitBoardItem.appendHoverText：指令一行
        "logic_circuit" => {
            if let Some(sim::tech::ItemData::Circuit(i)) = sim::tech::item_data(s.tag) {
                lines.push((crate::home::circuit::instr_text(gui, &i), 0xFFFF_FFFF));
            }
        }
        // StripCurtainBlock.appendHoverText：带颜色的才写（FontUtils.withAppendColoredColour）
        "strip_curtain" => {
            if let Some(sim::tech::ItemData::Colour(c)) = sim::tech::item_data(s.tag) {
                lines.push((format!("{}§#{c:06x}#{c:06x}", gui.tr("desc.immersiveengineering.info.colour")), 0xFFFF_FFFF));
            }
        }
        // GraphiteElectrodeItem.appendHoverText
        "graphite_electrode" => {
            let f = 1.0 - s.damage as f32 / s.durability().max(1) as f32;
            lines.push((gui.tr("desc.immersiveengineering.info.electrodeIntegrity").replacen("%s", &format!("{:.2}", 100.0 * f), 1), 0xFFAA_AAAA));
        }
        "firework_rocket" => {
            let f = sim::item::firework(s.tag);
            lines.push((format!("{} {}", gui.tr("item.minecraft.firework_rocket.flight"), f.flight), 0xFFAA_AAAA));
            f.bursts.iter().for_each(|b| burst_lines(gui, b, &mut lines));
        }
        "firework_star" if s.tag != 0 => sim::item::firework(s.tag).bursts.iter().for_each(|b| burst_lines(gui, b, &mut lines)),
        "filled_map" if s.tag != 0 => lines.push((format!("#{}", s.tag & !sim::rules::ZOOM), 0xFFAA_AAAA)),
        // TransmutationLunchBagItem 的提示：袋里每组一行
        "transmutation_lunch_bag" => {
            let items = sim::food::kc::lunch_items(&crate::gui::PACKS.read().unwrap(), s.tag);
            let n = items.iter().flatten().count();
            for t in items.iter().flatten().take(8) {
                lines.push((format!("{} ×{}", gui.item_name(t.id), t.count), 0xFFAA_AAAA));
            }
            if n > 8 {
                lines.push((format!("… +{}", n - 8), 0xFFAA_AAAA));
            }
        }
        // ToolboxItem.getTooltipImage（BundleTooltip）：里面的东西，每组一行
        "toolbox" if s.tag != 0 => {
            let items = sim::tech::toolbox::contents(&crate::gui::PACKS.read().unwrap(), s);
            let n = items.iter().flatten().count();
            for t in items.iter().flatten().take(8) {
                lines.push((format!("{} ×{}", gui.item_name(t.id), t.count), 0xFFAA_AAAA));
            }
            if n > 8 {
                lines.push((format!("… +{}", n - 8), 0xFFAA_AAAA));
            }
        }
        n if n.ends_with("shulker_box") && s.tag != 0 => {
            let t = gui.tr("container.shulkerBox");
            lines.push((format!("{t} …"), 0xFFAA_AAAA));
        }
        _ => {}
    }
    // 屠宰工艺 ButcherKnifeItem / ToolTipItem.appendHoverText：深紫色一行
    if let Some(k) = sim::food::bc::tooltip(s.id) {
        lines.push((gui.tr(k), 0xFFAA_00AA));
    }
    farm_lines(gui, s, &mut lines);
    crate::grilling::lines(gui, s, &mut lines);
    crate::tavern::lines(gui, s, &mut lines);
    crate::home::lines(gui, s, &mut lines);
    crate::guns::ui::lines(gui, s, &mut lines);
    crate::warborn::lines(gui, s, &mut lines);
    lines.extend(curio::line(gui, s.id).map(|l| (l, 0xFFFF_FFFF)));
    lines
}

/// 农夫琐事2 的说明（FarmItemTooltips、各个物品的 appendHoverText）。
fn farm_lines(gui: &Gui, s: &Stack, out: &mut Vec<(String, u32)>) {
    let n = s.name();
    let mut range = String::new();
    let bucket = sim::farm::bucket_of(n);
    let full = bucket.map_or(0, |b| b.1).to_string();
    let keys: &[&str] = match n {
        "egg" => &["egg.place", "egg.hatch"],
        "hay_block" => &["whole_roughage"],
        "trough" => &["trough.feed_types", "trough.automatic", "trough.connection"],
        "chicken_cage" => &["chicken_cage.capture", "chicken_cage.care", "chicken_cage.automation", "chicken_cage.starvation"],
        "mature_compost" => &["mature_compost"],
        "scarecrow" => &["scarecrow"],
        "shepherd_staff" => &["shepherd_staff.held", "shepherd_staff.use", "shepherd_staff.guard"],
        "bee_feeder" => &["bee_feeder.support", "bee_feeder.feed"],
        "milk_bottle" => &["milk_bottle"],
        _ if n.starts_with("partial_milk") => &["partial_milk_bucket", "placed_bucket"],
        _ if n.starts_with("partial_water") => &["partial_water_bucket", "placed_bucket"],
        _ if bucket.is_some() => &["placed_bucket"],
        _ => match sim::farm::sickle(n) {
            Some(r) => {
                range = r.to_string();
                &["sickle.range", "sickle.inventory"]
            }
            None => return,
        },
    };
    for k in keys {
        let args: &[&str] = if *k == "sickle.range" { &[&range, &range] } else if k.starts_with("partial") { &[&full, "3"] } else { &[] };
        out.push((gui.fill(&format!("farm.tip.{k}"), args), 0xFFAA_AAAA));
    }
}

/// 提示框（TooltipRenderUtil）：鼠标右上 12 像素，越界往左 / 往上挪；背景九宫格平铺、边框九宫格拉伸。
pub fn tooltip(gui: &mut Gui, cv: &mut Canvas, lines: &[(String, u32)], mx: f32, my: f32, item: bool) {
    if lines.is_empty() {
        return;
    }
    let w = lines.iter().map(|(s, _)| colored(s.strip_prefix("§o").unwrap_or(s), 0).iter().map(|(t, _)| gui.text_width(t)).sum::<f32>()).fold(0.0, f32::max);
    let mut h = lines.len() as f32 * 10.0 - 2.0;
    if item && lines.len() > 1 {
        h += 2.0;
    }
    let (gw, gh) = gui.size;
    let mut x = mx + 12.0;
    let mut y = my - 12.0;
    if x + w > gw {
        x = (x - 24.0 - w).max(4.0);
    }
    if y + h + 3.0 > gh {
        y = gh - h - 3.0;
    }
    if let Some(r) = gui.sprite("tooltip/background") {
        cv.nine_slice(r, x - 12.0, y - 12.0, w + 24.0, h + 24.0, [9.0; 4], 0xFFFF_FFFF, false);
    }
    if let Some(r) = gui.sprite("tooltip/frame") {
        cv.nine_slice(r, x - 12.0, y - 12.0, w + 24.0, h + 24.0, [10.0; 4], 0xFFFF_FFFF, true);
    }
    let mut yy = y;
    for (k, (s, c)) in lines.iter().enumerate() {
        let plain = s.strip_prefix("§o");
        let mut xx = x;
        // §m：删除线（Font 在字高一半处画一条，带影子）
        let strike = s.contains("§m");
        for (t, c) in colored(plain.unwrap_or(s), *c) {
            gui.font.draw_as(cv, &mut gui.atlas, t, xx, yy, c, true, plain.is_some());
            let tw = gui.text_width(t);
            if strike {
                let sh = 0xFF00_0000 | ((c & 0xFCFCFC) >> 2);
                cv.fill(xx + 1.0, yy + 4.5, xx + tw + 1.0, yy + 5.5, sh);
                cv.fill(xx, yy + 3.5, xx + tw, yy + 4.5, c);
            }
            xx += tw;
        }
        yy += 10.0;
        if k == 0 && item {
            yy += 2.0;
        }
    }
}

/// 一行里换颜色（原版 ChatFormatting 的 §0..§f）：切成 (文字, 颜色) 段。
fn colored(s: &str, base: u32) -> Vec<(&str, u32)> {
    const RGB: [u32; 16] = [0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF];
    let mut out = Vec::new();
    let mut color = base;
    let mut rest = s;
    while let Some(i) = rest.find('§') {
        let after = &rest[i + '§'.len_utf8()..];
        // §#RRGGBB = 任意颜色（Style.withColor）、§r = 回到这行本来的颜色
        let (next, skip) = match after.chars().next() {
            Some('#') if after.len() >= 7 && after[1..7].chars().all(|c| c.is_ascii_hexdigit()) => (0xFF00_0000 | u32::from_str_radix(&after[1..7], 16).unwrap_or(0), 7),
            Some('r') => (base, 1),
            Some(c) if c.is_ascii_hexdigit() => (0xFF00_0000 | RGB[c.to_digit(16).unwrap_or(15) as usize], 1),
            // 粗体、删除线这些样式：颜色不变（删除线由画的地方处理）
            Some('k' | 'l' | 'm' | 'n') => (color, 1),
            _ => break,
        };
        if i > 0 {
            out.push((&rest[..i], color));
        }
        color = next;
        rest = &after[skip..];
    }
    if !rest.is_empty() {
        out.push((rest, color));
    }
    out
}

/// 铁砧：修、改名，或者一起（AnvilMenu.createResult；没有经验，所以不花钱）。typed 空着 = 去掉名字。
pub fn forge(a: Slot, b: Slot, typed: &str, plain: &str) -> (Slot, u8) {
    let Some(s) = a else { return (None, 0) };
    let typed = if s.title == 0 && typed == plain { "" } else { typed };
    let title = if typed.trim().is_empty() { 0 } else { sim::item::title_id(typed) };
    let (fixed, n) = match b {
        None => (s, 0),
        Some(b) => match repair(a, Some(b)) {
            (Some(f), n) => (f, n),
            _ if s.id == b.id && s.durability() > 0 => (s, 1),
            _ => return (None, 0),
        },
    };
    let out = Stack { title, ..fixed };
    ((out != s).then_some(out), n)
}

/// 烟花星的说明（FireworkExplosion.addToTooltip）：形状、颜色、渐变、拖尾、闪烁。
fn burst_lines(gui: &Gui, b: &sim::item::Burst, out: &mut Vec<(String, u32)>) {
    const KEY: &str = "item.minecraft.firework_star";
    const GRAY: u32 = 0xFFAA_AAAA;
    let shape = ["small_ball", "large_ball", "star", "creeper", "burst"][b.shape.min(4) as usize];
    out.push((gui.tr(&format!("{KEY}.shape.{shape}")), GRAY));
    let colors = |l: &[u32]| {
        let name = |&c: &u32| {
            const DYES: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];
            let d = DYES.iter().find(|d| sim::item::firework_dye(&format!("{d}_dye")) == Some(c));
            gui.tr(&format!("{KEY}.{}", d.unwrap_or(&"custom_color")))
        };
        l.iter().map(name).collect::<Vec<_>>().join(", ")
    };
    out.push((colors(&b.colors), GRAY));
    if !b.fade.is_empty() {
        out.push((format!("{} {}", gui.tr(&format!("{KEY}.fade_to")), colors(&b.fade)), GRAY));
    }
    for (on, k) in [(b.trail, "trail"), (b.twinkle, "flicker")] {
        if on {
            out.push((gui.tr(&format!("{KEY}.{k}")), GRAY));
        }
    }
}

/// 这件东西拿什么材料修：标签或者物品名。
fn material(name: &str) -> Option<&'static str> {
    Some(match name.split('_').next().unwrap_or("") {
        "wooden" => "planks",
        "stone" => "stone_tool_materials",
        "iron" => "iron_ingot",
        "golden" => "gold_ingot",
        "copper" => "copper_ingot",
        "diamond" => "diamond",
        "netherite" => "netherite_ingot",
        "elytra" => "leather",
        _ if name == "shield" => "planks",
        _ => return None,
    })
}

pub fn materials(name: &str) -> Vec<BlockId> {
    let Some(of) = material(name) else { return vec![] };
    let l = rules().tag(of);
    if l.is_empty() { reg().item(of).into_iter().collect() } else { l.to_vec() }
}

/// 铁砧：两件一样的工具合起来（多给 12%），或者用材料一次修四分之一。返回 (修好的, 用掉几个材料)。
fn repair(a: Slot, b: Slot) -> (Slot, u8) {
    let (Some(a), Some(b)) = (a, b) else { return (None, 0) };
    let max = a.durability();
    if max == 0 || a.damage == 0 {
        return (None, 0);
    }
    if a.id == b.id {
        let left = (max - a.damage) as u32 + (max - b.damage) as u32 + max as u32 * 12 / 100;
        return (Some(Stack { damage: (max as u32).saturating_sub(left) as u16, ..a }), 1);
    }
    let Some(of) = material(a.name()) else { return (None, 0) };
    if b.name() != of && !rules().tag(of).contains(&b.id) {
        return (None, 0);
    }
    let (mut damage, mut n) = (a.damage, 0);
    while damage > 0 && n < b.count {
        damage -= damage.min(max / 4);
        n += 1;
    }
    (Some(Stack { damage, ..a }), n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &Screen, r: SlotRef) -> (f32, f32) {
        let k = s.slots.iter().find(|k| k.0 == r).unwrap();
        (s.left + k.1 + 8.0, s.top + k.2 + 8.0)
    }

    fn own() -> (Screen, Inventory) {
        (Screen::open(false, Tab::Inventory, (640.0, 360.0), &[[false; 2]; 4]), Inventory::default())
    }

    #[test]
    fn mouse_tweaks() {
        let st = |n: &str, c| Stack::named(n, c);
        let (mut s, mut inv) = own();
        // 滚轮：往下把快捷栏的木板推进合成格，往上拉回来
        inv.items[0] = st("oak_planks", 3);
        let (x, y) = at(&s, SlotRef::Inv(0));
        s.wheel(&mut inv, x, y, -2.0);
        assert_eq!((inv.items[0].unwrap().count, inv.craft[0].unwrap().count), (1, 2));
        s.wheel(&mut inv, x, y, 1.0);
        assert_eq!((inv.items[0].unwrap().count, inv.craft[0].unwrap().count), (2, 1));
        // 右键拖：划过一格放一个，回头再划又放一个
        inv.carried = st("stone", 9);
        s.tweak = Some((1, s.hovered(at(&s, SlotRef::Inv(9)).0, at(&s, SlotRef::Inv(9)).1), false));
        for k in [10, 11, 10] {
            let (x, y) = at(&s, SlotRef::Inv(k));
            s.mouse_move(&mut inv, x, y, false);
        }
        assert_eq!([9, 10, 11].map(|k| inv.items[k].unwrap().count), [1, 2, 1]);
        assert_eq!(inv.carried.unwrap().count, 5);
        // 左键拖：把同样的收到手上
        s.tweak = Some((0, None, false));
        for k in [9, 10, 11] {
            let (x, y) = at(&s, SlotRef::Inv(k));
            s.mouse_move(&mut inv, x, y, false);
        }
        assert!(inv.carried.unwrap().count == 9 && inv.items[9..12].iter().all(|s| s.is_none()));
        // 空手 Shift 拖：划过的都挪走
        inv.carried = None;
        (inv.items[12], inv.items[13]) = (st("dirt", 4), st("sand", 5));
        s.tweak = Some((0, None, false));
        for k in [12, 13] {
            let (x, y) = at(&s, SlotRef::Inv(k));
            s.mouse_move(&mut inv, x, y, true);
        }
        assert!(inv.items[12].is_none() && inv.items[13].is_none() && inv.items[1..9].iter().flatten().count() == 2);
    }

    /// 一种摆法合出好几样的有哪些；挑了哪个就出哪个。
    #[test]
    fn polymorph() {
        let (mut s, mut inv) = own();
        let mut seen = std::collections::BTreeSet::new();
        for r in rules().book.iter().filter(|r| r.cook == 0 && !r.key.is_empty()) {
            let w = r.w.max(if r.w == 0 { 3 } else { 1 });
            let grid: Vec<Slot> = r.key.iter().map(|k| k.first().map(|&id| Stack::new(id, 1))).collect();
            let all = rules().craft_all(&grid, w);
            if all.len() > 1 {
                seen.insert(all.iter().map(|o| o.name()).collect::<Vec<_>>());
            }
        }
        println!("{} 组：{seen:?}", seen.len());
        s.outs = vec![Stack::named("stone", 1).unwrap(), Stack::named("dirt", 1).unwrap()];
        s.grid_was = Some(inv.craft[..4].to_vec());
        s.calc(&inv);
        assert_eq!(s.result.unwrap().name(), "stone");
        s.chosen = s.outs.get(1).copied();
        s.calc(&inv);
        assert_eq!(s.result.unwrap().name(), "dirt");
        let [x, y, ..] = s.choose_button().unwrap();
        let [a, b, ..] = s.choice(0);
        assert_eq!((a - x, b - y), (-4.0 - 25.0 + 13.0, -26.0));
        inv.craft[0] = Stack::named("oak_log", 1);
        s.calc(&inv);
        assert!(s.outs.len() == 1 && s.choose_button().is_none());
    }

    #[test]
    fn anvil_names() {
        let pick = Stack::named("iron_pickaxe", 1).unwrap();
        assert_eq!(forge(Some(pick), None, "铁镐", "铁镐").0, None); // 没改
        let named = forge(Some(pick), None, "老伙计", "铁镐").0.unwrap();
        assert_eq!(sim::item::title_text(named.title), "老伙计");
        assert_eq!(forge(Some(named), None, "老伙计", "铁镐").0, None);
        assert_eq!(forge(Some(named), None, "", "铁镐").0, Some(pick)); // 清空 = 去掉名字
        let worn = Stack { damage: 200, ..pick };
        let iron = Stack::named("iron_ingot", 8);
        let (out, n) = forge(Some(worn), iron, "新的", "铁镐");
        assert_eq!((out.unwrap().damage, n), (200u16.saturating_sub(62 * 4), 4));
        assert!(forge(Some(pick), iron, "新的", "铁镐").0.is_none());
    }
}
