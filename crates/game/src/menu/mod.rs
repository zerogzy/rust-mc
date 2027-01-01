//! 打开的容器：有哪些格子、点一下东西怎么动（openspec 变更 menu-actions）。
//!
//! 规则照 26.3 `AbstractContainerMenu.doClick`、`InventoryMenu.quickMoveStack`、`CuriosMenu` 和各个方块的 Menu。
//! 一个动作开始时照方块现在的样子抄一份格子，按规则动完，只把变了的格子写回去。
//! 界面（`client` 的 `gui/screen.rs`）拿着一份副本用来画、用来判断能不能放，改东西只能发动作。

mod act;
pub mod device;
pub mod recipe;

pub use act::{Port, UiAct, UiOut};
pub use device::Device;

use crate::inventory::{Inventory, Slot, Stack, max_stack};
use glam::IVec3;
use sim::block_menu::BlockMenu;
use sim::enchantment::Enchantments;
use sim::entity_menu::{EntityMenu, MenuItems};
use sim::hooks::{Hooks, SlotTable};
use sim::level::{BlockEntity, Kind, Level, kind};
use sim::menu::{MenuLogic, MenuSlot, MenuType, MenuTypes, MoveTo, PLAYER_SLOTS, SlotAt};
use std::collections::BTreeSet;
use std::sync::Arc;
use sim::place::Edits;
use sim::rules::WorldRules;
use sim::uses::Menu;
use world::BlockId;
use world::blocks::reg;

pub use sim::uses::HERE;
/// 点在界面外面时的格子编号（AbstractContainerMenu.SLOT_CLICKED_OUTSIDE）。
pub const OUTSIDE: i16 = -999;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlotRef {
    /// 玩家物品栏 0..36（0..9 快捷栏）
    Inv(usize),
    /// 0 脚 1 腿 2 胸 3 头
    Armor(usize),
    Offhand,
    Craft(usize),
    Result,
    /// 创造模式物品网格第 k 格（显示的那一页）；只有界面用
    Grid(usize),
    /// 创造“生存模式物品栏”页的摧毁物品格；只有界面用
    Bin,
    /// 方块里的第 k 格
    Box(usize),
    /// 合成器的结果：只看不能拿
    Show,
    /// 模组给玩家加的第 k 格
    Extra(usize),
}

/// 怎么点的（26.3 `ContainerInput`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ContainerInput {
    /// `button_num` 0 左 1 右。
    Pickup,
    QuickMove,
    /// `button_num` = 快捷栏第几格，40 = 副手。
    Swap,
    Clone,
    /// `button_num` 0 丢一个，1 丢一组。
    Throw,
    /// 拖着平分：低两位 0 开始 1 经过一格 2 结束，再高两位 0 左 1 右 2 中。
    QuickCraft,
    /// 双击收拢；`button_num` 1 = 倒着找。
    PickupAll,
}

#[derive(Clone)]
pub struct Container {
    /// 编号（containerId）；0 = 自己的物品栏。
    pub id: i32,
    /// 打开的是哪个方块；None = 自己的物品栏。
    pub menu: Option<Menu>,
    /// 打开时那个方块的编号、名字（规则看它）。
    pub state: BlockId,
    pub block: &'static str,
    /// 有哪些格子，下标就是格子编号（slotNum）。
    pub slots: Vec<SlotRef>,
    /// 创造模式的物品栏（CreativeModeInventoryScreen）。
    pub creative: bool,
    /// 开着旁边那块模组的面板（CuriosMenu），加的格子点得到。
    pub worn: bool,
    /// 手上拿着开的（工具箱）：快捷栏这一格动不了（ToolboxMenu.setBlockedSlot）。
    pub held: Option<usize>,
    /// 哪几格盔甲脱不下来（绑定诅咒）；每次点之前算。
    bound: [bool; 4],
    /// 手上的工具箱在哪：快捷栏第几格，None = 副手。
    hand: Option<usize>,
    /// 打开时通知过方块（箱子盖），关掉时也要通知。
    viewed: bool,
    /// 打开时那一格（大箱子两格）的方块实体的编号（`Level::serial`），0 = 没有方块实体。
    pub(crate) opened: [u32; 2],
    /// 连着别人的服务器：格子、数值、结果都是收来的，不从自己的世界抄（openspec 变更 net-inventory D5）。
    pub remote: bool,

    /// 方块里的东西和进度（熔炉：剩余燃烧、总共、烧了多久、要多久；合成器：停用的格子）。每次用之前抄一份。
    pub bag: Vec<Slot>,
    pub data: [u16; 4],
    pub powered: bool,
    /// 容器自己的名字（Stack::title）。
    pub title: sim::item::Name,
    /// 打开它的模组指令给的标题（`SimpleMenuProvider`），画的一方翻译。
    pub label: Option<sim::text::Text>,
    /// 机器面板的格子规则。
    pub device: Option<Device>,
    /// 模组注册的菜单。
    ty: Option<MenuType>,
    /// 对着生物的菜单、对着方块的合成菜单的规则，只在权威一侧有。
    pub(crate) rule: Rule,
    /// 这两种菜单多发给客户端的数据（`EntityMenu::extra`、`BlockMenu::extra`）。
    pub payload: Vec<u8>,

    /// 合成、切石、铁砧的结果。
    pub result: Slot,
    /// 切石机选了第几个、是给哪种原料选的。
    pub pick: Option<usize>,
    pub pick_for: Option<BlockId>,
    /// 铁砧：起的名字（空的 = 不起名）、要用掉几个材料。
    pub name: String,
    used: u8,
    /// 合成格上次是什么样、那时能合出哪几种、挑了哪一种（Polymorph）。
    pub grid_was: Option<Vec<Slot>>,
    /// 规则 `limited_crafting` 开着时玩家学会的配方；关着是 None。
    pub learned: Option<Arc<BTreeSet<String>>>,
    /// 这个世界的附魔：合成格修东西时留下诅咒。
    pub enchantments: Arc<Enchantments>,
    pub recipes: WorldRules,
    pub outs: Vec<Stack>,
    pub chosen: Option<BlockId>,
    /// 正拖着平分：哪个键、经过了哪几格。记格子本身不记第几个：松手前格子的多少、先后会变。
    quick: Option<(u8, Vec<SlotRef>)>,
    /// 模组加的格子：几格、放得进什么。
    extra: Arc<SlotTable>,
    fx: Vec<Fx>,
}

/// 有原料格的模组菜单的规则。抄一份容器给界面时不带它：规则只在权威一侧算，一次打开只有一份。
pub(crate) enum Rule {
    None,
    Mob(Box<dyn EntityMenu>),
    Block(Box<dyn BlockMenu>),
}

impl Clone for Rule {
    fn clone(&self) -> Self {
        Self::None
    }
}

impl Rule {
    /// 客户端没有规则，先当作收，等服务端说。
    fn may_place(&self, input: usize, s: &Stack) -> bool {
        match self {
            Self::None => true,
            Self::Mob(r) => r.may_place(input, s),
            Self::Block(r) => r.may_place(input, s),
        }
    }

    /// None = 没有规则。
    fn result(&mut self, inputs: &[Slot]) -> Option<Slot> {
        match self {
            Self::None => None,
            Self::Mob(r) => Some(r.result(inputs)),
            Self::Block(r) => Some(r.result(inputs)),
        }
    }

    /// 没有规则时返回假。
    fn take(&mut self, inputs: &mut [Slot]) -> bool {
        match self {
            Self::None => return false,
            Self::Mob(r) => r.take(inputs),
            Self::Block(r) => r.take(inputs),
        }
        true
    }

    fn button(&mut self, id: i32, items: &mut MenuItems) {
        match self {
            Self::None => {}
            Self::Mob(r) => r.button(id, items),
            Self::Block(r) => r.button(id, items),
        }
    }
}

/// 规则里定下、等格子写回去以后再办的事。
#[derive(Clone)]
enum Fx {
    Throw(Stack),
    Out(UiOut),
    /// 铁砧用了一次（有可能变旧）。
    Forged(IVec3),
    /// 合成了一次：做出来的，和用掉之前的合成格。
    Crafted(Stack, Vec<Slot>),
    /// 机器自己做的事（工作站做一份、拿蓝图产物）。
    Do(crate::ui::Do),
    /// 从模组菜单的格子里拿走了东西（`Slot.onTake`）。
    Took(sim::menu::TakeFn, Stack),
}

