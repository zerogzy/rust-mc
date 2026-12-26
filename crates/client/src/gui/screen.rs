//! 物品栏界面（原版交互参考 第 9、10 章）：生存的 InventoryScreen、创造的 CreativeModeInventoryScreen。
//! 鼠标和键盘怎么算成点击照 AbstractContainerScreen；点一下东西怎么动在权威一侧（`game::menu`），这里只发动作，
//! 手里那份容器的副本（`c`）用来画、用来判断能不能放。创造模式的物品页照原版在这里算，发改格子的动作。
//! 方块的界面（箱子、熔炉、工作台、切石机、漏斗、发射器、合成器、铁砧）也在这里。
//! 物品页、顺序照原版 CreativeModeTabs（导出在 blocks.bin 里）。没有的：已保存的快捷栏页。配方书在 recipe_book.rs。

use std::time::Instant;

use super::Gui;
use super::canvas::Canvas;
use super::jei::{self, Jei};
use super::menu::edit::Edit;
use super::recipe_book::{Book, Ghost, Reply};
use crate::home::{Do, panel::Panel};
use crate::inventory::{Inventory, Slot, Stack};
use ::game::action::Action as Act;
pub use ::game::menu::SlotRef;
use ::game::menu::{Container, ContainerInput, OUTSIDE, Port, UiAct, UiOut, recipe};
use sim::level::Level;
use sim::rules::rules;
use sim::uses::Menu;
use world::BlockId;
use crate::curio;
use world::blocks::reg;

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
            Tab::Items(i) => ["itemGroup.buildingBlocks", "itemGroup.coloredBlocks", "itemGroup.natural", "itemGroup.functional", "itemGroup.redstone", "itemGroup.tools", "itemGroup.combat", "itemGroup.foodAndDrink", "itemGroup.ingredients", "itemGroup.spawnEggs", "itemGroup.guns", "furniture.itemGroup"][i],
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

