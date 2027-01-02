//! 物品栏界面（原版交互参考 第 9、10 章）：生存的 InventoryScreen、创造的 CreativeModeInventoryScreen。
//! 鼠标和键盘怎么算成点击照 AbstractContainerScreen；点一下东西怎么动在权威一侧（`game::menu`），这里只发动作，
//! 手里那份容器的副本（`c`）用来画、用来判断能不能放。创造模式的物品页照原版在这里算，发改格子的动作。
//! 方块的界面（箱子、熔炉、工作台、切石机、漏斗、发射器、合成器、铁砧）也在这里。
//! 物品页、顺序照原版 CreativeModeTabs（导出在 blocks.bin 里）。没有的：已保存的快捷栏页。配方书在 recipe_book.rs。

use std::time::Instant;

use super::Gui;
use super::canvas::Canvas;
use super::menu::edit::Edit;
use super::recipe_book::{Book, Ghost, Reply};
use crate::home::{Do, panel::Panel};
use crate::inventory::{Inventory, Slot, Stack};
use ::game::action::Action as Act;
pub use ::game::menu::SlotRef;
use ::game::menu::{Container, ContainerInput, OUTSIDE, Port, UiAct, UiOut, recipe};
use sim::level::Level;
use sim::rules::WorldRules;
use sim::uses::Menu;
use world::BlockId;
use modapi::client::menu::MenuClick;
use modapi::client::overlay::Station;
use modapi::client::side_panel::{PanelAction, PanelView, SidePanel};
use sim::hooks::{Hooks, SlotTable};
use std::sync::Arc;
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
/// 老模组没装时它的页是空的，不画。
fn order() -> &'static [usize] {
    static O: std::sync::LazyLock<Vec<usize>> = std::sync::LazyLock::new(|| (0..reg().tabs.len()).filter(|&i| i < PER_PAGE || !reg().tabs[i].is_empty()).collect());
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
    /// 模组自己注册的页（`Builder::creative_tab`），排在 `world::tech` 的页后面，标题和图标在 `mod_tabs` 里。
    fn own(self) -> Option<&'static world::blocks::ModTab> {
        let Tab::Items(i) = self else { return None };
        reg().mod_tabs.iter().find(|t| t.index == i)
    }
    fn key(self) -> &'static str {
        if let Some(t) = self.own() {
            return &t.title;
        }
        match self {
            Tab::Items(i) if i >= world::tech::FIRST_TAB => world::tech::tabs()[i - world::tech::FIRST_TAB].0,
            Tab::Items(i) => ["itemGroup.buildingBlocks", "itemGroup.coloredBlocks", "itemGroup.natural", "itemGroup.functional", "itemGroup.redstone", "itemGroup.tools", "itemGroup.combat", "itemGroup.foodAndDrink", "itemGroup.ingredients", "itemGroup.spawnEggs"][i],
            Tab::Search => "itemGroup.search",
            Tab::Inventory => "itemGroup.inventory",
        }
    }
    /// 页签上画的物品（CreativeModeTabs）。
    fn icon(self) -> Option<BlockId> {
        if let Some(t) = self.own() {
            return Some(t.icon);
        }
        let n = match self {
            Tab::Items(i) if i >= world::tech::FIRST_TAB => world::tech::tabs()[i - world::tech::FIRST_TAB].3,
            Tab::Items(i) => ["bricks", "cyan_wool", "grass_block", "oak_sign", "redstone", "diamond_pickaxe", "diamond_sword", "golden_apple", "iron_ingot", "pig_spawn_egg"][i],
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
    /// 附魔书：材料页每种附魔一本最高级的，搜索页每一级一本（`CreativeModeTabs.generateEnchantmentBookTypes…`）。
    fn stacks(self, enchantments: &sim::enchantment::Enchantments) -> Vec<Stack> {
        let book = reg().item(sim::enchantment::ENCHANTED_BOOK);
        let books = |e: &Arc<sim::enchantment::Enchantment>| {
            let lowest = if self == Tab::Search { 1 } else { e.max_level };
            (lowest..=e.max_level).filter_map(|l| sim::enchantment::create_book(&e.id, l)).collect::<Vec<_>>()
        };
        self.items()
            .into_iter()
            .flat_map(|id| {
                if Some(id) == book {
                    enchantments.iter().flat_map(books).collect()
                } else if sim::item::name(id) == "blueprint" {
                    sim::tech::workbench::categories().into_iter().filter_map(sim::tech::workbench::blueprint).collect()
                } else {
                    sim::item_behavior::of(id).and_then(|b| b.creative_stacks(id)).unwrap_or_else(|| vec![Stack::new(id, 1)])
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
    /// 换一种的按钮声。
    UiSound(&'static str),
    /// 机器面板上点了什么：交给权威一侧（画粒子的那一种在本地办）。
    Home(Do),
    /// 快捷栏上方的提示。
    Say(&'static str),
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
    pub(crate) left: f32,
    pub(crate) top: f32,
    slots: Vec<(SlotRef, f32, f32)>,
    scroll: f32,
    pub search: String,
    /// 现在这一页显示的物品，和它是按哪一页、哪个搜索词算的。
    grid: Vec<Stack>,
    grid_for: Option<(Tab, String)>,
    /// 算这一页时登记了的附魔。
    grid_enchantments: Arc<sim::enchantment::Enchantments>,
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
    /// 上一次发出去的名字（铁砧、木箱）：连着别的服务器时自己这份容器里没有，只能自己记。
    renamed: Option<String>,
    /// 指令开的随身界面的标题。
    label: String,
    /// 配方书：背包、工作台、熔炉类才有。
    pub book: Option<Book>,
    /// 家具的机器：格子以外的东西。
    pub panel: Option<Panel>,
    gui: (f32, f32),
    /// 旁边那块模组的面板开着（CuriosScreen）。
    pub worn: bool,
    /// 从哪里找面板、加的格子。
    hooks: Arc<Hooks>,
    /// 从创造物品栏翻过来的：留着配方书，翻回去时换回来。
    spare: Option<Option<Book>>,
    books: [bool; 2],
    /// 开着的是模组的菜单（`Menu::Mod`）：格子和界面（mod-menus design.md D3）。
    mod_menu: Option<Box<modmenu::ModMenu>>,
    /// 旁边列着的状态效果最右到哪（上次画的时候）；没列是 None。
    effects_right: Option<f32>,
}

mod modmenu;

impl Screen {
    pub fn open(creative: bool, tab: Tab, gui_size: (f32, f32), books: &[[bool; 2]; 4]) -> Self {
        Self::open_with(crate::hooks::shared(), creative, tab, gui_size, books)
    }

    /// 同 [`open`](Self::open)，面板和加的格子从 `hooks` 找。
    pub fn open_with(hooks: Arc<Hooks>, creative: bool, tab: Tab, gui_size: (f32, f32), books: &[[bool; 2]; 4]) -> Self {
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
            grid_enchantments: Default::default(),
            quick: None,
            skip_release: false,
            last_click: None,
            double: false,
            scrolling: false,
            pressed_tab: None,
            page: tab.page().unwrap_or(0),
            actions: Vec::new(),
            menu: None,
            c: Container::own(creative, &SlotTable::of(&hooks)),
            cut_for: None,
            name: Edit::new("", 50),
            name_for: None,
            plain: String::new(),
            renamed: None,
            label: String::new(),
            book: (!creative).then(|| Book::new(0, 2, books[0], WorldRules::default())),
            panel: None,
            gui: gui_size,
            worn: false,
            hooks,
            spare: None,
            books: books[0],
            mod_menu: None,
            effects_right: None,
        };
        s.layout(gui_size);
        s
    }

    /// 打开一个方块的界面。
    pub fn block(menu: Menu, block: BlockId, lv: &Level, gui_size: (f32, f32), books: &[[bool; 2]; 4]) -> Self {
        let mut s = Self::open(true, Tab::Inventory, gui_size, books);
        s.creative = false;
        s.menu = Some(menu);
        s.c = Container::block(0, menu, block, &crate::hooks::shared());
        s.c.recipes.clone_from(&lv.recipes);
        s.c.peek(lv);
        let k = match (menu, s.c.block) {
            (Menu::Craft(_), _) => Some(0),
            (Menu::Furnace(_), "blast_furnace") => Some(2),
            (Menu::Furnace(_), "smoker") => Some(3),
            (Menu::Furnace(_), _) => Some(1),
            _ => None,
        };
        s.book = k.map(|k| Book::new(k, 3, books[k], s.c.recipes.clone()));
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

    /// 服务端随界面发来的标题，翻译好的（FTB 的垃圾桶、工作台）。
    pub(crate) fn given_title(&self, tr: sim::text::Tr) -> Option<String> {
        self.c.label.as_ref().map(|t| t.render(tr))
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

    /// 开着物品栏时模式变了：换成另一种，重新开（`CreativeModeInventoryScreen.containerTick`、`InventoryScreen.containerTick`）。
    /// 鼠标上拿着的不动，停在哪一页记着。旁边模组的面板开着时是模组的界面，不换，关上以后再换。
    fn follow_mode(&mut self, creative: bool) {
        if self.menu.is_some() || self.worn || self.creative == creative {
            return;
        }
        if let Some(b) = &self.book {
            self.books = [b.open, b.filter];
        }
        let actions = std::mem::take(&mut self.actions);
        *self = Self { actions, ..Self::open_with(self.hooks.clone(), creative, self.tab, self.gui, &[self.books; 4]) };
    }

    /// 抄一份权威那边现在的样子，重算名字框、配方书。界面上改了、权威那边要知道的（打开旁边的面板、名字、货架看哪面）在这里告诉它。
    pub fn update(&mut self, gui: &Gui, p: &mut Port) {
        self.follow_mode(p.game().player.mode == sim::player::GameMode::Creative);
        self.refresh(p);
        let (worn, creative) = (self.side().is_some(), self.creative);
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
        if matches!(self.menu, Some(Menu::Anvil(_))) {
            let s = p.inv().craft[0].clone();
            if self.name_for != s {
                self.name_for = s.clone();
                self.plain = s.clone().map_or(String::new(), |s| gui.stack_name(&sim::components::unnamed(&s)));
                self.name = Edit::new(&s.clone().map_or(String::new(), |s| gui.stack_name(&s)), 50);
            }
            // AnvilScreen.onNameChanged：空着的不发；没起过名的和原来的名字一样就算没起
            if let Some(s) = s {
                let mut name = self.name.text();
                if s.title.is_empty() && name == self.plain {
                    name.clear();
                }
                self.rename(p, name);
            }
        }
        if let Some(name) = self.panel.as_ref().and_then(|p| p.ie()).and_then(|ie| ie.new_name()) {
            self.rename(p, name);
        }
        self.update_book(gui, p.inv());
    }

    fn update_book(&mut self, gui: &Gui, inv: &Inventory) {
        let n = self.c.grid_size();
        if let Some(b) = &mut self.book {
            b.update(gui, &inv.items, if b.kind == 0 { &inv.craft[..n] } else { &self.c.bag[..1] });
        }
    }

    /// 换表后旧的配方下标和还没结束的点击手势都失效。
    fn sync_recipes(&mut self, menu: &Container) -> bool {
        if self.c.recipes.same(&menu.recipes) {
            return false;
        }
        self.c.recipes.clone_from(&menu.recipes);
        if let Some(b) = &mut self.book {
            b.set_recipes(&menu.recipes);
        }
        if let Some(Some(b)) = &mut self.spare {
            b.set_recipes(&menu.recipes);
        }
        if matches!(self.menu, Some(Menu::Cutter(_))) {
            self.c.pick = menu.pick;
            self.c.pick_for = menu.pick_for;
            self.c.result.clone_from(&menu.result);
            self.cut_for = menu.pick_for;
            self.scroll = 0.0;
        }
        self.skip_release |= self.quick.is_some() || self.scrolling || self.pressed_tab.is_some() || self.double;
        self.quick = None;
        self.last_click = None;
        self.double = false;
        self.scrolling = false;
        self.pressed_tab = None;
        true
    }

    /// 照权威那边现在的样子抄一份，面板也跟着抄。
    fn refresh(&mut self, p: &mut Port) {
        self.sync_recipes(&p.game().menu);
        self.c.clone_from(&p.game().menu);
        let (c, panel) = (&mut self.c, &mut self.panel);
        p.look(|e, inv| {
            c.refresh(e, inv);
            if let Some(q) = panel {
                q.sync(e, inv, &c.enchantments);
            }
        });
    }

    /// 名字和上次发的不一样才发（`AnvilMenu.setItemName`）。
    fn rename(&mut self, p: &mut Port, name: String) {
        if self.renamed.as_ref() != Some(&name) {
            self.renamed = Some(name.clone());
            self.send(p, Act::RenameItem { name });
        }
    }

    /// 发一个动作，把结果抄回来：当场就看得到。
    pub fn send(&mut self, p: &mut Port, a: Act) {
        p.send(a);
        self.sync_recipes(&p.game().menu);
        for o in p.take_out() {
            self.out(p.inv(), o);
        }
        self.c.clone_from(&p.game().menu);
    }

    /// 动作办完要界面做的一件事。
    pub fn out(&mut self, inv: &Inventory, o: UiOut) {
        match o {
            UiOut::Sound { name, volume, vary } => self.actions.push(Action::Sound { name, volume, vary }),
            UiOut::Say(k) => self.actions.push(Action::Say(k)),
            UiOut::Ghost(id) => self.ghosts(inv, id),
            // 按键自己收
            UiOut::Swing => {}
        }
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
        if let Some(r) = self.mod_menu_typing() {
            return Some(r);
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
        self.sync_recipes(&p.game().menu);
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
        let (Some(r), true) = (recipe::lookup(&self.c.recipes.book, id), self.book.is_some()) else { return };
        let (cook, n) = (r.cook > 0, self.c.grid_size());
        let list = |ids: &[BlockId]| ids.iter().map(|&i| Stack::new(i, 1)).collect::<Vec<_>>();
        let mut ghost = vec![Ghost { slot: if cook { SlotRef::Box(2) } else { SlotRef::Result }, items: vec![r.out.clone()] }];
        if cook {
            ghost.push(Ghost { slot: SlotRef::Box(0), items: list(&r.key[0]) });
            if self.get(inv, SlotRef::Box(1)).is_none() {
                let fuels = self.c.recipes.fuels();
                if !fuels.is_empty() {
                    ghost.push(Ghost { slot: SlotRef::Box(1), items: list(&fuels) });
                }
            }
        } else {
            let w = if n == 9 { 3 } else { 2 };
            ghost.extend(recipe::spots(r, w, w).iter().map(|&(cell, k)| Ghost { slot: SlotRef::Craft(cell), items: list(&r.key[k]) }));
        }
        if let Some(b) = &mut self.book {
            ghost.retain(|g| !g.items.is_empty());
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

    /// 进度箭头在哪、点了看哪几类配方（照 JEI 的 `addRecipeClickArea`）。
    pub fn arrow(&self) -> Option<([f32; 4], Vec<&'static str>)> {
        if self.hidden() {
            return None;
        }
        let ([x, y, w, h], l) = match (self.station(), self.menu) {
            (Station::Craft(2), _) => ([137.0, 29.0, 10.0, 13.0], vec!["crafting"]),
            (Station::Craft(_), _) => ([88.0, 32.0, 28.0, 23.0], vec!["crafting"]),
            (Station::Furnace(u), _) => ([78.0, 32.0, 28.0, 23.0], vec![u, match u { "blasting" => "blasting_fuel", "smoking" => "smoking_fuel", _ => "smelting_fuel" }]),
            (_, Some(Menu::Anvil(_))) => ([102.0, 48.0, 22.0, 15.0], vec!["anvil"]),
            _ => return None,
        };
        Some(([self.left + x, self.top + y, w, h], l))
    }

    /// 界面左右边到哪（连同配方书）：两边空出来的地方给盖在上面的那几层。
    pub fn bounds(&self) -> (f32, f32) {
        let r = self.left + self.w + if self.panel.is_some() { 25.0 } else { 0.0 };
        // 状态效果占的地方也让开（JEI 的 InventoryEffectRendererGuiHandler）
        let (l, r) = (self.left, self.effects_right.map_or(r, |e| r.max(e)));
        match &self.book {
            Some(b) if b.open => {
                let x = Book::origin(self.gui).0;
                (l.min(x - 32.0), r.max(x + 149.0))
            }
            _ => (self.side().map_or(l, |p| l.min(l + p.area()[0] as f32)), r),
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
        inv.items.iter().chain(own).cloned().collect()
    }

    /// 配方查看的 “+”：把基础表的配方或特殊配方的料摆好。
    pub fn place_recipe(&mut self, p: &mut Port, r: &'static sim::rules::Recipe, max: bool) {
        let Some(id) = recipe::id_of(r) else {
            if let Some(b) = &mut self.book {
                b.forget();
            }
            return;
        };
        let base = WorldRules::default();
        let current = &p.game().menu.recipes;
        let id = if let Some(offset) = (id as usize).checked_sub(base.book.len()) {
            let Ok(id) = u32::try_from(current.book.len() + offset) else { return };
            id
        } else if current.same(&base) {
            id
        } else {
            return;
        };
        self.place_world_recipe(p, id, max);
    }

    /// 配方查看的 “+”：按当前世界配方表的编号摆料。
    pub fn place_world_recipe(&mut self, p: &mut Port, id: u32, max: bool) {
        self.sync_recipes(&p.game().menu);
        if let Some(b) = &mut self.book {
            b.forget();
        }
        self.place(p, id, max);
    }

    /// 配方查看的 “+”：往炉子里添燃料。
    pub fn add_fuel(&mut self, p: &mut Port, item: BlockId, max: bool) {
        if let Some(b) = &mut self.book {
            b.forget();
        }
        self.ui(p, UiAct::Fuel { item, max });
    }

    /// 界面里站着的动物：画在哪、哪一种、一格几像素。
    pub fn portrait(&self) -> Option<([f32; 4], sim::mob::Kind, f32)> {
        self.mod_portrait()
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

    /// 模组登记的旁边那块面板，不管开没开。
    fn any_side(&self) -> Option<&dyn SidePanel> {
        modapi::client::ClientContent::of(&self.hooks).side_panel()
    }

    /// 旁边的面板，现在看得见才有（配方书打开时让位）。
    fn side(&self) -> Option<&dyn SidePanel> {
        let open = self.worn && self.menu.is_none() && !self.creative && !self.book.as_ref().is_some_and(|b| b.open);
        self.any_side().filter(|_| open)
    }

    /// 面板开着时这个键关掉界面。
    pub fn side_closes(&self, key: &modapi::client::key::KeyInput) -> bool {
        self.worn && self.any_side().is_some_and(|p| p.closes(key))
    }

    /// 打开 / 关上旁边的面板。创造模式的物品栏翻到生存那一面，关上再翻回来。
    pub fn wear(&mut self, on: bool) {
        if on == self.worn || self.menu.is_some() || self.any_side().is_none() {
            return;
        }
        self.worn = on;
        if on {
            if self.creative {
                self.creative = false;
                self.spare = Some(self.book.replace(Book::new(0, 2, self.books, self.c.recipes.clone())));
            }
            if let Some(b) = self.book.as_mut().filter(|b| b.open) {
                b.set_open(false);
            }
        } else if let Some(b) = self.spare.take() {
            (self.creative, self.tab, self.book) = (true, Tab::Inventory, b);
        }
        self.layout(self.gui);
    }

    /// 面板的开关按钮（CuriosButton，左上角）。
    fn side_button(&self) -> Option<[f32; 4]> {
        if self.menu.is_some() || self.creative && self.tab != Tab::Inventory || self.hidden() {
            return None;
        }
        let [x, y, w, h] = self.any_side()?.button(self.creative).map(|v| v as f32);
        Some([self.left + x, self.top + y, w, h])
    }

    /// 给面板看的样子。
    fn side_view<'a>(&self, inv: &'a Inventory, mouse: (f32, f32)) -> PanelView<'a> {
        PanelView { left: self.left as i32, top: self.top as i32, mouse, slots: &inv.extra }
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
            (self.left, self.top) = (((gui.0 - w) / 2.0).floor(), ((gui.1 - h) / 2.0).floor());
            for k in 0..27 {
                v.push((SlotRef::Inv(k + 9), x0 + (k % 9) as f32 * 18.0, y + (k / 9) as f32 * 18.0));
            }
            for k in 0..9 {
                v.push((SlotRef::Inv(k), x0 + k as f32 * 18.0, y + 58.0));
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
            } else if let Some(side) = self.side() {
                (0..SlotTable::of(&self.hooks).len()).for_each(|k| {
                    let (x, y) = side.slot_at(k);
                    v.push((SlotRef::Extra(k), x as f32, y as f32));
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
        let same = Arc::ptr_eq(&self.grid_enchantments, &gui.enchantments);
        if same && self.grid_for.as_ref().is_some_and(|(t, q)| *t == self.tab && *q == self.search) {
            return;
        }
        if self.grid_for.is_some() {
            self.scroll = 0.0;
        }
        self.grid_enchantments = gui.enchantments.clone();
        self.grid = self.tab.stacks(&gui.enchantments);
        let q = self.search.trim().to_lowercase();
        if self.tab == Tab::Search && !q.is_empty() {
            // 原版搜的是整个提示框（`SessionSearchTrees.updateCreativeTooltips`）：带组件的（附魔书）和按内容起名字的（药水）在这里看它的每一行
            let lines = |s: &Stack| (!s.comps.is_empty() || sim::item_behavior::name(s).is_some()) && stack_lines(gui, s).iter().any(|l| l.0.to_lowercase().contains(&q));
            self.grid.retain(|s| gui.item_name(s.id).to_lowercase().contains(&q) || reg().item_of(s.id).is_some_and(|i| i.name.contains(&q)) || lines(s));
        }
        self.grid_for = Some((self.tab, self.search.clone()));
    }

    fn rows(&self) -> usize {
        self.grid.len().div_ceil(9).saturating_sub(5)
    }

    fn get(&self, inv: &Inventory, r: SlotRef) -> Slot {
        let SlotRef::Grid(k) = r else { return self.c.get(inv, r) };
        let row = (self.scroll * self.rows() as f32 + 0.5) as usize;
        self.grid.get(k + row * 9).cloned()
    }

    fn ghost(&self, r: SlotRef) -> bool {
        self.c.ghost(r)
    }

    /// 这一格最多放几个（Slot.getMaxStackSize）。
    fn max_for(&self, r: SlotRef, s: &Stack) -> u8 {
        self.c.max_for(r, s)
    }

    /// 能不能往这一格放（Slot.mayPlace）。
    fn may_place(&self, r: SlotRef, s: &Stack) -> bool {
        self.c.may_place(r, s)
    }

    /// 一格的中心（界面像素），试玩时照它点。
    pub fn center_of(&self, r: SlotRef) -> Option<(f32, f32)> {
        self.slots.iter().find(|s| s.0 == r && s.1 > -1000.0).map(|&(_, x, y)| (self.left + x + 8.0, self.top + y + 8.0))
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
        if let Some([x0, y0, w, h]) = self.side().map(|p| p.area().map(|v| v as f32))
            && (x0..x0 + w).contains(&x)
            && (y0..y0 + h).contains(&y)
        {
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

    /// 合成格能合出的几样，给模组用（`ContainerScreen::crafting_results`）。
    pub(crate) fn crafting_results(&self) -> Option<modapi::client::CraftingResults> {
        if self.creative || self.hidden() || !matches!(self.menu, None | Some(Menu::Craft(_))) {
            return None;
        }
        let &(_, x, y) = self.slots.iter().find(|s| s.0 == SlotRef::Result)?;
        let now = self.c.result.clone().map(|r| r.id);
        Some(modapi::client::CraftingResults {
            x: (self.left + x) as i32,
            y: (self.top + y) as i32,
            selected: self.c.outs.iter().position(|o| Some(o.id) == now),
            list: self.c.outs.clone(),
        })
    }

    pub(super) fn select_crafting_result(&mut self, p: &mut Port, i: usize) {
        if let Some(o) = self.crafting_results().and_then(|r| r.list.get(i).cloned()) {
            self.ui(p, UiAct::Choose(o.id));
        }
    }

    pub(super) fn play_down_sound(&mut self) {
        self.actions.push(Action::Click);
    }

    // ---------------- 点击逻辑（AbstractContainerMenu.doClick） ----------------

    /// 双击收拢。创造模式的物品页只收快捷栏里的，照原版在这里算。
    fn pickup_all(&mut self, p: &mut Port, i: usize) {
        if !self.on_items() {
            return self.click(p, i, 0, ContainerInput::PickupAll);
        }
        let Some(c) = p.inv().carried.clone().filter(|_| self.get(p.inv(), self.slots[i].0).is_none()) else { return };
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

    /// 这一格的东西整个藏起了提示框（`ItemStack.getTooltipLines`）；创造模式的物品网格里照画。
    fn untold(&self, inv: &Inventory, i: usize) -> bool {
        let r = self.slots[i].0;
        !matches!(r, SlotRef::Grid(_)) && self.get(inv, r).is_some_and(|s| sim::components::hides_tooltip(&s))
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
        let now = p.inv().carried.clone();
        let new = match self.slots[i].0 {
            SlotRef::Bin if shift => {
                self.ui(p, UiAct::CreativeClear);
                return true;
            }
            SlotRef::Bin => None,
            r @ SlotRef::Grid(_) => match (now.clone(), self.get(p.inv(), r)) {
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
        if !infinite(p) || p.inv().carried.is_some() {
            return;
        }
        if !self.creative_click(p, Some(i), 2, false, true) {
            self.click(p, i, 2, ContainerInput::Clone);
        }
    }

    // ---------------- 鼠标 / 键盘（AbstractContainerScreen） ----------------

    /// button：0 左 1 右 2 中。
    pub fn mouse_down(&mut self, gui: &mut Gui, p: &mut Port, mx: f32, my: f32, button: u8, shift: bool) {
        if self.sync_recipes(&p.game().menu) {
            self.update_book(gui, p.inv());
        }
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
        let side = match self.side_button().is_some_and(on) {
            true => Some(PanelAction::Toggle),
            false => self.side().and_then(|s| s.mouse_pressed(mx - self.left, my - self.top)),
        };
        if button == 0
            && let Some(a) = side
        {
            match a {
                PanelAction::Toggle => self.wear(!self.worn),
                PanelAction::ToggleVisible(k) => self.ui(p, UiAct::Hidden(k)),
            }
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
        match self.mod_menu_clicked(mx, my, button) {
            MenuClick::Pass => {}
            click => {
                let press = match click {
                    MenuClick::Button(id) => Some((id, Action::Click)),
                    MenuClick::ButtonWith(id, name) => Some((id, Action::UiSound(name))),
                    MenuClick::Pass | MenuClick::Handled => None,
                };
                if let Some((button_id, sound)) = press {
                    self.send(p, Act::ContainerButtonClick { container_id: self.c.id, button_id });
                    self.actions.push(sound);
                }
                (self.skip_release, self.double, self.last_click) = (true, false, None);
                return;
            }
        }
        if let Some(q) = self.panel.as_mut().filter(|q| button == 0 || button == 1 && q.right_clicks()) {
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
        if let (Some(Menu::Cutter(_)), Some(s)) = (self.menu, p.inv().craft[0].clone()) {
            let (x, y) = (mx - self.left, my - self.top);
            if (52.0..116.0).contains(&x) && (14.0..68.0).contains(&y) {
                let k = self.cut_first(s.id) + ((y - 14.0) / 18.0) as usize * 4 + ((x - 52.0) / 16.0) as usize;
                if k < self.c.recipes.cut(s.id).len() {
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
        self.skip_release = false;
        let now = Instant::now();
        self.double = self.last_click.is_some_and(|(t, s, b)| now.duration_since(t).as_millis() < 250 && s == slot && b == button);
        self.last_click = Some((now, slot, button));
        // 不能复制时中键不点格子；正拖着时按下什么都不点，等松开时取消（`isQuickCrafting`）
        if button == 2 && !infinite(p) || self.quick.is_some() {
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
        if p.inv().carried.is_none() {
            let clone = button == 2 && infinite(p);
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
                2 if infinite(p) => 2,
                _ => 9,
            };
            if kind != 9 {
                self.quick = Some(Quick { button, kind, set: Vec::new() });
            }
        }
    }

    pub fn mouse_move(&mut self, port: &mut Port, mx: f32, my: f32, _shift: bool) {
        self.sync_recipes(&port.game().menu);
        let (left, top) = (self.left, self.top);
        if let Some(p) = &mut self.panel {
            let mut todo = Vec::new();
            if p.drag_ie(mx - left, my - top, &mut todo) {
                self.actions.extend(todo.into_iter().map(Action::Home));
                return;
            }
        }
        if self.mod_menu_dragged(mx, my) {
            return;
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
        self.sync_recipes(&port.game().menu);
        if self.panel.as_mut().is_some_and(|p| p.release()) {
            self.skip_release = false;
            return;
        }
        self.mod_menu_released();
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
        if let Some(i) = slot
            && self.double
            && button == 0
            && self.quick.as_ref().is_none_or(|q| q.set.len() <= 1)
            && self.c.double_clicks(self.slots[i].0)
        {
            self.double = false;
            self.quick = None;
            self.skip_release = false;
            if !matches!(self.slots[i].0, SlotRef::Grid(_)) {
                self.pickup_all(port, i);
            }
            return;
        }
        if let Some(q) = &self.quick
            && q.button != button
        {
            // 不拖了，原来那个键松开时也不算
            (self.quick, self.skip_release) = (None, true);
            return;
        }
        if self.skip_release {
            self.skip_release = false;
            return;
        }
        if let Some(q) = self.quick.take()
            && !q.set.is_empty()
        {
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
            // 中键这时是 CLONE，手上有东西就什么也不做
            if button != 2 {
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
        self.c.recipes.cut(id).len().div_ceil(4).saturating_sub(3)
    }

    fn cut_first(&self, id: BlockId) -> usize {
        (self.scroll * self.cut_rows(id) as f32 + 0.5) as usize * 4
    }

    /// 滚轮；返回界面自己用掉了没有（照 `Screen.mouseScrolled` 的返回值，mod-client-ui D5：面板、切石机配方列表、
    /// 创造模式物品网格能滚的、模组自己画的界面说用掉了的算用掉）。
    pub fn wheel(&mut self, mx: f32, my: f32, dy: f32) -> bool {
        if self.mod_menu_scrolled(mx, my, dy) {
            return true;
        }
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

    /// 旁边列不列状态效果：背包和创造物品栏，右边放得下时（`showsActiveEffects`）。
    pub fn shows_effects(&self) -> bool {
        self.menu.is_none() && super::effects::fits(self.left + self.w + 2.0, self.gui.0)
    }

    pub fn draw(&mut self, gui: &mut Gui, cv: &mut Canvas, game: &::game::Game, preview: &mut dyn FnMut(&mut Gui, &mut Canvas, [f32; 4], f32, (f32, f32))) {
        let inv = &game.inv;
        if self.sync_recipes(&game.menu) {
            self.update_book(gui, inv);
        }
        let (gw, gh) = gui.size;
        let (mx, my) = gui.mouse;
        self.layout((gw, gh));
        self.refresh_grid(gui);
        cv.gradient(0.0, 0.0, gw, gh, 0xC010_1010, 0xD010_1010);
        let effects = match self.shows_effects() {
            true => super::effects::rows(gui, &game.player.vitals.effects, self.left + self.w + 2.0, self.top, game.lv.tick.rate()),
            false => Vec::new(),
        };
        self.effects_right = super::effects::right(&effects);
        // 盖在上面的几层（jei-mod D1）：先画，鼠标的说明最后画；整个盖住时容器界面不用画
        let overlays = modapi::client::ClientContent::of(&game.lv.hooks).overlays();
        let at = super::overlay::Pointer { mouse: (mx, my), shift: gui.shift, ctrl: gui.ctrl };
        let view = super::overlay::view(self, inv, game.player.mode == sim::player::GameMode::Creative, at);
        for mut o in overlays.iter() {
            let g = &mut super::modgfx::ModGfx::new(gui, cv);
            o.layout(g, &view, &super::overlay::Source(game.menu.recipes.clone()));
            o.render(g, &view);
            if o.covers_screen() {
                o.render_tooltip(g, &view);
                return;
            }
        }
        super::effects::draw(gui, cv, &effects);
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
            if let Some(side) = self.side() {
                side.render(&mut super::modgfx::ModGfx::new(gui, cv), &self.side_view(inv, (mx, my)));
            }
        }
        if let (Some([x, y, w, h]), Some(side)) = (self.side_button(), self.any_side()) {
            let on = mx >= x && my >= y && mx < x + w && my < y + h;
            side.render_button(&mut super::modgfx::ModGfx::new(gui, cv), x as i32, y as i32, on);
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

        let hovered = self.hovered(mx, my);
        if let Some(i) = hovered
            && let Some(r) = gui.sprite("container/slot_highlight_back")
        {
            let (_, x, y) = self.slots[i];
            cv.blit(r, l + x - 4.0, t + y - 4.0, 24.0, 24.0);
        }
        let quick_set: Vec<usize> = self.quick.as_ref().map(|q| q.set.clone()).unwrap_or_default();
        let mut remainder = inv.carried.clone().map(|c| c.count as i32).unwrap_or(0);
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
                && let (Some(c), Some(q)) = (inv.carried.clone(), &self.quick)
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
                    if let SlotRef::Extra(k) = r
                        && let Some(side) = self.side()
                    {
                        side.render_slot_icon(&mut super::modgfx::ModGfx::new(gui, cv), &inv.extra, k, px as i32, py as i32);
                    }
                    if let Some(n) = self.mod_slot_icon(r) {
                        use modapi::client::GuiGraphics;
                        super::modgfx::ModGfx::new(gui, cv).blit_sprite(n, px as i32, py as i32, 16, 16, 0xFFFF_FFFF);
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
        let side_tip = self.side().and_then(|side| {
            let (g, v) = (&mut super::modgfx::ModGfx::new(gui, cv), self.side_view(inv, (mx, my)));
            side.render_over(g, &v);
            let empty = hovered.map(|i| self.slots[i].0).filter(|&r| self.get(inv, r).is_none());
            side.tooltip(g, &v, if let Some(SlotRef::Extra(k)) = empty { Some(k) } else { None })
        });
        // 手上拿的
        if let Some(c) = inv.carried.clone() {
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
        } else if let Some(s) = side_tip {
            tooltip(gui, cv, &[(s, 0xFFFF_FFFF)], mx, my, true);
        } else if hovered.is_some_and(|i| self.untold(inv, i)) {
            // 什么都不画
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
            any_tooltip(gui, cv, &s, &lines, mx, my);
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
        if let Some(lines) = super::effects::tip(&effects, (mx, my)) {
            tooltip(gui, cv, &lines, mx, my, true);
        }
        for mut o in overlays.iter() {
            o.render_tooltip(&mut super::modgfx::ModGfx::new(gui, cv), &view);
        }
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
            return self.draw_mod_menu(gui, cv, inv);
        }
        let furnace = if ["blast_furnace", "smoker"].contains(&self.c.block) { self.c.block } else { "furnace" };
        let (tex, title) = match menu {
            Menu::Chest(_, b) => match self.c.block {
                _ if self.c.shulker() => ("shulker_box", "container.shulkerBox"),
                "barrel" => ("generic_54", "container.barrel"),
                _ if b.is_some() => ("generic_54", "container.chestDouble"),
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
            Menu::Device(_) | Menu::Config(_) | Menu::Mod(..) | Menu::Entity(..) | Menu::Block(..) => return,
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
            Menu::Cutter(_) => {
                let list = self.c.pick_for.map_or(&[][..], |id| self.c.recipes.cut(id));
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
                    gui.item(cv, s.clone(), x, y + 2.0, 0.0);
                }
            }
            _ => {}
        }
        let name = match () {
            _ if !self.c.title.is_empty() => self.c.title.as_str().to_string(),
            _ if !self.label.is_empty() => self.label.clone(),
            _ => self.given_title(&|key, args| crate::commands::fill(gui.tr(key), args)).unwrap_or_else(|| gui.tr(title)),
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

#[derive(Clone, Copy)]
pub enum SlotKey {
    Hotbar(usize),
    Offhand,
    Drop,
}

/// 能不能用中键复制（`hasInfiniteMaterials`）：看玩家的模式，开着箱子也一样，不看开的是哪种物品栏。
fn infinite(p: &Port) -> bool {
    p.game().player.mode == sim::player::GameMode::Creative
}

/// 一叠东西的提示：名字、耐久、烟花配方……
pub fn stack_lines(gui: &Gui, s: &Stack) -> Vec<(String, u32)> {
    let words = |k: &str, a: &[String]| gui.words_of(k, a);
    let own = sim::components::name(s, &words);
    let color = gui.name_color(s);
    let name = if own.is_some() { gui.stack_name(s) } else { gui.item_name(s.id) };
    let mut lines = vec![(if s.title.is_empty() { name } else { format!("§o{name}") }, color)];
    // SurveyResultItem.getName：金色
    if s.name() == "survey_result" && s.title.is_empty() {
        lines[0].1 = 0xFFFF_AA00;
    }
    // ProjectorItem.getName：金色；选了多方块是“投影仪：名字”
    if s.name() == "projector" && s.title.is_empty() {
        if let Some(n) = crate::projector::name(gui, s) {
            lines[0].0 = n;
        }
        lines[0].1 = 0xFFFF_AA00;
    }
    // 模组物品的 appendHoverText：名字下面、耐久上面（mod-item-actions design.md D6）
    for l in sim::item_use::hover_text(s, gui.shift) {
        use sim::item_use::{HoverArg, HoverString::{Literal, Translatable, With}};
        let text = match l.text {
            Literal(t) => t,
            Translatable(k, args) => gui.fill(&k, &args.iter().map(String::as_str).collect::<Vec<_>>()),
            With(k, args) => {
                fn arg(gui: &Gui, a: &HoverArg) -> String {
                    match a {
                        HoverArg::With(key, list) => {
                            let list: Vec<String> = list.iter().map(|a| arg(gui, a)).collect();
                            gui.fill(key, &list.iter().map(String::as_str).collect::<Vec<_>>())
                        }
                        HoverArg::Key { before, key, after } => format!("{before}{}{after}", gui.tr(key)),
                        HoverArg::Nested(key, x) => gui.fill(key, &[x]),
                        HoverArg::Joined(list) => list.iter().map(|a| arg(gui, a)).collect(),
                    }
                }
                let args: Vec<String> = args.iter().map(|a| arg(gui, a)).collect();
                gui.fill(&k, &args.iter().map(String::as_str).collect::<Vec<_>>())
            }
        };
        // 一条翻译里换行的拆成几行，斜体接着用
        let style = if text.starts_with("§o") { "§o" } else { "" };
        lines.extend(text[style.len()..].split('\n').map(|t| (format!("{style}{t}"), l.color)));
    }
    lines.extend(sim::components::bees_tooltip(s, &words).map(|(text, color)| (text, 0xFF00_0000 | color)));
    for t in sim::enchantment::tooltip(s, &gui.enchantments) {
        let (text, color) = crate::component::shown(t, &words);
        // 整行斜的，画的地方只认开头的 §o
        lines.push((text.strip_prefix("§r").unwrap_or(&text).to_string(), color));
    }
    for (text, color, italic) in sim::components::tooltip(s, gui.attack_speed, &gui.enchantments, &words) {
        lines.push((if italic { format!("§o{text}") } else { text }, 0xFF00_0000 | color));
    }
    // 石墨电极的耐久登记成一半（见 sim::tech::arcfurnace），显示照原版的 96000
    let k =if s.name() == "graphite_electrode" { 2 } else { 1 };
    if s.damaged() {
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
        "oil_can" => match s.tech() {
            Some(sim::tech::ItemData::Fluid(t)) if !t.is_empty() => {
                lines.push((format!("{}: {}/8000mB", crate::home::ie::fluid_title(gui, t.fluid), t.amount), 0xFFAA_AAAA));
            }
            _ => lines.push((gui.tr("gui.immersivepetroleum.empty"), 0xFFFF_FFFF)),
        },
        // SurveyResultItem.appendHoverText（名字金色见上）
        "survey_result" => {
            use sim::tech::reservoir::Survey;
            const DARK: u32 = 0xFF55_5555;
            let d = match s.tech() {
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
                    lines.push((gui.fill("desc.immersivepetroleum.info.survey_result.amount", &[&amt, &percentage.to_string()]), DARK));
                    lines.push((gui.fill("desc.immersivepetroleum.info.survey_result.expected", &[&expected.to_string()]), DARK));
                    (*x, *z)
                }
            };
            lines.push((gui.tr("desc.immersivepetroleum.flavour.surveytool.location").replacen("%d", &x.to_string(), 1).replacen("%d", &z.to_string(), 1), DARK));
        }
        // CoresampleItem.appendHoverText（getCoresampleInfo，灰色；产量、饱和度深灰）
        "coresample" => {
            if let Some(d) = s.tech() {
                lines.extend(crate::coresample::lines(gui, d, gui.time, 0xFFAA_AAAA));
            }
        }
        // LogicCircuitBoardItem.appendHoverText：指令一行
        "logic_circuit" => {
            if let Some(sim::tech::ItemData::Circuit(i)) = s.tech() {
                lines.push((crate::home::circuit::instr_text(gui, &i), 0xFFFF_FFFF));
            }
        }
        // StripCurtainBlock.appendHoverText：带颜色的才写（FontUtils.withAppendColoredColour）
        "strip_curtain" => {
            if let Some(sim::tech::ItemData::Colour(c)) = s.tech() {
                lines.push((format!("{}§#{c:06x}#{c:06x}", gui.tr("desc.immersiveengineering.info.colour")), 0xFFFF_FFFF));
            }
        }
        // GraphiteElectrodeItem.appendHoverText
        "graphite_electrode" => {
            let f = 1.0 - s.damage as f32 / s.durability().max(1) as f32;
            lines.push((gui.tr("desc.immersiveengineering.info.electrodeIntegrity").replacen("%s", &format!("{:.2}", 100.0 * f), 1), 0xFFAA_AAAA));
        }
        "firework_rocket" => {
            let f = s.firework();
            lines.push((format!("{} {}", gui.tr("item.minecraft.firework_rocket.flight"), f.flight), 0xFFAA_AAAA));
            f.bursts.iter().for_each(|b| burst_lines(gui, b, &mut lines));
        }
        "firework_star" if s.tag != 0 => s.firework().bursts.iter().for_each(|b| burst_lines(gui, b, &mut lines)),
        // MapId.addToTooltip：结果格里还没建新图的不写编号
        _ if s.tag != 0 && sim::map::is_map(s) => {
            let id = sim::rules::map_id(s.tag);
            if !s.pending_map() {
                lines.push((format!("#{id}"), 0xFFAA_AAAA));
            }
            if s.tag & sim::rules::LOCK != 0 || gui.locked_maps.contains(&id) {
                lines.push((gui.tr("filled_map.locked"), 0xFFAA_AAAA));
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
    let hooks = gui.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
    if let Some(p) = modapi::client::ClientContent::of(&hooks).side_panel() {
        let t = SlotTable::of(&hooks);
        lines.extend(p.item_lines(&|k| gui.tr(k), &t, &|k| ::game::extra::fits(&t, k, s.id)));
    }
    lines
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

    pub(super) fn slot_may_place(&self, i: usize, s: &Stack) -> bool {
        self.slots.get(i).is_some_and(|r| self.may_place(r.0, s))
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
/// 整个藏起来的不画（`ItemStack.getTooltipLines` 给空的）。
pub fn item_tooltip(gui: &mut Gui, cv: &mut Canvas, stack: &Stack, lines: &[(String, u32)], mx: f32, my: f32) -> Option<[f32; 4]> {
    if sim::components::hides_tooltip(stack) { None } else { any_tooltip(gui, cv, stack, lines, mx, my) }
}

/// 藏起来的也画：创造模式的物品网格（`TooltipFlag.isCreative`）。
fn any_tooltip(gui: &mut Gui, cv: &mut Canvas, stack: &Stack, lines: &[(String, u32)], mx: f32, my: f32) -> Option<[f32; 4]> {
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
            Some('k' | 'l' | 'm' | 'n' | 'o') => (color, 1),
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
mod scenario_enchantments;

#[cfg(test)]
mod tests {
    use super::*;
    use ::game::menu::recipe::forge;

    fn own() -> (Screen, Inventory) {
        (Screen::open(false, Tab::Inventory, (640.0, 360.0), &[[false; 2]; 4]), Inventory::default())
    }

    /// 装了带自己物品页的模组：翻到第 2 页、点开它那一页都画得出来，页名和图标是模组给的。
    #[test]
    fn mod_tab_opens_on_the_second_page() {
        let m = modlist::ALL.iter().find(|m| m.id == "farmersdelight").expect("模组名单里有 farmersdelight");
        crate::testkit::with_mods(concat!(module_path!(), "::mod_tab_opens_on_the_second_page"), &[m], || {
            let mut game = ::game::Game::new(glam::DVec3::new(0.5, 64.0, 0.5), sim::player::GameMode::Creative);
            let mut w = crate::testkit::Flat::default();
            let mut gui = Gui::new(None, None, "zh_cn");
            gui.size = (640.0, 360.0);
            let mut sc = Screen::open(true, Tab::Inventory, gui.size, &[[false; 2]; 4]);
            let tab = &reg().mod_tabs[0];
            assert_eq!((Tab::pages(), tab.index >= PER_PAGE), (2, true), "前提：模组的页在第 2 页");
            let draw = |sc: &mut Screen, gui: &mut Gui, game: &::game::Game| {
                let mut cv = Canvas::new(1.0, gui.atlas.white);
                sc.draw(gui, &mut cv, game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
            };
            draw(&mut sc, &mut gui, &game);
            let (l, t) = (sc.left, sc.top);
            // 右上角的「>」，再点模组那一页的页签（测试的注册表里还有 world::tech 的几页，排在它前面）
            for (x, y) in [(l + 185.0, t - 40.0), (l + Tab::Items(tab.index).tab_x() + 13.0, t - 14.0)] {
                gui.mouse = (x, y);
                let mut p = Port::new(&mut game, &mut w);
                sc.mouse_down(&mut gui, &mut p, x, y, 0, false);
                sc.mouse_up(&gui, &mut p, x, y, 0, false);
                draw(&mut sc, &mut gui, &game);
            }
            assert_eq!((sc.page, sc.tab), (1, Tab::Items(tab.index)), "应翻到第 2 页、打开模组那一页");
            assert_eq!((sc.tab.key(), sc.tab.icon()), (tab.title.as_str(), Some(tab.icon)), "页名和图标应是模组给的");
        });
    }

    /// 开着物品栏时换模式，下一次更新就换成另一种，鼠标上拿着的还在（26.3 两个界面的 `containerTick`）。
    #[test]
    fn own_screen_follows_the_mode() {
        use sim::player::GameMode::{self, *};
        let mut game = ::game::Game::new(glam::DVec3::new(0.5, 64.0, 0.5), Creative);
        let mut w = crate::testkit::Flat::default();
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = (640.0, 360.0);
        game.open_own();
        let mut sc = Screen::open(true, Tab::Search, gui.size, &[[true, false]; 4]);
        sc.search = "stone".into();
        game.inv.carried = Stack::named("stone", 3);
        let mut go = |sc: &mut Screen, mode: GameMode| {
            game.player.set_mode(mode);
            sc.update(&gui, &mut Port::new(&mut game, &mut w));
            assert_eq!(game.inv.carried, Stack::named("stone", 3), "{mode:?}");
            (sc.creative, sc.c.creative, sc.book.as_ref().map(|b| b.open), sc.w)
        };
        const CREATIVE: (bool, bool, Option<bool>, f32) = (true, true, None, 195.0);
        const SURVIVAL: (bool, bool, Option<bool>, f32) = (false, false, Some(true), 176.0);
        assert_eq!(go(&mut sc, Creative), CREATIVE);
        assert_eq!(sc.search, "stone", "模式没变的不重开");
        for mode in [Survival, Spectator] {
            assert_eq!(go(&mut sc, mode), SURVIVAL, "{mode:?}");
            assert_eq!(go(&mut sc, Creative), CREATIVE, "从 {mode:?} 换回来");
            assert_eq!((sc.tab, sc.search.as_str()), (Tab::Search, ""), "还在那一页，搜的字清掉");
        }
        // 方块的界面不换
        let table = reg().default_of("crafting_table").unwrap();
        let mut sc = Screen::block(Menu::Craft(glam::IVec3::ZERO), table, &sim::level::Level::new(1), gui.size, &[[false; 2]; 4]);
        sc.follow_mode(true);
        assert!(!sc.creative && sc.menu.is_some());
    }

    /// 开着一个箱子的界面，按着顺序按下、松开鼠标键（第几格，键，按下没有），返回箱子前三格和手上的。
    fn in_a_chest(mode: sim::player::GameMode, carried: Slot, does: &[(usize, u8, bool)]) -> ([Slot; 3], Slot) {
        let does: Vec<_> = does.iter().map(|&(k, button, down)| (SlotRef::Box(k), button, down)).collect();
        in_a("chest", mode, carried, &does)
    }

    /// 同上，开着的是方块 `name`（第一格里有 5 块石头），格子不限于方块自己的。
    fn in_a(name: &str, mode: sim::player::GameMode, carried: Slot, does: &[(SlotRef, u8, bool)]) -> ([Slot; 3], Slot) {
        use ::game::access::EditWorld;
        let at = glam::IVec3::new(0, 64, 2);
        let mut game = ::game::Game::new(glam::DVec3::new(0.5, 64.0, 0.5), mode);
        let mut w = crate::testkit::Flat::default();
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = (640.0, 360.0);
        let id = reg().default_of(name).unwrap();
        w.apply(&[(at.to_array(), id)]);
        let (kind, len, menu) = match name {
            "chest" => (sim::level::Kind::Chest, 27, Menu::Chest(at, None)),
            _ => (sim::level::Kind::Tech, sim::tech::sorter::FILTERS, Menu::Device(at)),
        };
        let mut items = vec![None; len];
        items[0] = Stack::named("stone", 5);
        game.lv.restore(at, kind, sim::level::BlockEntity { items, ..Default::default() });
        game.open_menu(menu, id, &mut w);
        game.inv.carried = carried;
        let mut sc = Screen::block(menu, id, &game.lv, gui.size, &[[false; 2]; 4]);
        for &(slot, button, down) in does {
            let mut p = Port::new(&mut game, &mut w);
            sc.update(&gui, &mut p);
            let i = sc.slots.iter().position(|s| s.0 == slot).expect("界面里有这一格");
            let (x, y) = (sc.left + sc.slots[i].1 + 8.0, sc.top + sc.slots[i].2 + 8.0);
            sc.mouse_move(&mut p, x, y, false);
            if down { sc.mouse_down(&mut gui, &mut p, x, y, button, false) } else { sc.mouse_up(&gui, &mut p, x, y, button, false) }
            // 按下以后动一下，拖着的就算经过这一格
            sc.mouse_move(&mut p, x, y, false);
        }
        let b = &game.lv.entities[&at].items;
        ([b[0].clone(), b[1].clone(), b[2].clone()], game.inv.carried)
    }

    /// 创造模式开着箱子，中键复制、中键拖着铺都管用；生存模式什么也不做（`AbstractContainerScreen.mouseClicked` 的 `cloning`）。
    #[test]
    fn middle_button_in_a_chest() {
        use sim::player::GameMode::{Creative, Survival};
        let st = |n| Stack::named("stone", n);
        let clone = [(0, 2, true), (0, 2, false)];
        assert_eq!(in_a_chest(Creative, None, &clone), ([st(5), None, None], st(64)));
        assert_eq!(in_a_chest(Survival, None, &clone), ([st(5), None, None], None));
        let lay = [(1, 2, true), (2, 2, false)];
        assert_eq!(in_a_chest(Creative, st(3), &lay).0, [st(5), st(64), st(64)]);
        assert_eq!(in_a_chest(Survival, st(3), &lay), ([st(5), None, None], st(3)));
    }

    /// 左键拖到一半按一下右键：不拖了，哪一格也不放，松开左键也不算（`mouseReleased` 的 `quickCraftingButton`）。
    #[test]
    fn another_button_cancels_the_drag() {
        use sim::player::GameMode::Survival;
        let st = |n| Stack::named("stone", n);
        let drag = [(1, 0, true), (2, 0, false)];
        assert_eq!(in_a_chest(Survival, st(4), &drag), ([st(5), st(2), st(2)], None), "前提：不打断时平分");
        let cut = [(1, 0, true), (2, 1, true), (2, 1, false), (2, 0, false)];
        assert_eq!(in_a_chest(Survival, st(4), &cut), ([st(5), None, None], st(4)));
        // 打断以后照常点
        let again: Vec<_> = cut.into_iter().chain([(1, 0, true), (1, 0, false)]).collect();
        assert_eq!(in_a_chest(Survival, st(4), &again), ([st(5), st(4), None], None));
        // 打断以后左键的松开没收到（在窗外松的）：下一次按下重新算，不吞掉它的松开
        let lost = [(1, 0, true), (2, 1, true), (2, 1, false), (1, 0, true), (1, 0, false)];
        assert_eq!(in_a_chest(Survival, st(4), &lost), ([st(5), st(4), None], None));
    }

    /// 过滤格按下就算，但和别的格子一样：生存模式的中键、正拖着时按下的键都不点它（`mouseClicked`）。
    #[test]
    fn filter_slots_follow_the_same_rules() {
        use sim::player::GameMode::{Creative, Survival};
        use SlotRef::{Box, Inv};
        let st = |n| Stack::named("stone", n);
        let press = |button| [(Box(0), button, true), (Box(0), button, false)];
        assert_eq!(in_a("sorter", Survival, None, &press(0)).0[0], None, "前提：空手点一下清掉");
        assert_eq!(in_a("sorter", Creative, None, &press(2)).0[0], None, "前提：创造模式的中键也清掉");
        assert_eq!(in_a("sorter", Survival, None, &press(2)).0[0], st(5));
        let drag = [(Inv(0), 0, true), (Box(1), 1, true), (Box(1), 1, false), (Inv(0), 0, false)];
        assert_eq!(in_a("sorter", Survival, st(4), &drag), ([st(5), None, None], st(4)));
        assert_eq!(in_a("sorter", Survival, st(4), &drag[1..3]).0[1], st(1), "前提：不在拖时右键记 1 个");
    }

    /// 整个藏起来的不画提示框（`TooltipDisplay.hideTooltip`）：鼠标指着它画一遍，比指着空格子不多画什么。
    #[test]
    fn hidden_tooltip_leaves_the_screen_alone() {
        let mut game = ::game::Game::new(glam::DVec3::new(0.5, 64.0, 0.5), sim::player::GameMode::Survival);
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = (640.0, 360.0);
        let mut sc = Screen::open(false, Tab::Inventory, gui.size, &[[false; 2]; 4]);
        let mut verts = |game: &::game::Game, over: bool| {
            let i = sc.slots.iter().position(|s| s.0 == SlotRef::Inv(if over { 0 } else { 1 })).unwrap();
            gui.mouse = (sc.left + sc.slots[i].1 + 8.0, sc.top + sc.slots[i].2 + 8.0);
            let mut cv = Canvas::new(1.0, gui.atlas.white);
            sc.draw(&mut gui, &mut cv, game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
            cv.verts.len()
        };
        for (hide, more) in [(true, false), (false, true)] {
            let comps = sim::components::load(&format!("{{\"minecraft:tooltip_display\":{{hide_tooltip:{hide}}}}}"));
            game.inv.items[0] = Stack::named("stone", 1).map(|s| Stack { comps, ..s });
            verts(&game, true);
            let (over, beside) = (verts(&game, true), verts(&game, false));
            assert_eq!(over > beside, more, "hide_tooltip:{hide}：指着它 {over}，指着旁边 {beside}");
        }
    }

    /// 整个藏起来的不画提示框（`TooltipDisplay.hideTooltip`）。
    #[test]
    fn hidden_tooltip_is_not_drawn() {
        let (sc, mut inv) = own();
        let i = sc.slots.iter().position(|s| s.0 == SlotRef::Inv(0)).unwrap();
        for (display, hidden) in [("{hide_tooltip:true}", true), ("{hide_tooltip:false}", false), (r#"{hidden_components:["lore"]}"#, false)] {
            let comps = sim::components::load(&format!("{{\"minecraft:tooltip_display\":{display}}}"));
            assert!(!comps.is_empty(), "前提：{display} 读得懂");
            inv.items[0] = Stack::named("stone", 1).map(|s| Stack { comps, ..s });
            assert_eq!(sc.untold(&inv, i), hidden, "{display}");
        }
        inv.items[0] = None;
        assert!(!sc.untold(&inv, i), "空格子");
    }

    #[test]
    fn anvil_names() {
        let pick = Stack::named("iron_pickaxe", 1).unwrap();
        assert_eq!(forge(Some(pick.clone()), None, "铁镐", "铁镐").0, None); // 没改
        let named = forge(Some(pick.clone()), None, "老伙计", "铁镐").0.unwrap();
        assert_eq!(named.title.as_str(), "老伙计");
        assert_eq!(forge(Some(named.clone()), None, "老伙计", "铁镐").0, None);
        assert_eq!(forge(Some(named), None, "", "铁镐").0, Some(pick.clone())); // 清空 = 去掉名字
        let worn = Stack { damage: 200, ..pick.clone() };
        let iron = Stack::named("iron_ingot", 8);
        let (out, n) = forge(Some(worn), iron.clone(), "新的", "铁镐");
        assert_eq!((out.unwrap().damage, n), (200u16.saturating_sub(62 * 4), 4));
        assert!(forge(Some(pick), iron, "新的", "铁镐").0.is_none());
    }
}