impl Container {
    /// 自己的物品栏（InventoryMenu；创造模式的也用它的格子编号）。
    pub fn own(creative: bool, extra: &Arc<SlotTable>) -> Self {
        let mut c = Self {
            id: 0,
            menu: None,
            state: world::AIR,
            block: "",
            slots: Vec::new(),
            creative,
            worn: false,
            held: None,
            bound: [false; 4],
            hand: None,
            viewed: false,
            opened: [0; 2],
            remote: false,
            bag: Vec::new(),
            data: [0; 4],
            powered: false,
            title: Default::default(),
            label: None,
            device: None,
            ty: None,
            rule: Rule::None,
            payload: Vec::new(),
            result: None,
            pick: None,
            pick_for: None,
            name: String::new(),
            used: 0,
            grid_was: None,
            learned: None,
            enchantments: Default::default(),
            recipes: Default::default(),
            outs: Vec::new(),
            chosen: None,
            quick: None,
            extra: extra.clone(),
            fx: Vec::new(),
        };
        c.slots = c.list();
        c
    }

    /// 打开一个方块。`state` = 那个方块（随身界面 = 它像哪个方块）。
    pub fn block(id: i32, menu: Menu, state: BlockId, hooks: &Hooks) -> Self {
        let mut c = Self::own(false, &SlotTable::of(hooks));
        (c.id, c.menu, c.state, c.block) = (id, Some(menu), state, reg().block(state).name);
        if let Menu::Mod(_, key) | Menu::Entity(_, key) | Menu::Block(_, key, _) = menu {
            c.ty = MenuTypes::of(hooks).get(key).cloned();
            // 规则现算的（`MenuLogic`）：格子在打开时问它；它说打不开、格子指到物品栏外面的，当作没有这种菜单
            if let Some(t) = &mut c.ty
                && let Some(l) = t.logic.clone()
            {
                match l.slots().filter(|v| !v.iter().any(|s| matches!(s.at, SlotAt::Player(k) if k >= PLAYER_SLOTS))) {
                    Some(v) => t.slots = v,
                    None => c.ty = None,
                }
            }
        }
        // /trashcan：一个 4 行的空箱子，关掉就没了
        if matches!(menu, Menu::Chest(HERE, _)) {
            c.bag = vec![None; 36];
        }
        c.slots = c.list();
        c
    }

    pub fn shulker(&self) -> bool {
        self.block.ends_with("shulker_box")
    }

    /// 界面里的东西存在哪几个方块里。
    fn boxes(&self) -> Vec<IVec3> {
        match self.menu {
            Some(Menu::Chest(a, b)) => [Some(a), b].into_iter().flatten().collect(),
            Some(Menu::Furnace(p) | Menu::Hopper(p) | Menu::Dispenser(p) | Menu::Crafter(p) | Menu::Device(p) | Menu::Mod(p, _)) => vec![p],
            _ => vec![],
        }
    }

    /// 占着的两格里，方块实体还是不是打开时的那个（`Container.stillValidBlockEntity`）；打开时就没有的算是。
    pub(crate) fn kept(&self, lv: &Level) -> [bool; 2] {
        let at = self.menu.map_or([None; 2], |m| m.boxes());
        std::array::from_fn(|i| self.opened[i] == 0 || at[i].and_then(|p| lv.entities.get(&p)).is_some_and(|b| b.serial == self.opened[i]))
    }

    /// 自己的物品栏换一面看：创造模式的、开着饰品栏的。
    pub fn turn(&mut self, creative: bool, worn: bool) {
        (self.creative, self.worn) = (creative, worn);
        self.slots = self.list();
    }

    /// 格子的先后（各个 Menu 类的 addSlot）。
    fn list(&self) -> Vec<SlotRef> {
        use SlotRef::*;
        if let Some(t) = &self.ty {
            let of = |s: &MenuSlot| match s.at {
                SlotAt::Container(k) => Box(k as usize),
                SlotAt::Player(k) => Inv(k as usize),
                SlotAt::Input(k) => Craft(k as usize),
                SlotAt::Result => Result,
            };
            return t.slots.iter().map(of).collect();
        }
        let Some(menu) = self.menu else {
            // InventoryMenu 的槽号顺序：0 结果，1–4 合成，5–8 头胸腿脚，9–35 背包，36–44 快捷栏，45 副手；后面是模组加的
            let mut v = vec![Result];
            v.extend((0..4).map(Craft));
            v.extend((0..4).map(|i| Armor(3 - i)));
            v.extend((9..36).chain(0..9).map(Inv));
            v.push(Offhand);
            if self.worn && !self.creative {
                v.extend((0..self.extra.len()).map(Extra));
            }
            return v;
        };
        let mut v: Vec<SlotRef> = match menu {
            Menu::Chest(..) | Menu::Ender(_) => (0..self.bag.len()).map(Box).collect(),
            Menu::Furnace(_) => (0..3).map(Box).collect(),
            Menu::Craft(_) => [Result].into_iter().chain((0..9).map(Craft)).collect(),
            Menu::Cutter(_) => vec![Craft(0), Result],
            Menu::Hopper(_) => (0..5).map(Box).collect(),
            Menu::Dispenser(_) => (0..9).map(Box).collect(),
            Menu::Crafter(_) => (0..9).map(Box).chain([Show]).collect(),
            Menu::Anvil(_) => vec![Craft(0), Craft(1), Result],
            _ => self.device.as_ref().map_or_else(Vec::new, |d| d.slots.clone()),
        };
        v.extend((9..36).chain(0..9).map(Inv));
        v
    }

    /// 照现在的样子抄一份：方块里的东西、机器的规则、算结果。
    pub fn refresh(&mut self, e: &Edits, inv: &Inventory) {
        if self.remote {
            if let Some(Menu::Device(p)) = self.menu {
                let back = self.device.as_ref().is_some_and(|d| d.backside);
                self.device = Some(Device::read(e, p, self.state, back));
            }
            // 自己的物品栏翻到饰品栏是界面自己的事；别的容器有哪些格子听服务端的
            if self.menu.is_none() {
                self.slots = self.list();
            }
            let result = self.result.clone();
            self.calc(inv);
            self.result = result;
            return;
        }
        if let Some(m) = self.menu.filter(|m| m.pos() != HERE) {
            // 界面开着的那个方块（手上工具箱的界面 = 工具箱方块）
            let block = if sim::tech::toolbox::in_hand(m.pos()) { self.state } else { e.get(m.pos()) };
            if let Menu::Device(p) = m {
                let back = self.device.as_ref().is_some_and(|d| d.backside);
                self.device = Some(Device::read(e, p, self.state, back));
            }
            self.load(e.lv, block);
        } else if matches!(self.menu, Some(Menu::Ender(_))) {
            self.bag.clone_from(&e.lv.ender);
        }
        self.slots = self.list();
        let n = self.inputs();
        if let Rule::Block(r) = &mut self.rule {
            r.refresh(&inv.craft[..n], e.lv);
        }
        self.calc(inv);
        if let Rule::Block(r) = &self.rule {
            self.payload = r.extra();
        }
    }

    /// 刚打开、还没对着世界抄过时先照 `Level` 抄一份（机器的规则要等 [`Container::refresh`]）。
    pub fn peek(&mut self, lv: &Level) {
        if self.menu.is_some_and(|m| m.pos() != HERE) {
            self.load(lv, self.state);
            self.slots = self.list();
        }
    }

    fn load(&mut self, lv: &Level, block: BlockId) {
        if let Some(Menu::Ender(_)) = self.menu {
            self.bag.clone_from(&lv.ender);
            return;
        }
        // 货架：8 个箱子各 27 格，东西在箱子物品自己的那包里
        if let Some((m, list)) = self.device.as_ref().and_then(|d| d.shelf) {
            let crates = lv.entities.get(&m).map_or(&[][..], |b| &b.items[..]);
            self.bag = list.iter().flat_map(|&i| crates.get(i).cloned().flatten().map_or_else(|| vec![None; 27], |c| sim::tech::crates::contents(&lv.packs, &c))).collect();
            return;
        }
        let each = sim::level::slot_count(block);
        self.bag.clear();
        self.title = self.boxes().iter().find_map(|p| lv.entities.get(p).map(|b| b.title.clone()).filter(|t| !t.is_empty())).unwrap_or_default();
        for p in self.boxes() {
            let be = lv.entities.get(&p);
            (0..each).for_each(|i| self.bag.push(be.and_then(|b| b.items.get(i).cloned()).flatten()));
            self.data = be.map_or([0; 4], |b| b.data);
        }
        self.powered = reg().is(block, "triggered", "true");
    }