/// 这一下以后要本地做的。
pub enum Action {
    /// `vary` = 音调随机一点。
    Sound { name: &'static str, volume: f32, vary: bool },
    /// 按钮的咔哒声。
    Click,
    /// 机器面板上点了什么：交给权威一侧（画粒子的那一种在本地办）。
    Home(Do),
    /// 快捷栏上方的提示。
    Say(&'static str),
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
    /// 权威那边开着的容器的副本：格子、方块里的东西、结果。只看不改。
    pub c: Container,
    /// 切石机的列表是给哪种原料滚的。
    cut_for: Option<BlockId>,
    /// 铁砧的名字框、它对应的是哪一叠、那东西本来的名字。
    name: Edit,
    name_for: Slot,
    plain: String,
    /// 指令开的随身界面的标题。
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
    /// 一种摆法合得出好几样时，正开着那排可选的结果（Polymorph）。
    choosing: bool,
    /// 开着的是模组的菜单（`Menu::Mod`）：格子和界面（mod-menus design.md D3）。
    mod_menu: Option<Box<modmenu::ModMenu>>,
}

mod modmenu;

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
            c: Container::own(creative, curio::gun_fits),
            cut_for: None,
            name: Edit::new("", 50),
            name_for: None,
            plain: String::new(),
            label: String::new(),
            book: (!creative).then(|| Book::new(0, 2, books[0])),
            panel: None,
            gui: gui_size,
            worn: false,
            spare: None,
            books: books[0],
            choosing: false,
            mod_menu: None,
        };
        s.layout(gui_size);
        s
    }

    /// 打开一个方块的界面。
    pub fn block(menu: Menu, block: BlockId, lv: &Level, gui_size: (f32, f32), books: &[[bool; 2]; 4]) -> Self {
        let mut s = Self::open(true, Tab::Inventory, gui_size, books);
        s.creative = false;
        s.menu = Some(menu);
        s.c = Container::block(0, menu, block, &crate::hooks::shared(), curio::gun_fits);
        s.c.peek(lv);
        let k = match (menu, s.c.block) {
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
        s.mod_menu = modmenu::ModMenu::of_menu(menu, &s.c);
        s.layout(gui_size);
        s
    }

    /// /trashcan：一个 4 行的空箱子，关掉就没了。
    pub fn trash(&mut self, label: String) {
        self.label = label;
    }

    /// 模组方块实体的箱子界面（mod-item-blockentity design.md D7）、模组菜单：标题的翻译键（类型注册时给的）。不是模组方块实体时是 None。
    pub(crate) fn mod_title(&self) -> Option<&'static str> {
        if !matches!(self.menu, Some(Menu::Chest(..) | Menu::Mod(..))) {
            return None;
        }
        sim::block_entity::of_state(reg().default_of(self.c.block)?).map(|t| t.ty.title)
    }

    /// 箱子界面上半截有几排（格子数 ÷ 9）。
    pub(crate) fn chest_rows(&self) -> usize {
        self.c.bag.len() / 9
    }

    /// 抄一份权威那边现在的样子，重算名字框、配方书。界面上改了、权威那边要知道的（翻开饰品栏、名字、货架看哪面）在这里告诉它。
    pub fn update(&mut self, gui: &Gui, p: &mut Port) {
        self.refresh(p);
        let (worn, creative) = (self.curios(), self.creative);
        if self.menu.is_none() && (self.c.worn, self.c.creative) != (worn, creative) {
            self.ui(p, UiAct::View { creative, worn });
        }
        if let Some(back) = self.panel.as_ref().and_then(|p| p.ie()).filter(|ie| ie.shelf.is_some()).map(|ie| ie.backside)
            && self.c.device.as_ref().is_some_and(|d| d.backside != back)
        {
            self.send(p, Act::ContainerButtonClick { container_id: self.c.id, button_id: back as i32 });
        }
        if self.cut_for != self.c.pick_for {
            (self.cut_for, self.scroll) = (self.c.pick_for, 0.0);
        }
        self.choosing &= self.c.outs.len() > 1;
        if matches!(self.menu, Some(Menu::Anvil(_))) {
            let s = p.inv().craft[0];
            if self.name_for != s {
                self.name_for = s;
                self.plain = s.map_or(String::new(), |s| gui.item_name(s.id));
                self.name = Edit::new(&s.map_or(String::new(), |s| gui.stack_name(&s)), 50);
            }
            // AnvilScreen.onNameChanged：没起过名的和原来的名字一样就算没起
            let mut name = self.name.text();
            if s.is_none_or(|s| s.title == 0 && name == self.plain) {
                name.clear();
            }
            if name != self.c.name {
                self.send(p, Act::RenameItem { name });
            }
        }
        if let Some(name) = self.panel.as_ref().and_then(|p| p.ie()).and_then(|ie| ie.new_name()).filter(|n| sim::item::title_id(n) != self.c.title) {
            self.send(p, Act::RenameItem { name });
        }
        let n = self.c.grid_size();
        if let Some(b) = &mut self.book {
            b.update(gui, &p.inv().items, if b.kind == 0 { &p.inv().craft[..n] } else { &self.c.bag[..1] });
        }
    }

    /// 照权威那边现在的样子抄一份，面板也跟着抄。
    fn refresh(&mut self, p: &mut Port) {
        self.c.clone_from(&p.game().menu);
        let (c, panel) = (&mut self.c, &mut self.panel);
        p.look(|e, inv| {
            c.refresh(e, inv);
            if let Some(q) = panel {
                q.sync(e, inv);
            }
        });
    }

    /// 发一个动作，把结果抄回来：当场就看得到。
    pub fn send(&mut self, p: &mut Port, a: Act) {
        p.send(a);
        for o in p.take_out() {
            match o {
                UiOut::Sound { name, volume, vary } => self.actions.push(Action::Sound { name, volume, vary }),
                UiOut::Say(k) => self.actions.push(Action::Say(k)),
                UiOut::Ghost(id) => self.ghosts(p.inv(), id),
                UiOut::Mail(r) => {
                    if let Some(q) = &mut self.panel {
                        q.answer(r);
                    }
                }
                // 背包界面、按键自己收
                UiOut::Upgrade(_) | UiOut::Swing | UiOut::Switched(..) => {}
            }
        }
        self.c.clone_from(&p.game().menu);
    }

    pub fn ui(&mut self, p: &mut Port, a: UiAct) {
        self.send(p, Act::Ui(a));
    }

    fn sound(&mut self, name: &'static str) {
        self.actions.push(Action::Sound { name, volume: 0.5, vary: false });
    }

    /// 界面上第 `i` 格在容器里的编号。创造模式的物品页只有快捷栏在容器里；网格、摧毁格没有编号。
    fn num(&self, i: usize) -> Option<i16> {
        let r = self.slots.get(i)?.0;
        let at = if self.c.slots.get(i) == Some(&r) { Some(i) } else { self.c.slots.iter().position(|&s| s == r) };
        at.and_then(|k| i16::try_from(k).ok())
    }

    fn click(&mut self, p: &mut Port, i: usize, button_num: u8, input: ContainerInput) {
        if let Some(slot_num) = self.num(i) {
            self.send(p, Act::ContainerClick { container_id: self.c.id, slot_num, button_num, input });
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
    pub fn again(&mut self, p: &mut Port, shift: bool) -> bool {
        let Some(r) = self.book.as_ref().filter(|b| b.open).and_then(|b| b.again) else { return false };
        if let Reply::Place(r, max) = self.book.as_mut().unwrap().choose(r, shift) {
            self.place(p, r as u32, max);
        }
        self.actions.push(Action::Click);
        true
    }

    fn place(&mut self, p: &mut Port, recipe: u32, use_max_items: bool) {
        self.send(p, Act::PlaceRecipe { container_id: self.c.id, recipe, use_max_items });
    }

    /// 原料不够：配方书上显示红色虚影。
    fn ghosts(&mut self, inv: &Inventory, id: u32) {
        let (Some(r), true) = (recipe::by_id(id), self.book.is_some()) else { return };
        let (cook, n) = (r.cook > 0, self.c.grid_size());
        let list = |ids: &[BlockId]| ids.iter().map(|&i| Stack::new(i, 1)).collect::<Vec<_>>();
        let mut ghost = vec![Ghost { slot: if cook { SlotRef::Box(2) } else { SlotRef::Result }, items: vec![r.out] }];
        if cook {
            ghost.push(Ghost { slot: SlotRef::Box(0), items: list(&r.key[0]) });
            if self.get(inv, SlotRef::Box(1)).is_none() {
                ghost.push(Ghost { slot: SlotRef::Box(1), items: list(&rules().fuels()) });
            }
        } else {
            let w = if n == 9 { 3 } else { 2 };
            ghost.extend(recipe::spots(r, w, w).iter().map(|&(cell, k)| Ghost { slot: SlotRef::Craft(cell), items: list(&r.key[k]) }));
        }
        if let Some(b) = &mut self.book {
            b.ghost = ghost;
        }
    }

    pub fn station(&self) -> Station {
        match self.menu {
            None if !self.creative => Station::Craft(2),
            Some(Menu::Craft(_)) => Station::Craft(3),
            Some(Menu::Furnace(_)) => Station::Furnace(match self.c.block {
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
            Station::Furnace(_) => &self.c.bag[..1],
            Station::None => &[],
        };
        inv.items.iter().chain(own).copied().collect()
    }

    /// JEI 的 “+”：摆配方，或者往炉子里添燃料。
    pub fn jei_place(&mut self, p: &mut Port, what: jei::recipes::Place, max: bool) {
        if let Some(b) = &mut self.book {
            b.forget();
        }
        match what {
            jei::recipes::Place::Recipe(r) => {
                if let Some(id) = recipe::id_of(r) {
                    self.place(p, id, max);
                }
            }
            jei::recipes::Place::Fuel(item) => self.ui(p, UiAct::Fuel { item, max }),
        }
    }

    /// 鸡笼里有鸡：画在哪。
    pub fn hen(&self) -> Option<[f32; 4]> {
        let (l, t) = (self.left, self.top);
        (matches!(self.menu, Some(Menu::Cage(_))) && self.c.data[1] > 0).then_some([l + 108.0, t, l + 174.0, t + 62.0])
    }

    /// 方块自己的格子摆在哪（各个 Menu 类的 addSlot）和界面高度。
    fn block_slots(&self) -> (Vec<(SlotRef, f32, f32)>, f32) {
        let grid = |n: usize, w: usize, x: f32, y: f32, f: fn(usize) -> SlotRef| (0..n).map(move |k| (f(k), x + (k % w) as f32 * 18.0, y + (k / w) as f32 * 18.0)).collect::<Vec<_>>();
        use SlotRef::*;
        match self.menu {
            Some(Menu::Chest(..) | Menu::Ender(_)) => (grid(self.c.bag.len(), 9, 8.0, 18.0, Box), if self.c.shulker() { 167.0 } else { 114.0 + self.c.bag.len().div_ceil(9) as f32 * 18.0 }),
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

    pub fn layout(&mut self, gui: (f32, f32)) {
        self.gui = gui;
        self.arrange(gui);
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

    fn arrange(&mut self, gui: (f32, f32)) {
        if let Some(m) = &self.mod_menu {
            let (w, h, slots) = m.layout();
            (self.w, self.h, self.slots) = (w, h, slots);
            (self.left, self.top) = (((gui.0 - w) / 2.0).floor(), ((gui.1 - h) / 2.0).floor());
            return;
        }
        if self.menu.is_some() {
            let (w, h, mut v, [x0, y]) = match &self.panel {
                Some(p) => p.layout(),
                None => {
                    let (v, h) = self.block_slots();
                    (176.0, h, v, [8.0, if self.c.shulker() { 84.0 } else { h - 82.0 }])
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
    fn refresh_grid(&mut self, gui: &Gui) {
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
        let SlotRef::Grid(k) = r else { return self.c.get(inv, r) };
        let row = (self.scroll * self.rows() as f32 + 0.5) as usize;
        self.grid.get(k + row * 9).copied()
    }

    /// RackKeyHandler.mousePressed / AbstractContainerScreenHotMergeMixin：按着 Caps Lock、手上拿着东西、
    /// 这格（背包、箱子、木桶）里是能并上去的同一种（都热或都凉）、还没满。
    fn hot_target(&self, game: &::game::Game, r: SlotRef) -> bool {
        if !crate::kgrack::CAPS.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        let place = match (r, self.menu) {
            (SlotRef::Inv(_), None) => true,
            (SlotRef::Inv(_) | SlotRef::Box(_), Some(Menu::Chest(..))) => !self.c.shulker() && cabinet(self.c.block).is_none(),
            _ => false,
        };
        let (lv, inv) = (&game.lv, &game.inv);
        let (Some(c), Some(s)) = (inv.carried, self.get(inv, r)) else { return false };
        place && s.count < s.max() && sim::food::kg::hot_same(&lv.packs, lv.time, &s, &c)
    }

    fn ghost(&self, r: SlotRef) -> bool {
        self.c.ghost(r)
    }

    /// 这一格最多放几个（Slot.getMaxStackSize）。
    fn max_for(&self, r: SlotRef, s: &Stack) -> u8 {
        self.c.max_for(r, s)
    }

    /// 能不能往这一格放（Slot.mayPlace）。
    fn may_place(&self, r: SlotRef, id: BlockId) -> bool {
        self.c.may_place(r, id)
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
        if self.c.outs.len() < 2 || self.creative || self.hidden() || !matches!(self.menu, None | Some(Menu::Craft(_))) {
            return None;
        }
        let &(_, x, y) = self.slots.iter().find(|s| s.0 == SlotRef::Result)?;
        Some([self.left + x, self.top + y - 22.0, 16.0, 16.0])
    }

    /// 展开后的第 k 个。
    fn choice(&self, k: usize) -> [f32; 4] {
        let [x, y, ..] = self.choose_button().unwrap_or_default();
        let n = self.c.outs.len();
        let off = -25.0 * (n / 2) as f32 + if n % 2 == 0 { 13.0 } else { 0.0 };
        [x - 4.0 + off + 25.0 * k as f32, y - 26.0, 25.0, 25.0]
    }

    // ---------------- 点击逻辑（AbstractContainerMenu.doClick） ----------------

    /// 双击收拢。创造模式的物品页只收快捷栏里的，照原版在这里算。
    fn pickup_all(&mut self, p: &mut Port, i: usize) {
        if !self.on_items() {
            return self.click(p, i, 0, ContainerInput::PickupAll);
        }
        let Some(c) = p.inv().carried.filter(|_| self.get(p.inv(), self.slots[i].0).is_none()) else { return };
        let full = c.max();
        let mut have = c.count;
        for pass in 0..2 {
            for k in 0..self.slots.len() {
                let (SlotRef::Inv(_), Some(num)) = (self.slots[k].0, self.num(k)) else { continue };
                if have < full
                    && let Some(s) = self.get(p.inv(), self.slots[k].0)
                    && s.same(&c)
                    && (pass == 1 || s.count < full)
                {
                    let n = s.count.min(full - have);
                    have += n;
                    self.send(p, Act::SetCreativeModeSlot { slot_num: num, item: s.with(s.count - n) });
                }
            }
        }
        self.ui(p, UiAct::CreativeCarried(c.with(have)));
    }

    /// 创造模式的物品页（不是“生存模式物品栏”那一页）。
    fn on_items(&self) -> bool {
        self.creative && self.tab != Tab::Inventory
    }

    /// 创造模式网格、摧毁格的特殊点击（CreativeModeInventoryScreen.slotClicked）。返回 true = 已处理。
    fn creative_click(&mut self, p: &mut Port, slot: Option<usize>, button: u8, shift: bool, clone: bool) -> bool {
        if !self.creative {
            return false;
        }
        let Some(i) = slot else {
            self.throw_out(p, button);
            return true;
        };
        let now = p.inv().carried;
        let new = match self.slots[i].0 {
            SlotRef::Bin if shift => {
                self.ui(p, UiAct::CreativeClear);
                return true;
            }
            SlotRef::Bin => None,
            r @ SlotRef::Grid(_) => match (now, self.get(p.inv(), r)) {
                (None, s) if clone => s.and_then(|s| s.with(s.max())),
                _ if clone => return true,
                (Some(c), Some(s)) if c.same(&s) && button == 0 => c.with(if shift { c.max() } else { (c.count + 1).min(c.max()) }),
                (Some(c), _) if button != 0 => c.with(c.count - 1),
                (None, Some(s)) => s.with(if shift { s.max() } else { s.count }),
                _ => None,
            },
            _ => return false,
        };
        if new != now {
            self.ui(p, UiAct::CreativeCarried(new));
        }
        true
    }

    /// 点在界面外面：把手上的丢出去。
    fn throw_out(&mut self, p: &mut Port, button: u8) {
        self.send(p, Act::ContainerClick { container_id: self.c.id, slot_num: OUTSIDE, button_num: button, input: ContainerInput::Pickup });
    }

    /// 左右键点一格。
    fn pickup(&mut self, p: &mut Port, i: usize, button: u8) {
        let r = self.slots[i].0;
        if let (Some(Menu::Crafter(_)), SlotRef::Box(k)) = (self.menu, r) {
            // 合成器：点空格子 = 停用 / 启用（CrafterScreen.slotClicked）
            let off = self.c.data[0] >> k & 1 != 0;
            if self.c.bag[k].is_none() && (p.inv().carried.is_none() || off) {
                self.send(p, Act::ContainerSlotStateChanged { slot_id: k as i32, container_id: self.c.id, new_state: off });
                return self.sound("ui.button.click");
            }
        }
        if button == 0 && self.hot_target(p.game(), r) {
            if let Some(k) = self.num(i) {
                self.ui(p, UiAct::HotMerge(k));
            }
            return;
        }
        self.click(p, i, button, ContainerInput::Pickup);
    }

    /// 按着 Shift 点一格。
    fn quick_move(&mut self, p: &mut Port, i: usize) {
        if !self.on_items() {
            return self.click(p, i, 0, ContainerInput::QuickMove);
        }
        // 创造物品页：Shift 点快捷栏 = 清空该格
        if let (SlotRef::Inv(_), Some(slot_num)) = (self.slots[i].0, self.num(i)) {
            self.send(p, Act::SetCreativeModeSlot { slot_num, item: None });
        }
    }

    fn clone_slot(&mut self, p: &mut Port, i: usize) {
        if !self.creative || p.inv().carried.is_some() {
            return;
        }
        if !self.creative_click(p, Some(i), 2, false, true) {
            self.click(p, i, 2, ContainerInput::Clone);
        }
    }

    // ---------------- 鼠标 / 键盘（AbstractContainerScreen） ----------------

    /// button：0 左 1 右 2 中。
    pub fn mouse_down(&mut self, gui: &mut Gui, p: &mut Port, mx: f32, my: f32, button: u8, shift: bool) {
        if let Some(b) = &mut self.book {
            let reply = b.click(gui, (mx, my), button, shift);
            let mut used = !matches!(reply, Reply::Ignored);
            if matches!(reply, Reply::Clicked | Reply::Place(..)) {
                self.actions.push(Action::Click);
            }
            if let Reply::Place(r, max) = reply {
                self.place(p, r as u32, max);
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
                && let Some(k) = (0..self.c.outs.len()).find(|&k| on(self.choice(k)))
            {
                self.ui(p, UiAct::Choose(self.c.outs[k].id));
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
            self.ui(p, UiAct::Hidden(k));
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
        if let Some(q) = self.panel.as_mut().filter(|q| button == 0 || button == 1 && q.right_clicks()) {
            q.carrying = p.inv().carried.is_some();
            let mut todo = Vec::new();
            let hit = q.click(gui, mx - self.left, my - self.top, shift, button == 1, &mut todo);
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
        if let (Some(Menu::Cutter(_)), Some(s)) = (self.menu, p.inv().craft[0]) {
            let (x, y) = (mx - self.left, my - self.top);
            if (52.0..116.0).contains(&x) && (14.0..68.0).contains(&y) {
                let k = self.cut_first(s.id) + ((y - 14.0) / 18.0) as usize * 4 + ((x - 52.0) / 16.0) as usize;
                if k < rules().cut(s.id).len() {
                    self.send(p, Act::ContainerButtonClick { container_id: self.c.id, button_id: k as i32 });
                    self.sound("ui.stonecutter.select_recipe");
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
        // 幽灵格、蓝图产物格（IEContainerMenu.clicked、IESlot.BlueprintOutput）：按下就算，不等松开，也不能拖
        if let Some(i) = slot
            && self.ghost(self.slots[i].0)
        {
            let input = match button {
                2 => ContainerInput::Clone,
                _ if shift && self.c.bp_out(self.slots[i].0).is_some() => ContainerInput::QuickMove,
                _ => ContainerInput::Pickup,
            };
            self.click(p, i, button, input);
            (self.skip_release, self.double, self.last_click) = (true, false, None);
            return;
        }
        if let (Some(i), Some(b)) = (slot, &mut self.book)
            && matches!((self.slots[i].0, b.kind), (SlotRef::Craft(_) | SlotRef::Result, _) | (SlotRef::Box(_), 1..))
        {
            b.forget();
        }
        let now = Instant::now();
        self.double = self.last_click.is_some_and(|(t, s, b)| now.duration_since(t).as_millis() < 250 && s == slot && b == button);
        self.last_click = Some((now, slot, button));
        if p.inv().carried.is_none() {
            let clone = button == 2 && self.creative;
            if clone {
                if !self.creative_click(p, if out { None } else { slot }, button, shift, clone)
                    && let Some(i) = slot
                {
                    self.clone_slot(p, i);
                }
            } else if out {
                // THROW（手上空，服务端不处理）；创造模式的特殊格照样先看，按着 Shift 而且鼠标下有格子时照旧快速移动
                if !self.creative_click(p, None, button, shift, false)
                    && shift
                    && let Some(i) = slot
                {
                    self.quick_move(p, i);
                }
            } else {
                self.click_at(p, slot, button, shift);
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

    pub fn mouse_move(&mut self, port: &mut Port, mx: f32, my: f32, _shift: bool) {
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
        let Some(q) = &self.quick else { return };
        let Some(i) = self.hovered(mx, my) else { return };
        if !q.set.contains(&i) && self.c.drags(port.inv(), self.slots[i].0, q.kind, q.set.len()) {
            self.quick.as_mut().unwrap().set.push(i);
        }
    }

    pub fn mouse_up(&mut self, gui: &Gui, port: &mut Port, mx: f32, my: f32, button: u8, shift: bool) {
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
        let slot = self.hovered(mx, my);
        let out = self.outside(mx, my);
        if self.double && button == 0 && slot.is_some() && self.quick.as_ref().is_none_or(|q| q.set.len() <= 1) {
            self.double = false;
            self.quick = None;
            self.skip_release = false;
            let i = slot.unwrap();
            if !matches!(self.slots[i].0, SlotRef::Grid(_)) {
                self.pickup_all(port, i);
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
            if let ([i], 0) = (&q.set[..], q.kind)
                && self.hot_target(port.game(), self.slots[*i].0)
            {
                return self.pickup(port, *i, 0);
            }
            // 三段：开始、每一格、结束。低两位是哪一段，再高两位是哪个键
            let mut step = |sc: &mut Self, at: Option<usize>, phase: u8| {
                let slot_num = match at {
                    Some(i) => sc.num(i),
                    None => Some(OUTSIDE),
                };
                if let Some(slot_num) = slot_num {
                    sc.send(port, Act::ContainerClick { container_id: sc.c.id, slot_num, button_num: phase | q.kind << 2, input: ContainerInput::QuickCraft });
                }
            };
            step(self, None, 0);
            q.set.iter().for_each(|&i| step(self, Some(i), 1));
            step(self, None, 2);
            return;
        }
        if port.inv().carried.is_some() {
            let tgt = if out { None } else { slot };
            if tgt.is_none() && !out {
                return;
            }
            if button == 2 && self.creative {
                if let Some(i) = tgt {
                    self.clone_slot(port, i);
                }
            } else {
                self.click_at(port, tgt, button, shift);
            }
        }
    }

    /// 点一格（原版 `slotClicked(slot, index, button, PICKUP 或 QUICK_MOVE)`）：创造模式的特殊格先看，按着 Shift 是快速移动，
    /// 否则拿起 / 放下；`tgt` 是 None 时是往界面外扔。鼠标点（`mouse_down` / `mouse_up`）和模组（`click_slot`）共用。
    fn click_at(&mut self, p: &mut Port, tgt: Option<usize>, button: u8, shift: bool) {
        if self.creative_click(p, tgt, button, shift, false) {
            return;
        }
        match tgt {
            None => self.throw_out(p, button),
            // 只看不能拿的格子只有直接按下才算
            Some(i) if self.ghost(self.slots[i].0) => {}
            Some(i) if shift => self.quick_move(p, i),
            Some(i) => self.pickup(p, i, button),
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

    /// 滚轮；返回界面自己用掉了没有（照 `Screen.mouseScrolled` 的返回值，mod-client-ui D5：面板、切石机配方列表、
    /// 创造模式物品网格能滚的算用掉）。
    pub fn wheel(&mut self, _mx: f32, _my: f32, dy: f32) -> bool {
        if let Some(p) = &mut self.panel {
            let mut todo = Vec::new();
            p.wheel(dy, &mut todo);
            self.actions.extend(todo.into_iter().map(Action::Home));
            return true;
        }
        if let (Some(Menu::Cutter(_)), Some(id)) = (self.menu, self.c.pick_for) {
            let rows = self.cut_rows(id);
            if rows > 0 {
                self.scroll = (self.scroll - dy / rows as f32).clamp(0.0, 1.0);
            }
            return rows > 0;
        }
        if !self.creative || self.tab == Tab::Inventory {
            return false;
        }
        let rows = self.rows();
        if rows == 0 {
            return false;
        }
        self.scroll = (self.scroll - dy / rows as f32).clamp(0.0, 1.0);
        true
    }

    /// 数字键 / F / Q。返回 true = 用掉了这个键。
    pub fn key_slot(&mut self, p: &mut Port, mx: f32, my: f32, key: SlotKey, ctrl: bool) -> bool {
        let Some(i) = self.hovered(mx, my) else { return false };
        if p.inv().carried.is_some() {
            return false;
        }
        if let r @ SlotRef::Grid(_) = self.slots[i].0 {
            let Some(s) = self.get(p.inv(), r) else { return true };
            match key {
                SlotKey::Hotbar(k) => self.send(p, Act::SetCreativeModeSlot { slot_num: 36 + k as i16, item: s.with(s.max()) }),
                SlotKey::Offhand => {}
                // 负数 = 丢出去
                SlotKey::Drop => self.send(p, Act::SetCreativeModeSlot { slot_num: -1, item: s.with(if ctrl { s.max() } else { 1 }) }),
            }
            return true;
        }
        match key {
            SlotKey::Hotbar(k) => self.click(p, i, k as u8, ContainerInput::Swap),
            SlotKey::Offhand => self.click(p, i, 40, ContainerInput::Swap),
            SlotKey::Drop => self.click(p, i, ctrl as u8, ContainerInput::Throw),
        }
        true
    }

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

    /// 关掉界面：手上的和合成格里的放回物品栏，放不下就丢出（在权威一侧办）。
    pub fn close(&mut self, p: &mut Port) {
        self.close_mod_menu();
        self.send(p, Act::ContainerClose { container_id: self.c.id });
    }

    // ---------------- 画 ----------------

    pub fn draw(&mut self, gui: &mut Gui, cv: &mut Canvas, game: &::game::Game, jei: &mut Jei, preview: &mut dyn FnMut(&mut Gui, &mut Canvas, [f32; 4], f32, (f32, f32))) {
        let inv = &game.inv;
        let (gw, gh) = gui.size;
        let (mx, my) = gui.mouse;
        self.layout((gw, gh));
        self.refresh_grid(gui);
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
                && self.c.data[0] >> b & 1 != 0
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
                    _ => c.max(),
                };
                let n = (per as u32 + have as u32).min(self.max_for(r, &c) as u32) as u8;
                remainder -= n as i32 - have as i32;
                cv.fill(px, py, px + 16.0, py + 16.0, 0x80FF_FFFF);
                gui.item(cv, Stack { count: n, ..c }, px, py, 0.0);
                continue;
            }
            match s {
                Some(s) => {
                    gui.item(cv, s, px, py, 0.0);
                    // 按着 Caps Lock 时能并上去的格子描个边（hot_food_merge_border）
                    if self.hot_target(game, r)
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
        self.draw_mod_menu_above(gui, cv);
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
        for k in 0..if self.choosing { self.c.outs.len() } else { 0 } {
            let [x, y, w, h] = self.choice(k);
            let on = mx >= x && my >= y && mx < x + w && my < y + h;
            let o = self.c.outs[k];
            let now = self.c.result.is_some_and(|r| r.id == o.id);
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
            item_tooltip(gui, cv, &s, &lines, mx, my);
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
        if self.mod_menu.is_some() {
            return self.draw_mod_menu(gui, cv);
        }
        let furnace = if ["blast_furnace", "smoker"].contains(&self.c.block) { self.c.block } else { "furnace" };
        let (tex, title) = match menu {
            Menu::Chest(_, b) => match self.c.block {
                _ if self.c.shulker() => ("shulker_box", "container.shulkerBox"),
                "barrel" => ("generic_54", "container.barrel"),
                _ if b.is_some() => ("generic_54", "container.chestDouble"),
                n if cabinet(n).is_some() => ("generic_54", cabinet(n).unwrap()),
                _ if let Some(t) = self.mod_title() => ("generic_54", t),
                _ => ("generic_54", "container.chest"),
            },
            Menu::Ender(_) => ("generic_54", "container.enderchest"),
            Menu::Furnace(_) => (furnace, ["container.furnace", "container.blast_furnace", "container.smoker"][["furnace", "blast_furnace", "smoker"].iter().position(|x| *x == furnace).unwrap_or(0)]),
            Menu::Craft(_) => ("crafting_table", "container.crafting"),
            Menu::Cutter(_) => ("stonecutter", "container.stonecutter"),
            Menu::Hopper(_) => ("hopper", "container.hopper"),
            Menu::Dispenser(_) => ("dispenser", if self.c.block == "dropper" { "container.dropper" } else { "container.dispenser" }),
            Menu::Crafter(_) => ("crafter", "container.crafter"),
            Menu::Cage(_) => ("chicken_cage", "farm.gui.chicken_cage"),
            Menu::Print(_) | Menu::Device(_) | Menu::Computer(_) | Menu::Paint(_) | Menu::Name(_) | Menu::Pack(_) | Menu::Text(_) | Menu::Config(_) | Menu::Cc(..) | Menu::Mod(..) => return,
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
                let [lit, total, cook, need] = self.c.data.map(|v| v as f32);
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
                let n = if self.c.powered { "container/crafter/powered_redstone" } else { "container/crafter/unpowered_redstone" };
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
                if (inv.craft[0].is_some() || inv.craft[1].is_some()) && self.c.result.is_none()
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
                if self.c.data[1] > 0 {
                    if let Some((_, _, r)) = gui.hen {
                        cv.blit(r, l + 108.0, t, 66.0, 62.0);
                    }
                    let (food, full) = (self.c.data[0] as u32, sim::farm::CHICKEN_FULL as u32);
                    let key = ["empty", "hungry", "normal", "full"][super::hunger_band(food, full)];
                    let s = gui.tr(&format!("farm.gui.hunger_{key}"));
                    gui.text(cv, &s, l + 8.0, t + 50.0, super::hunger_color(food, full), true);
                }
            }
            Menu::Cutter(_) => {
                let list = self.c.pick_for.map_or(&[][..], |id| rules().cut(id));
                let (rows, first) = self.c.pick_for.map_or((0, 0), |id| (self.cut_rows(id), self.cut_first(id)));
                if let Some(r) = gui.sprite(if rows > 0 { "container/stonecutter/scroller" } else { "container/stonecutter/scroller_disabled" }) {
                    cv.blit(r, l + 119.0, t + 15.0 + (41.0 * self.scroll).floor(), 12.0, 15.0);
                }
                for (k, s) in list.iter().enumerate().skip(first).take(12) {
                    let (x, y) = (l + 52.0 + ((k - first) % 4) as f32 * 16.0, t + 14.0 + ((k - first) / 4) as f32 * 18.0);
                    let over = mx >= x && my >= y && mx < x + 16.0 && my < y + 18.0;
                    let n = if self.c.pick == Some(k) { "recipe_selected" } else if over { "recipe_highlighted" } else { "recipe" };
                    if let Some(r) = gui.sprite(&format!("container/stonecutter/{n}")) {
                        cv.blit(r, x, y + 1.0, 16.0, 18.0);
                    }
                    gui.item(cv, *s, x, y + 2.0, 0.0);
                }
            }
            _ => {}
        }
        let name = match () {
            _ if self.c.title != 0 => sim::item::title_text(self.c.title).to_string(),
            _ if !self.label.is_empty() => self.label.clone(),
            _ if !self.c.label.is_empty() => self.c.label.clone(),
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
        gui.text(cv, &own, l + 8.0, t + self.h - if self.c.shulker() { 95.0 } else { 94.0 }, 0xFF40_4040, false);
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
    let words = |k: &str, a: &[String]| gui.words_of(k, a);
    let own = if package { None } else { sim::components::name(s, &words) };
    let color = own.as_ref().and_then(|n| n.1).map_or(0xFFFF_FFFFu32, |c| 0xFF00_0000 | c);
    let name = if own.is_some() { gui.stack_name(s) } else { gui.item_name(s.id) };
    let mut lines = vec![(if s.title != 0 && !package { format!("§o{name}") } else { name }, color)];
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
    // 模组物品的 appendHoverText：名字下面、耐久上面（mod-item-actions design.md D6）
    for l in sim::item_use::hover_text(s, gui.shift) {
        use sim::item_use::HoverString::{Literal, Translatable};
        let text = match l.text {
            Literal(t) => t,
            Translatable(k, args) => gui.fill(&k, &args.iter().map(String::as_str).collect::<Vec<_>>()),
        };
        lines.push((text, l.color));
    }
    for (text, color, italic) in sim::components::tooltip(s, &words) {
        lines.push((if italic { format!("§o{text}") } else { text }, 0xFF00_0000 | color));
    }
    // 石墨电极的耐久登记成一半（见 sim::tech::arcfurnace），显示照原版的 96000
    let k =if s.name() == "graphite_electrode" { 2 } else { 1 };
    if s.damage > 0 {
        let t = gui.tr("item.durability").replacen("%s", &((s.durability() - s.damage) as u32 * k).to_string(), 1).replacen("%s", &(s.durability() as u32 * k).to_string(), 1);
        lines.push((t, 0xFFFF_FFFF));
    }
    match s.name() {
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

/// 给模组的容器界面接口用的（mod-client-ui D5，实现在 `gui/modscreen.rs`）。
impl Screen {
    pub(crate) fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// 测试用：界面里显示 `r` 这一格的是第几格（`ContainerScreen` 的编号）。
    #[cfg(test)]
    pub fn test_slot_of(&self, r: SlotRef) -> Option<usize> {
        self.slots.iter().position(|s| s.0 == r)
    }

    /// 测试用：界面里各格依次显示的是哪一格。
    #[cfg(test)]
    pub fn test_slots(&self) -> Vec<SlotRef> {
        self.slots.iter().map(|s| s.0).collect()
    }

    /// 测试用：第 i 格中心在界面上的位置（GUI 像素，鼠标用的坐标）。
    #[cfg(test)]
    pub fn test_slot_center(&self, i: usize) -> (f32, f32) {
        let (_, x, y) = self.slots[i];
        (self.left + x + 8.0, self.top + y + 8.0)
    }

    pub(super) fn slot_ref(&self, i: usize) -> Option<SlotRef> {
        self.slots.get(i).map(|s| s.0)
    }

    pub(super) fn slot_under(&self, mx: f32, my: f32) -> Option<usize> {
        self.hovered(mx, my)
    }

    /// 第 i 格的纵坐标（从界面上沿往下量）。
    pub(super) fn slot_y(&self, i: usize) -> f32 {
        self.slots.get(i).map_or(0.0, |s| s.2)
    }

    pub(super) fn slot_stack(&self, inv: &Inventory, i: usize) -> Slot {
        self.slots.get(i).and_then(|s| self.get(inv, s.0))
    }

    pub(super) fn slot_max(&self, i: usize, s: &Stack) -> u8 {
        self.slots.get(i).map_or(0, |r| self.max_for(r.0, s))
    }

    pub(super) fn slot_may_place(&self, i: usize, id: BlockId) -> bool {
        self.slots.get(i).is_some_and(|s| self.may_place(s.0, id))
    }

    /// 模组不该碰的格子：创造模式的物品网格、摧毁格；还有原版没有的只看不能拿的格子（合成器的结果、
    /// 设备面板关掉的格子、有面板时的结果格）。
    pub(super) fn slot_ignored(&self, i: usize) -> bool {
        self.slots.get(i).is_none_or(|s| {
            matches!(s.0, SlotRef::Grid(_) | SlotRef::Bin | SlotRef::Show) || self.ghost(s.0) || (s.0 == SlotRef::Result && self.panel.is_some())
        })
    }

    /// 模组点第 i 格（`button` 0 左 1 右，照 `AbstractContainerMenu.clicked` 的 `buttonNum`）：和鼠标点这一格一样。
    pub fn click_slot(&mut self, p: &mut Port, i: usize, button: u8, shift: bool) {
        if i < self.slots.len() {
            self.click_at(p, Some(i), button, shift);
        }
    }

    /// 取消这一次右键拖的"松手才平分"（照鼠标手势模组 `GuiContainerHandler.disableRMBDraggingFunctionality`：
    /// 总是跳过下一次松开；正在右键拖就停掉）。返回停掉了没有。
    pub(super) fn disable_rmb_drag(&mut self) -> bool {
        self.skip_release = true;
        if self.quick.as_ref().is_some_and(|q| q.button == 1) {
            self.quick = None;
            return true;
        }
        false
    }
}

/// 提示框（TooltipRenderUtil）：鼠标右上 12 像素，越界往左 / 往上挪；背景九宫格平铺、边框九宫格拉伸。
pub fn tooltip(gui: &mut Gui, cv: &mut Canvas, lines: &[(String, u32)], mx: f32, my: f32, item: bool) {
    tooltip_with(gui, cv, lines, &[], mx, my, item);
}

/// 物品提示框：先发收集事件（模组追加组件，mod-client-ui D6），再画。返回内容区 [x, y, 宽, 高]。
pub fn item_tooltip(gui: &mut Gui, cv: &mut Canvas, stack: &Stack, lines: &[(String, u32)], mx: f32, my: f32) -> Option<[f32; 4]> {
    let comps = gui.gather_tooltip(stack);
    tooltip_with(gui, cv, lines, &comps, mx, my, true)
}

/// 带模组组件的提示框（mod-client-ui D6）：组件按先后排在文字行下面；返回内容区 [x, y, 宽, 高]，没有行时 None。
pub fn tooltip_with(gui: &mut Gui, cv: &mut Canvas, lines: &[(String, u32)], comps: &[Box<dyn modapi::client::ClientTooltipComponent>], mx: f32, my: f32, item: bool) -> Option<[f32; 4]> {
    if lines.is_empty() {
        return None;
    }
    let mut w = lines.iter().map(|(s, _)| colored(s.strip_prefix("§o").unwrap_or(s), 0).iter().map(|(t, _)| gui.text_width(t)).sum::<f32>()).fold(0.0, f32::max);
    let mut h = lines.len() as f32 * 10.0 - 2.0;
    if item && lines.len() > 1 {
        h += 2.0;
    }
    // 模组组件（D6）：宽取最宽的，高加上各组件的高；只有一行文字时那行后面的 2 也算进来（总项数不再是 1）
    if !comps.is_empty() {
        for c in comps {
            w = w.max(c.width(&mut super::modgfx::ModGfx::new(gui, cv)) as f32);
            h += c.height() as f32;
        }
        if lines.len() == 1 {
            h += 2.0;
        }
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
    for c in comps {
        c.render(&mut super::modgfx::ModGfx::new(gui, cv), x as i32, yy as i32);
        yy += c.height() as f32;
    }
    Some([x, y, w, h])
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

#[cfg(test)]
mod tests {
    use super::*;
    use ::game::menu::recipe::forge;

    fn own() -> (Screen, Inventory) {
        (Screen::open(false, Tab::Inventory, (640.0, 360.0), &[[false; 2]; 4]), Inventory::default())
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
        s.c.outs = vec![Stack::named("stone", 1).unwrap(), Stack::named("dirt", 1).unwrap()];
        s.c.grid_was = Some(inv.craft[..4].to_vec());
        s.c.calc(&inv);
        assert_eq!(s.c.result.unwrap().name(), "stone");
        s.c.chosen = s.c.outs.get(1).map(|o| o.id);
        s.c.calc(&inv);
        assert_eq!(s.c.result.unwrap().name(), "dirt");
        let [x, y, ..] = s.choose_button().unwrap();
        let [a, b, ..] = s.choice(0);
        assert_eq!((a - x, b - y), (-4.0 - 25.0 + 13.0, -26.0));
        inv.craft[0] = Stack::named("oak_log", 1);
        s.c.calc(&inv);
        assert!(s.c.outs.len() == 1 && s.choose_button().is_none());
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