    /// 把变了的格子写回去；`was` = 动之前抄的。返回哪几个方块变了。
    fn store(&self, was: &[Slot], mask: u16, lv: &mut Level, block: BlockId) -> Vec<IVec3> {
        if self.menu.is_none_or(|m| m.pos() == HERE && !matches!(m, Menu::Ender(_))) {
            return vec![];
        }
        if let Some(Menu::Ender(_)) = self.menu {
            for (i, (new, old)) in self.bag.iter().zip(was).enumerate() {
                if new != old {
                    lv.ender[i] = new.clone();
                }
            }
            return vec![];
        }
        if let Some((m, list)) = self.device.as_ref().and_then(|d| d.shelf) {
            return if lv.shelf_store(m, list, &self.bag) { vec![m] } else { vec![] };
        }
        self.ensure(lv, block);
        let each = sim::level::slot_count(block);
        let mut out = Vec::new();
        for (n, p) in self.boxes().into_iter().enumerate() {
            let Some(new) = self.bag.get(n * each..(n + 1) * each).filter(|c| !c.is_empty()) else { continue };
            let mask = (kind(block) == Kind::Crafter && self.data[0] != mask).then_some(self.data[0]);
            let short = lv.entities.get(&p).is_some_and(|b| b.items.len() != each);
            if new == &was[n * each..(n + 1) * each] && mask.is_none() && !short {
                continue;
            }
            let be = lv.entities.get_mut(&p).unwrap();
            be.items.resize(each, None);
            for (i, s) in new.iter().enumerate() {
                if *s != was[n * each + i] {
                    be.items[i] = s.clone();
                }
            }
            if let Some(m) = mask {
                be.data[0] = m;
            }
            out.push(p);
        }
        out
    }

    /// 开着的箱子还没有方块实体的，建一个空的（老存档、搭出来的结构里会有这样的方块）。
    pub fn ensure(&self, lv: &mut Level, block: BlockId) {
        let shelf = self.device.as_ref().is_some_and(|d| d.shelf.is_some());
        if shelf || self.menu.is_none_or(|m| m.pos() == HERE || matches!(m, Menu::Ender(_))) {
            return;
        }
        let each = sim::level::slot_count(block);
        for (n, p) in self.boxes().into_iter().enumerate() {
            if each > 0 && n * each < self.bag.len() && !lv.entities.contains_key(&p) {
                lv.restore(p, kind(block), BlockEntity { items: vec![None; each], ..Default::default() });
            }
        }
    }

    /// 合成格几格：背包 2×2，工作台 3×3。
    pub fn grid_size(&self) -> usize {
        if matches!(self.menu, Some(Menu::Craft(_))) { 9 } else { 4 }
    }

    /// 重载后同一序号可能已经是另一条配方。
    pub fn set_recipes(&mut self, recipes: &WorldRules, inv: &Inventory) {
        if !self.recipes.same(recipes) {
            self.recipes = recipes.clone();
            self.grid_was = None;
            self.chosen = None;
            self.pick = None;
            self.calc(inv);
        }
    }

    /// 算结果格。每帧都会来问，摆的东西没变就不用再翻一遍配方。
    pub fn calc(&mut self, inv: &Inventory) {
        self.result = match self.menu {
            None if self.creative => None,
            None | Some(Menu::Craft(_)) => {
                let n = self.grid_size();
                if self.grid_was.as_deref() != Some(&inv.craft[..n]) {
                    self.outs = self.recipes.craft_all(&inv.craft[..n], if n == 9 { 3 } else { 2 }, &self.enchantments);
                    if let Some(known) = &self.learned {
                        self.outs.retain(|o| sim::commands::may_craft(known, o.name(), &inv.craft[..n]));
                    }
                    self.grid_was = Some(inv.craft[..n].to_vec());
                }
                self.outs.iter().find(|o| self.chosen == Some(o.id)).or(self.outs.first()).cloned()
            }
            Some(Menu::Cutter(_)) => {
                let id = inv.craft[0].clone().map(|s| s.id);
                if id != self.pick_for {
                    (self.pick_for, self.pick) = (id, None);
                }
                id.zip(self.pick).and_then(|(id, k)| self.recipes.cut(id).get(k).cloned())
            }
            Some(Menu::Anvil(_)) => {
                // 换了一叠名字也留着，由界面再发（`AnvilMenu.itemName`）
                let (out, n) = recipe::forge(inv.craft[0].clone(), inv.craft[1].clone(), &self.name, "");
                self.used = n;
                out
            }
            Some(Menu::Crafter(_)) => self.recipes.craft_in(&self.bag, 3, &self.enchantments),
            Some(Menu::Device(_)) => self.device.as_ref().and_then(|d| d.out.clone()),
            Some(Menu::Entity(..) | Menu::Block(..)) => {
                let n = self.inputs();
                // 界面手里的那份没有规则：照抄来的
                self.rule.result(&inv.craft[..n]).unwrap_or_else(|| self.result.clone())
            }
            _ => None,
        };
    }

    fn sound(&mut self, name: &'static str, volume: f32) {
        self.fx.push(Fx::Out(UiOut::Sound { name, volume, vary: false }));
    }

    pub fn get(&self, inv: &Inventory, r: SlotRef) -> Slot {
        match r {
            SlotRef::Result | SlotRef::Show => self.result.clone(),
            _ => self.get_raw(inv, r),
        }
    }

    /// 真的放着东西的格子（不含结果）。
    pub fn get_raw(&self, inv: &Inventory, r: SlotRef) -> Slot {
        match r {
            SlotRef::Inv(i) => inv.items[i].clone(),
            SlotRef::Armor(i) => inv.armor[i].clone(),
            SlotRef::Extra(i) => inv.extra.slots.get(i).cloned().flatten(),
            SlotRef::Offhand => inv.offhand.clone(),
            SlotRef::Craft(i) => inv.craft[i].clone(),
            SlotRef::Box(i) => self.bag.get(i).cloned().flatten(),
            _ => None,
        }
    }

    fn set(&mut self, inv: &mut Inventory, r: SlotRef, s: Slot) {
        let s = s.filter(|s| s.count > 0);
        match r {
            SlotRef::Inv(i) => inv.items[i] = s,
            SlotRef::Armor(i) => inv.armor[i] = s,
            SlotRef::Extra(i) => {
                let old = std::mem::replace(&mut inv.extra.slots[i], s.clone());
                if let Some(s) = s.filter(|s| old.is_none_or(|o| !o.same(s))) {
                    self.sound(if s.name() == "elytra" { "item.armor.equip_elytra" } else { "item.armor.equip_generic" }, 0.5);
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

    /// 只能看不能拿的格子（`Slot.mayPickup`）。
    pub fn locked(&self, r: SlotRef) -> bool {
        matches!((r, self.held), (SlotRef::Inv(k), Some(h)) if k == h) || matches!(r, SlotRef::Box(k) if self.rule(k).is_some_and(|m| !m.may_pickup)) || matches!(r, SlotRef::Armor(k) if self.bound[k]) || self.ghost(r)
    }

    /// 幽灵格（IESlot.ItemHandlerGhost，装配机的配方格）：只记样子，拿不走。
    pub fn ghost(&self, r: SlotRef) -> bool {
        matches!(r, SlotRef::Box(k) if self.device.as_ref().is_some_and(|d| d.ghost(k)))
    }

    /// 蓝图产物格（IESlot.BlueprintOutput）：拿走一份才扣料。第几个产物。
    pub fn bp_out(&self, r: SlotRef) -> Option<usize> {
        match r {
            SlotRef::Box(k) => self.device.as_ref()?.bp_out(k),
            _ => None,
        }
    }

    /// 模组注册的菜单类型（规则现算的，格子已经换成打开时问来的）。没有、打不开时是 None。
    pub fn mod_type(&self) -> Option<&MenuType> {
        self.ty.as_ref()
    }

    /// 规则现算的模组菜单。
    pub fn logic(&self) -> Option<Arc<dyn MenuLogic>> {
        self.ty.as_ref()?.logic.clone()
    }

    /// 对着生物的菜单有几个原料格；别的菜单是 0。
    pub(crate) fn inputs(&self) -> usize {
        self.ty.as_ref().map_or(0, MenuType::inputs)
    }

    /// 模组菜单里第一个指向容器第 `k` 格的格子是第几个。
    fn index(&self, k: usize) -> Option<usize> {
        self.ty.as_ref()?.slots.iter().position(|s| s.at == SlotAt::Container(k as u8))
    }

    /// 模组菜单容器第 `k` 格的规则：菜单里第一个指向它的格子。
    fn rule(&self, k: usize) -> Option<&MenuSlot> {
        self.ty.as_ref()?.slots.get(self.index(k)?)
    }

    /// Shift 点第 `i` 个格子，规则现算的菜单整个交给它搬。不是这种菜单时返回 false。
    fn logic_move(&mut self, inv: &mut Inventory, i: usize) -> bool {
        let Some(l) = self.logic() else { return false };
        let at = self.slots.clone();
        let was: Vec<Slot> = at.iter().map(|&r| self.get_raw(inv, r)).collect();
        if was[i].is_none() {
            return true;
        }
        let mut now = was.clone();
        l.quick_move(i, &mut now);
        let changed: Vec<usize> = (0..at.len()).filter(|&k| was[k] != now[k]).collect();
        // 动了锁着的格子、方块实体没有的格子：写不进去会丢东西，整个不算
        if !changed.iter().any(|&k| self.locked(at[k]) || matches!(at[k], SlotRef::Box(b) if b >= self.bag.len())) {
            for k in changed {
                self.set(inv, at[k], now[k].clone());
            }
        }
        true
    }

    /// 这一格最多放几个（Slot.getMaxStackSize：格子的上限和物品的上限取小的）。
    pub fn max_for(&self, r: SlotRef, s: &Stack) -> u8 {
        let own = match r {
            SlotRef::Armor(_) | SlotRef::Extra(_) => return 1,
            SlotRef::Box(k) if self.ty.is_some() => match self.logic() {
                Some(l) => self.index(k).map(|i| l.max(i, &Stack { count: 1, ..s.clone() })),
                None => self.rule(k).and_then(|s| s.max),
            },
            SlotRef::Box(k) => self.device.as_ref().and_then(|d| d.slot_max(k)),
            _ => None,
        };
        own.map_or(s.max(), |m| m.min(s.max()))
    }

    /// 能不能往这一格放：盔甲格放 WarBorn 护甲，胸口还能放鞘翅、背包；结果格、网格、摧毁格不能直接放；方块的格子各有规矩。
    pub fn may_place(&self, r: SlotRef, s: &Stack) -> bool {
        let id = s.id;
        match r {
            SlotRef::Craft(k) => self.rule.may_place(k, &Stack { count: 1, ..s.clone() }),
            SlotRef::Inv(_) | SlotRef::Offhand => true,
            SlotRef::Armor(2) if Some(id) == reg().item("elytra") || sim::item_behavior::of(id).is_some_and(|b| b.can_equip(sim::item_behavior::CHEST)) => true,
            SlotRef::Armor(k) => crate::wear::fits_armor(k, id),
            SlotRef::Extra(k) => crate::extra::fits(&self.extra, k, id),
            // 菜单比方块实体多写的格子什么也不收（收了就丢了）
            SlotRef::Box(k) if self.ty.is_some() => {
                k < self.bag.len()
                    && match self.logic() {
                        Some(l) => self.index(k).is_some_and(|i| l.may_place(i, s)),
                        None => self.rule(k).is_none_or(|r| r.may_place.is_none_or(|f| f(s)) && r.can_place_item.is_none_or(|f| f(s, &self.bag))),
                    }
            }
            SlotRef::Box(k) => match self.menu {
                Some(Menu::Furnace(_)) => k == 0 || k == 1 && (self.recipes.is_fuel(id) || Some(id) == reg().item("bucket")),
                Some(Menu::Crafter(_)) => self.data[0] >> k & 1 == 0,
                Some(Menu::Device(_)) => self.device.as_ref().is_some_and(|d| d.may_place(k, id)),
                _ => !(self.shulker() && sim::item::name(id).ends_with("shulker_box")),
            },
            _ => false,
        }
    }

    /// 拖着平分时能不能算上这一格（canItemQuickReplace、canDragTo，还要够分）。`n` = 已经经过几格。
    pub fn drags(&self, inv: &Inventory, r: SlotRef, kind: u8, n: usize) -> bool {
        inv.carried.clone().is_some_and(|c| self.takes(inv, r, &c) && (kind == 2 || c.count as usize > n))
    }

    /// 拖着平分时这一格收不收 `c`。
    fn takes(&self, inv: &Inventory, r: SlotRef, c: &Stack) -> bool {
        self.may_place(r, c) && self.get_raw(inv, r).is_none_or(|s| s.same(c) && s.count <= self.max_for(r, c))
    }

    /// 点一下（AbstractContainerMenu.clicked）。`infinite` = 玩家现在是创造模式（`hasInfiniteMaterials`）：能不能凭空复制看它，
    /// 不看 `self.creative`，那是画面说自己开着哪一种物品栏。
    fn clicked(&mut self, inv: &mut Inventory, lv: &mut Level, slot: i16, button: u8, input: ContainerInput, infinite: bool) {
        let at = usize::try_from(slot).ok().filter(|&i| i < self.slots.len());
        // ArmorSlot.mayPickup
        self.bound = inv.armor.each_ref().map(|s| !infinite && crate::wear::bound(s, lv));
        if at.is_none() && slot != OUTSIDE {
            // -1 也算有效的编号（`isValidSlotIndex`）：什么也不点，正拖着的照样取消
            if slot == -1 && input != ContainerInput::QuickCraft {
                self.quick = None;
            }
            return;
        }
        // 幽灵格不管哪种点法都自己办，只看键号（所以数字键、丢弃键在上面也是记一下、清掉），不动真的东西，也碰不到正拖着的
        if let Some(r) = at.map(|i| self.slots[i]).filter(|&r| self.ghost(r) && self.bp_out(r).is_none()) {
            return self.ghost_click(inv, r, button);
        }
        // 正拖着时点别的：只是不拖了，这一下不算
        if input != ContainerInput::QuickCraft && self.quick.take().is_some() {
            return;
        }
        if let Some(i) = at
            && matches!(input, ContainerInput::Pickup | ContainerInput::QuickMove | ContainerInput::Clone)
        {
            let r = self.slots[i];
            if let (Some(n), Some(d)) = (self.bp_out(r).filter(|_| button < 2), &self.device) {
                self.fx.push(Fx::Do(crate::ui::Do::IeBlueprint(d.pos, n, input == ContainerInput::QuickMove)));
                return;
            }
        }
        match (input, at) {
            (ContainerInput::Pickup, _) => self.pickup(inv, lv, at, button),
            (ContainerInput::QuickMove, Some(i)) => self.quick_move(inv, lv, i),
            (ContainerInput::Swap, Some(i)) if button < 9 || button == 40 => self.swap(inv, i, button as usize),
            (ContainerInput::Clone, Some(i)) if infinite && inv.carried.is_none() => {
                inv.carried = self.get(inv, self.slots[i]).and_then(|s| s.with(s.max()));
            }
            (ContainerInput::Throw, Some(i)) => self.throw(inv, i, button == 1),
            (ContainerInput::PickupAll, Some(i)) => self.pickup_all(inv, i, button),
            (ContainerInput::QuickCraft, _) => self.quick_craft(inv, lv, at, button, infinite),
            _ => {}
        }
        // 从结果格拿走的地图这就建新的（`Item.onCraftedPostProcess`）
        inv.items.iter_mut().chain([&mut inv.offhand, &mut inv.carried]).for_each(|s| lv.settle_map(s));
        for x in &mut self.fx {
            if let Fx::Throw(s) = x {
                let mut one = Some(s.clone());
                lv.settle_map(&mut one);
                *s = one.unwrap_or(s.clone());
            }
        }
    }

    /// IEContainerMenu.clicked 的幽灵格：左键记手上那么多（右键 1 个），同样的往上加，空手点 / 中键 = 清掉；不超过格子上限。
    /// 5 = 右键拖着经过：空着的才记手上那么多。左键拖着经过是 1，和右键点一样。
    fn ghost_click(&mut self, inv: &mut Inventory, r: SlotRef, button: u8) {
        let cur = self.get_raw(inv, r);
        let new = match (button, cur.clone(), inv.carried.clone()) {
            (2, _, _) => None,
            (0 | 1, Some(_), None) => None,
            (5, None, Some(h)) => h.with(h.count.min(self.max_for(r, &h).max(1))),
            (0 | 1, c, Some(h)) => {
                let max = self.max_for(r, &h).max(1);
                let n = if button == 1 { 1 } else { h.count.min(max) };
                match c {
                    _ if !self.may_place(r, &h) => c,
                    Some(c) if c.id == h.id => c.with(c.count.saturating_add(n).min(max)),
                    _ => Some(Stack { count: n, ..h }),
                }
            }
            _ => cur,
        };
        self.set(inv, r, new);
    }

    fn quick_craft(&mut self, inv: &mut Inventory, lv: &mut Level, at: Option<usize>, button: u8, infinite: bool) {
        let kind = button >> 2 & 3;
        // 手上空了就不拖了，哪一段都一样
        if inv.carried.is_none() {
            self.quick = None;
            return;
        }
        match (button & 3, at) {
            // 拖到一半又来一个开头：两个都不算
            (0, _) if self.quick.is_some() => self.quick = None,
            (0, _) if kind < 2 || kind == 2 && infinite => self.quick = Some((kind, Vec::new())),
            (1, Some(i)) => {
                let Some((kind, set)) = &self.quick else { return };
                let r = self.slots[i];
                if !set.contains(&r) && self.drags(inv, r, *kind, set.len()) {
                    self.quick.as_mut().unwrap().1.push(r);
                }
            }
            (2, _) => {
                let Some((kind, set)) = self.quick.take() else { return };
                self.spread(inv, lv, kind, &set);
            }
            _ => self.quick = None,
        }
    }

    /// 拖完松手：分到经过的那几格里，已经没有的格子跳过。
    fn spread(&mut self, inv: &mut Inventory, lv: &mut Level, kind: u8, set: &[SlotRef]) {
        if let [r] = *set {
            if kind < 2 && let Some(i) = self.slots.iter().position(|s| *s == r) {
                self.pickup(inv, lv, Some(i), kind);
            }
            return;
        }
        let Some(c) = inv.carried.clone().filter(|c| !set.is_empty() && (c.count as usize >= set.len() || kind == 2)) else { return };
        let per = match kind {
            0 => c.count / set.len() as u8,
            1 => 1,
            _ => c.max(),
        };
        let mut left = c.count as i32;
        for &r in set {
            // 经过以后里面可能换了东西
            if !self.slots.contains(&r) || !self.takes(inv, r, &c) {
                continue;
            }
            let have = self.get_raw(inv, r).map_or(0, |s| s.count);
            let new = (per as u32 + have as u32).min(self.max_for(r, &c) as u32) as u8;
            left -= new as i32 - have as i32;
            self.set(inv, r, c.with(new));
        }
        inv.carried = c.with(left.max(0) as u8);
    }

    fn pickup(&mut self, inv: &mut Inventory, lv: &mut Level, slot: Option<usize>, button: u8) {
        let Some(i) = slot else {
            // 点窗外：左键丢整组，右键丢 1 个
            if let Some(c) = inv.carried.clone() {
                let n = if button == 0 { c.count } else { 1 };
                self.fx.push(Fx::Throw(Stack { count: n, ..c.clone() }));
                inv.carried = c.with(c.count - n);
            }
            return;
        };
        let r = self.slots[i];
        if self.locked(r) {
            return;
        }
        if r == SlotRef::Result {
            // 结果只能整份拿，叠到手上同样的东西上
            if let Some(o) = self.result.clone() {
                let have = inv.carried.clone().map_or(0, |c| c.count);
                if inv.carried.clone().is_none_or(|c| c.same(&o) && have + o.count <= o.max()) {
                    self.take_result(inv);
                    inv.carried = o.with(have + o.count);
                }
            }
            return;
        }
        let cur = self.get(inv, r);
        if button == 1 && r != SlotRef::Show {
            if cur.clone().is_some_and(|s| s.name() == "toolbox") && inv.carried.is_some() {
                return self.toolbox_add(inv, lv, r);
            }
            if self.stacked_on(inv, r) {
                return;
            }
        }
        let max = |s: &Stack| self.max_for(r, s);
        match (cur, inv.carried.clone()) {
            (None, Some(c)) => {
                if self.may_place(r, &c) {
                    let n = if button == 0 { c.count } else { 1 }.min(max(&c));
                    self.set(inv, r, c.with(n));
                    inv.carried = c.with(c.count - n);
                }
            }
            (Some(s), None) => {
                let n = if button == 0 { s.count } else { s.count.div_ceil(2) };
                inv.carried = s.with(n);
                self.set(inv, r, s.with(s.count - n));
                self.took(r, Stack { count: n, ..s });
            }
            (Some(s), Some(c)) => {
                if self.may_place(r, &c) {
                    if s.same(&c) {
                        let room = max(&s).saturating_sub(s.count);
                        let n = if button == 0 { c.count.min(room) } else { 1u8.min(room) };
                        self.set(inv, r, s.with(s.count + n));
                        inv.carried = c.with(c.count - n);
                    } else if c.count <= max(&c) {
                        self.set(inv, r, Some(c));
                        inv.carried = Some(s);
                    }
                } else if s.same(&c) {
                    let n = s.count.min(c.max().saturating_sub(c.count));
                    inv.carried = c.with(c.count + n);
                    self.set(inv, r, s.with(s.count - n));
                    self.took(r, Stack { count: n, ..s });
                }
            }
            (None, None) => {}
        }
    }

    /// 拿走结果：用掉材料。
    fn take_result(&mut self, inv: &mut Inventory) -> Slot {
        let out = self.result.clone()?;
        match self.menu {
            Some(Menu::Cutter(_)) => {
                inv.craft[0] = inv.craft[0].clone().and_then(|s| s.with(s.count - 1));
                self.sound("ui.stonecutter.take_result", 0.5);
            }
            Some(Menu::Anvil(p)) => {
                inv.craft[0] = None;
                inv.craft[1] = inv.craft[1].clone().and_then(|s| s.with(s.count - self.used.min(s.count)));
                self.fx.push(Fx::Forged(p));
            }
            Some(Menu::Entity(..) | Menu::Block(..)) => {
                let n = self.inputs();
                if !self.rule.take(&mut inv.craft[..n]) {
                    return None;
                }
            }
            _ => {
                let n = self.grid_size();
                self.fx.push(Fx::Crafted(out.clone(), inv.craft[..n].to_vec()));
                for s in self.recipes.consume(&mut inv.craft[..n]) {
                    self.give(inv, s);
                }
            }
        }
        self.calc(inv);
        Some(out)
    }

    /// 放回物品栏，放不下就丢出（placeItemBackInInventory）。
    fn give(&mut self, inv: &mut Inventory, s: Stack) {
        let left = inv.add(s.clone(), false);
        if left > 0 {
            self.fx.push(Fx::Throw(Stack { count: left, ..s }));
        }
    }

    /// quickMoveStack 的目标范围。
    fn quick_ranges(&self, i: usize, s: &Stack) -> Vec<MoveTo> {
        let all = self.slots.len();
        match &self.ty {
            Some(t) => (t.quick_move)(i, s).into_iter().map(|m| MoveTo { start: m.start.min(all), end: m.end.min(all), ..m }).filter(|m| m.start < m.end).collect(),
            None => self.own_ranges(i, s).into_iter().map(|(a, b, rev)| MoveTo::new(a, b, rev)).collect(),
        }
    }

    /// 引擎自己的几种菜单的（格子编号，左闭右开，是否倒序）。
    fn own_ranges(&self, i: usize, s: &Stack) -> Vec<(usize, usize, bool)> {
        let (all, id) = (self.slots.len(), s.id);
        if self.menu.is_none() {
            // 护甲先穿到空着的那个盔甲格（InventoryMenu.quickMoveStack：第 8 − 格子号），能戴的再往饰品栏放（CuriosMenu.quickMoveStack）
            let mut v: Vec<_> = crate::wear::armor_slot(id).filter(|_| !self.creative && (9..46).contains(&i)).map(|k| (8 - k, 9 - k, false)).into_iter().collect();
            // 副手空着时，`equippable` 说是副手的（盾牌）放过去
            if !self.creative && (9..45).contains(&i) && sim::armor::equip_slot(s).is_some_and(|k| k == "offhand") {
                v.push((45, 46, false));
            }
            if (9..45).contains(&i) && all > 46 {
                v.push((46, all, false));
            }
            v.push(match i {
                0 => (9, 45, true),
                9..=35 => (36, 45, false),
                36..=44 => (9, 36, false),
                _ => (9, 45, false),
            });
            return v;
        }
        let n = all - 36;
        if i < n {
            let front = matches!(self.slots[i], SlotRef::Craft(_)) || matches!(self.menu, Some(Menu::Furnace(_))) && i < 2;
            return vec![(n, all, !front)];
        }
        let shuffle = if i < n + 27 { (n + 27, all, false) } else { (n, n + 27, false) };
        if let Some(d) = &self.device {
            return d.goes(id).map(|(a, b)| (a, b, false)).into_iter().chain([shuffle]).collect();
        }
        match self.menu {
            Some(Menu::Furnace(_)) => {
                if self.recipes.cook_in(self.block, id).is_some() {
                    vec![(0, 1, false)]
                } else if self.recipes.is_fuel(id) {
                    vec![(1, 2, false)]
                } else {
                    vec![shuffle]
                }
            }
            Some(Menu::Cutter(_)) if self.recipes.cut(id).is_empty() => vec![shuffle],
            Some(Menu::Craft(_) | Menu::Cutter(_) | Menu::Anvil(_)) => vec![(0, n, false), shuffle],
            _ => vec![(0, n, false)],
        }
    }

    /// moveItemStackTo：先补满同种的，再放进第一个空格。返回剩下的。
    fn move_to(&mut self, inv: &mut Inventory, mut s: Stack, m: MoveTo) -> Stack {
        let order: Vec<usize> = if m.reverse { (m.start..m.end).rev().collect() } else { (m.start..m.end).collect() };
        for &k in &order {
            if s.count == 0 {
                break;
            }
            let r = self.slots[k];
            if let Some(d) = self.get_raw(inv, r)
                && d.same(&s)
                && d.count < self.max_for(r, &d)
                && self.may_place(r, &s)
            {
                let n = (self.max_for(r, &d) - d.count).min(s.count);
                self.set(inv, r, d.with(d.count + n));
                s.count -= n;
            }
        }
        if s.count > 0 {
            for &k in &order {
                let r = self.slots[k];
                if self.get_raw(inv, r).is_none() && self.may_place(r, &s) {
                    let n = s.count.min(self.max_for(r, &s));
                    self.set(inv, r, s.with(n));
                    s.count -= n;
                    break;
                }
            }
        }
        s
    }

    fn quick_move(&mut self, inv: &mut Inventory, lv: &mut Level, i: usize) {
        let r = self.slots[i];
        if self.locked(r) || self.logic_move(inv, i) {
            return;
        }
        if r == SlotRef::Result {
            // 一直做到材料用完或放不下
            let first = self.result.clone();
            while let Some(o) = self.result.clone().filter(|o| first.clone().is_some_and(|f| f.same(o))) {
                let Some(&to) = self.quick_ranges(i, &o).first() else { return };
                let mut one = Some(o.clone());
                if o.pending_map() {
                    // 每份各建一张新地图，不会和别的叠：没有空格子就不建
                    if !(to.start..to.end).any(|k| self.get_raw(inv, self.slots[k]).is_none()) {
                        return;
                    }
                    lv.settle_map(&mut one);
                }
                let left = self.move_to(inv, one.unwrap_or_else(|| o.clone()), to);
                if left.count == o.count {
                    return;
                }
                let n = self.inputs();
                if let (Some(Menu::Entity(..)), Rule::Mob(rule)) = (self.menu, &mut self.rule) {
                    rule.result_moved(&inv.craft[..n]);
                }
                self.take_result(inv);
                // 交易的结果格当场又算一次，放不下的那几个就没了（`MerchantMenu.quickMoveStack`）
                if left.count > 0 && !matches!(self.menu, Some(Menu::Entity(..))) {
                    self.fx.push(Fx::Throw(left));
                }
            }
            return;
        }
        for _ in 0..64 {
            let Some(s) = self.get_raw(inv, r) else { return };
            let mut left = s.clone();
            let mut stop = false;
            for m in self.quick_ranges(i, &s) {
                left = self.move_to(inv, s.clone(), m);
                if left.count < s.count {
                    stop = m.stop;
                    break;
                }
            }
            if left.count == s.count {
                return;
            }
            self.set(inv, r, Some(left.clone()));
            // 停下的那一支在原版里返回得早，走不到 `onTake`
            if !stop {
                self.took(r, s);
            }
            if left.count == 0 || stop {
                return;
            }
        }
    }

    /// SWAP：数字键 1–9（key 0..8）/ F（40）对悬停的槽。
    fn swap(&mut self, inv: &mut Inventory, i: usize, key: usize) {
        let r = self.slots[i];
        if self.held == Some(key) || matches!((r, self.held), (SlotRef::Inv(k), Some(h)) if k == h) {
            return;
        }
        if matches!(r, SlotRef::Armor(k) if self.bound[k]) {
            return;
        }
        let own = if key == 40 { SlotRef::Offhand } else { SlotRef::Inv(key) };
        let src = self.get_raw(inv, own);
        if r == SlotRef::Result {
            // 先占住那一格再扣料：退回来的瓶子、桶会往空格子里放（原版也是先 `setItem` 再 `onTake`）
            if src.is_none() && self.result.is_some() {
                self.set(inv, own, self.result.clone());
                self.take_result(inv);
            }
            return;
        }
        match (src, self.get_raw(inv, r)) {
            // 里面有东西就要先拿得出来
            (_, Some(_)) if self.locked(r) => {}
            (None, Some(t)) => {
                self.set(inv, own, Some(t.clone()));
                self.set(inv, r, None);
                self.took(r, t);
            }
            (Some(s), None) => {
                if self.may_place(r, &s) {
                    let n = s.count.min(self.max_for(r, &s));
                    self.set(inv, r, s.with(n));
                    self.set(inv, own, s.with(s.count - n));
                }
            }
            (Some(s), Some(t)) => {
                if self.may_place(r, &s) {
                    let n = s.count.min(self.max_for(r, &s));
                    self.set(inv, r, s.with(n));
                    self.took(r, t.clone());
                    // 放不完的留在原处，换出来的另找地方放，放不下就丢出去
                    if n < s.count {
                        self.set(inv, own, s.with(s.count - n));
                        self.give(inv, t);
                    } else {
                        self.set(inv, own, Some(t));
                    }
                }
            }
            (None, None) => {}
        }
    }

    /// 从 `r` 这一格拿走了 `s`（`Slot.onTake`）。
    fn took(&mut self, r: SlotRef, s: Stack) {
        if let SlotRef::Box(k) = r
            && s.count > 0
            && let Some(f) = self.rule(k).and_then(|m| m.on_take)
        {
            self.fx.push(Fx::Took(f, s));
        }
    }

    /// 物品自己处理了右键：格子里少了的算拿走的（`Slot.safeTake` 会调 `onTake`）。
    fn took_between(&mut self, r: SlotRef, was: Slot, now: Slot) {
        let Some(s) = was else { return };
        let left = match now {
            None => 0,
            Some(n) if n.same(&s) => n.count,
            Some(_) => return,
        };
        self.took(r, Stack { count: s.count.saturating_sub(left), ..s });
    }

    fn throw(&mut self, inv: &mut Inventory, i: usize, all: bool) {
        if inv.carried.is_some() {
            return;
        }
        let r = self.slots[i];
        if r == SlotRef::Show || self.locked(r) {
            return;
        }
        if r == SlotRef::Result {
            // Ctrl+Q：还出同一种东西就接着丢，到原料用完
            let first = self.result.clone().map(|o| o.id);
            while let Some(o) = self.result.clone().filter(|o| Some(o.id) == first).and_then(|_| self.take_result(inv)) {
                self.fx.push(Fx::Throw(o));
                if !all {
                    break;
                }
            }
            return;
        }
        let Some(s) = self.get(inv, r) else { return };
        let n = if all { s.count } else { 1 };
        self.set(inv, r, s.with(s.count - n));
        self.took(r, Stack { count: n, ..s.clone() });
        self.fx.push(Fx::Throw(Stack { count: n, ..s }));
    }

    /// 双击这一格算不算收拢（`canTakeItemForPickAll(EMPTY, slot)`）；不算的，第二下照平常点。
    /// 结果格只有登记了 `pickup_all_result` 的算。
    pub fn double_clicks(&self, r: SlotRef) -> bool {
        self.ty.as_ref().map_or(r != SlotRef::Result, |t| t.pickup_all && (r != SlotRef::Result || t.pickup_all_result))
    }

    fn pickup_all(&mut self, inv: &mut Inventory, i: usize, button: u8) {
        let Some(c) = inv.carried.clone() else { return };
        let r = self.slots[i];
        if self.ty.as_ref().is_some_and(|t| !t.pickup_all) || r != SlotRef::Show && self.get(inv, r).is_some() && !self.locked(r) {
            return;
        }
        let order: Vec<usize> = if button == 0 { (0..self.slots.len()).collect() } else { (0..self.slots.len()).rev().collect() };
        let full = c.max();
        let mut have = c.count;
        for pass in 0..2 {
            for &k in &order {
                if have >= full {
                    break;
                }
                let rr = self.slots[k];
                if rr == SlotRef::Result && self.ty.as_ref().is_some_and(|t| t.pickup_all_result) {
                    // 结果要么整份拿走要么不拿（`Slot.tryRemove`）
                    if let Some(s) = self.result.filter(|s| s.same(&c) && s.count <= full - have) {
                        have += self.take_result(inv).map_or(0, |_| s.count);
                    }
                    continue;
                }
                // 脱不下来的也不收（`Slot.mayPickup`）
                if matches!(rr, SlotRef::Result | SlotRef::Show) || self.locked(rr) {
                    continue;
                }
                if let Some(s) = self.get_raw(inv, rr)
                    && s.same(&c)
                    && (pass == 1 || s.count < full)
                {
                    let n = s.count.min(full - have);
                    have += n;
                    self.set(inv, rr, s.with(s.count - n));
                    self.took(rr, Stack { count: n, ..s });
                }
            }
        }
        inv.carried = c.with(have);
    }

    /// ToolboxItem.overrideOtherStackedOnMe：手上的东西按类塞进工具箱。
    fn toolbox_add(&mut self, inv: &mut Inventory, lv: &mut Level, r: SlotRef) {
        let (Some(b), Some(c)) = (self.get_raw(inv, r), inv.carried.clone()) else { return };
        let mut items = sim::tech::toolbox::contents(&lv.packs, &b);
        let n = sim::tech::toolbox::add_item(&mut items, &c);
        if n == 0 {
            return;
        }
        inv.carried = c.with(c.count - n);
        self.set(inv, r, Some(Stack { tag: lv.pack(items), ..b }));
        self.fx.push(Fx::Out(UiOut::Sound { name: "item.bundle.insert", volume: 0.8, vary: true }));
    }

    /// 右键点格子先问模组物品（`AbstractContainerMenu.tryItemClickBehaviourOverride`）：先手上的，再格子里的。
    /// 返回 true = 它自己办了，不再照平常拿放。
    fn stacked_on(&mut self, inv: &mut Inventory, r: SlotRef) -> bool {
        use sim::item_behavior::{StackClick, of};
        let cur = self.get_raw(inv, r);
        if let Some(me) = inv.carried.clone()
            && let Some(b) = of(me.id)
        {
            let room = |s: &Stack| if self.may_place(r, s) { self.max_for(r, s) } else { 0 };
            let mut c = StackClick { me, other: cur.clone(), room: &room, sound: None };
            if b.override_stacked_on_other(&mut c) {
                let StackClick { me, other, sound, .. } = c;
                inv.carried = Some(me);
                self.set(inv, r, other.clone());
                self.took_between(r, cur, other);
                sound.into_iter().for_each(|(n, v)| self.sound(n, v));
                return true;
            }
        }
        if let Some(me) = cur.clone()
            && let Some(b) = of(me.id)
        {
            let mut c = StackClick { me, other: inv.carried.clone(), room: &|s| s.max(), sound: None };
            if b.override_other_stacked_on_me(&mut c) {
                let StackClick { me, other, sound, .. } = c;
                inv.carried = other;
                self.set(inv, r, Some(me.clone()));
                self.took_between(r, cur, Some(me));
                sound.into_iter().for_each(|(n, v)| self.sound(n, v));
                return true;
            }
        }
        false
    }

    /// 照配方把原料从物品栏挪进格子（ServerPlaceRecipe）。不够就让界面显示红色虚影。
    fn place_recipe(&mut self, inv: &mut Inventory, id: u32, max: bool, creative: bool) {
        let recipes = self.recipes.clone();
        let Some(recipe) = recipe::lookup(&recipes.book, id) else { return };
        let n = self.grid_size();
        let cook = recipe.cook > 0;
        if !match self.menu {
            Some(Menu::Furnace(_)) => cook && match recipe.station {
                Some(name) => name == self.block,
                None => recipe.key[0].iter().any(|&i| recipes.smelt_in(self.block, i).is_some()),
            },
            Some(Menu::Craft(_)) => !cook,
            None => !cook && !self.creative,
            _ => false,
        } {
            return;
        }
        let w = if n == 9 { 3 } else { 2 };
        if !cook && (recipe.w > w || recipe.h > w || recipe.key.len() > w * w) {
            return;
        }
        if !cook {
            (self.chosen, self.grid_was) = (Some(recipe.out.id), None);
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
            if grid.iter().flatten().any(|s| test.add(s.clone(), false) > 0) {
                return;
            }
        }
        let have = recipe::stock(inv.items.iter().chain(&grid));
        let best = recipe::biggest(&recipe.key, &have);
        let spots = if cook { vec![(0, 0)] } else { recipe::spots(recipe, w, w) };
        let used = if best > 0 {
            let same = if cook { grid[0].clone().is_some_and(|s| recipe.key[0].contains(&s.id)) } else { self.result.clone().is_some_and(|s| s.id == recipe.out.id) };
            if same && grid.iter().flatten().any(|s| best.min(s.max() as u32) < s.count as u32 + 1) {
                return;
            }
            let want = match (max, same) {
                (true, _) => best,
                (_, true) => grid.iter().flatten().map(|s| s.count as u32 + 1).min().unwrap_or(1),
                _ => 1,
            };
            let Some(used) = recipe::assign(&recipe.key, &have, want) else { return };
            let cap = used.iter().flatten().map(|&id| max_stack(id) as u32).min().unwrap_or(64).min(want);
            let Some(used) = recipe::assign(&recipe.key, &have, cap) else { return };
            Some((used, cap))
        } else {
            None
        };
        for r in clear {
            if let Some(s) = self.get(inv, r) {
                self.give(inv, s);
                self.set(inv, r, None);
            }
        }
        match used {
            Some((used, count)) => {
                for (cell, k) in spots {
                    let Some(id) = used[k] else { continue };
                    let got = take_plain(inv, id, count as u8);
                    self.set(inv, input[cell], Stack::new(id, got).with(got));
                }
            }
            None => self.fx.push(Fx::Out(UiOut::Ghost(id))),
        }
        self.calc(inv);
    }

    /// 往炉子里添燃料（JEI 的 “+”）。
    fn add_fuel(&mut self, inv: &mut Inventory, id: BlockId, max: bool) {
        let now = self.bag.get(1).cloned().flatten();
        let n = now.clone().map_or(0, |s| s.count);
        if !matches!(self.menu, Some(Menu::Furnace(_))) || !self.recipes.is_fuel(id) || now.is_some_and(|s| s.id != id) {
            return;
        }
        let want = if max { max_stack(id) } else { (n + 1).min(max_stack(id)) };
        let n = n + take_plain(inv, id, want.saturating_sub(n));
        self.set(inv, SlotRef::Box(1), Stack::new(id, n).with(n));
    }

    /// 关掉界面（AbstractContainerMenu.removed）：手上的和合成格里的放回物品栏，放不下就丢出。
    fn removed(&mut self, inv: &mut Inventory) {
        let mut back: Vec<Stack> = inv.carried.take().into_iter().collect();
        back.extend(inv.craft.iter_mut().filter_map(Option::take));
        for s in back {
            self.give(inv, s);
        }
    }
}

/// 从物品栏里拿最多 `want` 个没用过的 `id`，返回拿到几个。
fn take_plain(inv: &mut Inventory, id: BlockId, want: u8) -> u8 {
    let mut got = 0;
    while got < want {
        let Some(s) = inv.items.iter_mut().find(|s| s.as_ref().is_some_and(|s| s.id == id && recipe::plain(s))) else { break };
        got += sim::item::take(s, want - got).map_or(0, |s| s.count);
    }
    got
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use sim::behavior::BlockCtx;

    /// 规则现算的菜单：第 0、1、2 格在容器里，后面 36 格是物品栏。第 0 格只收石头、最多 5 个；
    /// Shift 点把那一格整叠搬到 `to` 这个格子。
    struct Fake {
        to: usize,
    }

    impl MenuLogic for Fake {
        fn slots(&self) -> Option<Vec<MenuSlot>> {
            Some((0..3).map(|k| MenuSlot::container(k, 0, 0)).chain((0..36).map(|k| MenuSlot::player(k, 0, 0))).collect())
        }
        fn may_place(&self, index: usize, s: &Stack) -> bool {
            index != 0 || s.id == world::STONE
        }
        fn max(&self, index: usize, _: &Stack) -> u8 {
            if index == 0 { 5 } else { 64 }
        }
        fn quick_move(&self, index: usize, slots: &mut [Slot]) {
            slots[self.to] = slots[index].take();
        }
        fn still_valid(&self, _: &mut BlockCtx, _: DVec3, _: bool) -> bool {
            true
        }
    }

    /// 开着这种菜单的容器；方块实体只有 `len` 格。
    fn open(to: usize, len: usize) -> Container {
        let l = Fake { to };
        let mut c = Container::own(false, &SlotTable::empty());
        let mut ty = MenuType::of_logic(Arc::new(l));
        ty.slots = ty.logic.as_ref().unwrap().slots().unwrap();
        (c.menu, c.ty, c.bag) = (Some(Menu::Chest(IVec3::ZERO, None)), Some(ty), vec![None; len]);
        c.slots = c.list();
        c
    }

    // 合进 compat-bridge-3 以后：规则现算的菜单，收不收、最多几个问它
    #[test]
    fn 现算的菜单问它收不收() {
        let c = open(1, 3);
        let (stone, dirt) = (Stack::new(world::STONE, 1), Stack::named("dirt", 1).unwrap());
        assert_eq!(c.slots[..4], [SlotRef::Box(0), SlotRef::Box(1), SlotRef::Box(2), SlotRef::Inv(0)]);
        assert_eq!((c.may_place(SlotRef::Box(0), &stone), c.may_place(SlotRef::Box(0), &dirt), c.may_place(SlotRef::Box(1), &dirt)), (true, false, true));
        assert_eq!((c.max_for(SlotRef::Box(0), &stone), c.max_for(SlotRef::Box(1), &stone)), (5, 64));
        // 菜单比方块实体多写的格子什么也不收
        assert!(!open(1, 2).may_place(SlotRef::Box(2), &dirt));
    }

    // Shift 点整个交给它搬；搬到方块实体没有的格子、锁着的格子，整个不算
    #[test]
    fn 现算的菜单shift点交给它搬() {
        let stone = Stack::new(world::STONE, 7);
        let mut inv = Inventory::default();
        inv.items[0] = Some(stone.clone());
        let mut lv = Level::new(1);
        let mut c = open(1, 3);
        c.quick_move(&mut inv, &mut lv, 3);
        assert_eq!((inv.items[0].clone(), c.bag[1].clone()), (None, Some(stone.clone())));
        // 空格子：什么也不做，也不落到平常的搬法里
        c.quick_move(&mut inv, &mut lv, 3);
        assert_eq!((inv.items[0].clone(), c.bag[1].clone()), (None, Some(stone.clone())));

        inv.items[0] = Some(stone.clone());
        let mut c = open(2, 2);
        c.quick_move(&mut inv, &mut lv, 3);
        assert_eq!((inv.items[0].clone(), c.bag.clone()), (Some(stone.clone()), vec![None; 2]), "方块实体没有第 2 格，东西不能没了");

        // 拿着开的那一格动不了
        let mut c = open(4, 3);
        c.held = Some(1);
        inv.items[1] = None;
        c.quick_move(&mut inv, &mut lv, 3);
        assert_eq!((inv.items[0].clone(), inv.items[1].clone()), (Some(stone), None));
    }

    // 数字键往有东西的格子里换：超过格子上限（第 0 格 5 个）的留在快捷栏，换出来的另找地方，没地方就丢出去
    #[test]
    fn 数字键换东西不超过格子上限() {
        let stone = |n| Some(Stack::new(world::STONE, n));
        let dirt = Stack::named("dirt", 3);
        // 快捷栏有几个石头、背包满不满，换完格子里、快捷栏、背包第 1 格各有什么，丢出去几份
        for (n, full, want, thrown) in [
            (7, false, [stone(5), stone(2), dirt.clone()], 0),
            (7, true, [stone(5), stone(2), stone(64)], 1),
            (5, false, [stone(5), dirt.clone(), None], 0),
        ] {
            let (mut c, mut inv) = (open(1, 3), Inventory::default());
            assert_eq!(c.max_for(SlotRef::Box(0), &stone(1).unwrap()), 5, "前提");
            if full {
                inv.items.fill(stone(64));
            }
            (c.bag[0], inv.items[0]) = (dirt.clone(), stone(n));
            c.swap(&mut inv, 0, 0);
            assert_eq!([c.bag[0].clone(), inv.items[0].clone(), inv.items[1].clone()], want, "{n} 个，满 {full}");
            let out: Vec<Stack> = c.fx.iter().filter_map(|f| if let Fx::Throw(s) = f { Some(s.clone()) } else { None }).collect();
            assert_eq!(out, vec![dirt.clone().unwrap(); thrown], "{n} 个，满 {full}");
        }
    }

    // 拖到一半格子少了 27 个：记的是格子本身，不是第几个（原版的 `quickcraftSlots` 装的是 `Slot`），不越界，东西不多不少
    #[test]
    fn 拖到一半格子变少() {
        let two = Some(Stack::new(world::STONE, 2));
        let one = Some(Stack::new(world::STONE, 1));
        // 经过箱子界面里的哪几格、松手后快捷栏第 8、9 格和手上各有什么
        for (slots, want) in [(&[61, 62][..], [one.clone(), one, None]), (&[62], [None, two.clone(), None]), (&[0, 1], [None, None, two.clone()]), (&[0], [None, None, two.clone()])] {
            let mut c = Container::own(false, &SlotTable::empty());
            (c.menu, c.bag) = (Some(Menu::Chest(IVec3::ZERO, None)), vec![None; 27]);
            c.slots = c.list();
            let (mut inv, mut lv) = (Inventory { carried: two.clone(), ..Default::default() }, Level::new(1));
            c.clicked(&mut inv, &mut lv, OUTSIDE, 0, ContainerInput::QuickCraft, false);
            slots.iter().for_each(|&s| c.clicked(&mut inv, &mut lv, s, 1, ContainerInput::QuickCraft, false));
            c.bag.clear();
            c.slots = c.list();
            assert_eq!(c.slots.len(), 36, "前提：格子少了");
            c.clicked(&mut inv, &mut lv, OUTSIDE, 2, ContainerInput::QuickCraft, false);
            assert_eq!([inv.items[7].clone(), inv.items[8].clone(), inv.carried], want, "{slots:?}");
        }
    }

    // 模组说只能看的格子（`Slot.mayPickup`）：按键、丢弃、双击收拢都拿不出来，别的格子照常
    #[test]
    fn 只能看的格子拿不出来() {
        let stone = Some(Stack::new(world::STONE, 7));
        for locked in [true, false] {
            let fresh = || {
                let mut c = open(1, 3);
                c.ty.as_mut().unwrap().slots[1].may_pickup = !locked;
                c.bag[1] = stone.clone();
                assert_eq!(c.locked(c.slots[1]), locked, "前提");
                (c, Inventory::default())
            };
            let left = if locked { stone.clone() } else { None };
            let (mut c, mut inv) = fresh();
            c.swap(&mut inv, 1, 4);
            assert_eq!((c.bag[1].clone(), inv.items[4].clone()), (left.clone(), if locked { None } else { stone.clone() }), "数字键");
            let (mut c, mut inv) = fresh();
            c.throw(&mut inv, 1, true);
            assert_eq!((c.bag[1].clone(), c.fx.len()), (left.clone(), !locked as usize), "丢");
            let (mut c, mut inv) = fresh();
            inv.carried = Some(Stack::new(world::STONE, 1));
            c.pickup_all(&mut inv, 2, 0);
            assert_eq!((c.bag[1].clone(), inv.carried), (left, Some(Stack::new(world::STONE, if locked { 1 } else { 8 }))), "双击");
            // 双击的那一格有东西、又拿不出来，照样收拢别处的
            let (mut c, mut inv) = fresh();
            (inv.carried, inv.items[5]) = (Some(Stack::new(world::STONE, 1)), stone.clone());
            c.pickup_all(&mut inv, 1, 0);
            assert_eq!((c.bag[1].clone(), inv.carried), (stone.clone(), Some(Stack::new(world::STONE, if locked { 8 } else { 1 }))), "双击它自己");
        }
    }
}
