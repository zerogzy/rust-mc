//! 模组的菜单类型（openspec 变更 mod-menus，design.md D1、D2）。
//!
//! 照 26.3 `MenuType`、`AbstractContainerMenu`、`Slot`。有意不照搬的地方：原版每打开一次就造一个菜单对象、两端各存一份再
//! 同步；这里界面直接读写方块实体，菜单只是一份数据：格子怎么排、收什么、Shift 点击往哪搬。
//!
//! 注册用 [`crate::hooks::Registrar::menu_type`]，建好以后从事件总线取（[`MenuTypes::of`]）。

use crate::behavior::BlockCtx;
use crate::block_menu::{BlockMenu, BlockMenuFn};
use crate::hooks::Hooks;
use crate::item::{Slot, Stack};
use crate::place::Edits;
use crate::uses::Menu;
use glam::{DVec3, IVec3};
use std::sync::Arc;
use world::Identifier;

/// 玩家物品栏能放进菜单的格子数：0..9 快捷栏，9..36 背包（26.3 `Inventory` 的编号）。
pub const PLAYER_SLOTS: u8 = 36;

/// 格子指向哪里。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotAt {
    /// 方块实体的第几格。
    Container(u8),
    /// 玩家物品栏的第几格：0..9 快捷栏，9..36 背包。
    Player(u8),
    /// 第几个原料格：东西跟着界面走，关掉时还给玩家（工作台、铁砧、商人）。只用在对着生物的菜单
    /// （[`crate::entity_menu`]）和对着方块的合成菜单（[`crate::block_menu`]）里。
    Input(u8),
    /// 结果格：只能整份拿走。同上。
    Result,
}

/// 原料格最多几个（工作台有 9 个）。
pub const INPUT_SLOTS: u8 = 9;

/// 菜单里的一个格子（照 26.3 `Slot`）。位置是 16×16 图标的左上角，相对界面左上角。
#[derive(Clone, Copy, Debug)]
pub struct MenuSlot {
    pub at: SlotAt,
    pub x: i16,
    pub y: i16,
    /// 收不收这样东西（`Slot.mayPlace`）；None = 都收。只对容器格子起作用。
    pub may_place: Option<fn(&Stack) -> bool>,
    /// 看容器里现在有什么决定收不收（`Container.canPlaceItem`）：第二个参数是方块实体的全部格子。和上面那条都要过。
    pub can_place_item: Option<fn(&Stack, &[Slot]) -> bool>,
    /// 每格最多几个（`Slot.getMaxStackSize`）；None = 按物品自己的上限。只对容器格子起作用。
    pub max: Option<u8>,
    /// 拿不拿得走（`Slot.mayPickup`）；假的只能看。
    pub may_pickup: bool,
    /// 玩家从这一格拿走东西以后（`Slot.onTake`）。
    pub on_take: Option<TakeFn>,
    /// 空着时画的精灵（`Slot.getNoItemIcon`），比如 `minecraft:container/slot/potion`。只对容器格子起作用。
    pub no_item_icon: Option<&'static str>,
}

/// 「拿走时」的回调：正在处理的那个玩家拿走了什么、几个。漏斗抽走的不算。
pub type TakeFn = fn(&mut crate::level::Level, &Stack);

impl MenuSlot {
    /// 容器第 `index` 格，画在 (x, y)。
    pub fn container(index: u8, x: i16, y: i16) -> Self {
        Self::of(SlotAt::Container(index), x, y)
    }

    /// 玩家物品栏第 `index` 格，画在 (x, y)。
    pub fn player(index: u8, x: i16, y: i16) -> Self {
        Self::of(SlotAt::Player(index), x, y)
    }

    /// 第 `index` 个原料格，画在 (x, y)。收什么问菜单规则的 `may_place`。
    pub fn input(index: u8, x: i16, y: i16) -> Self {
        Self::of(SlotAt::Input(index), x, y)
    }

    /// 结果格，画在 (x, y)。
    pub fn result(x: i16, y: i16) -> Self {
        Self::of(SlotAt::Result, x, y)
    }

    fn of(at: SlotAt, x: i16, y: i16) -> Self {
        Self { at, x, y, may_place: None, can_place_item: None, max: None, may_pickup: true, on_take: None, no_item_icon: None }
    }

    /// 只收 `f` 说行的（`Slot.mayPlace`）。
    pub fn may_place(mut self, f: fn(&Stack) -> bool) -> Self {
        self.may_place = Some(f);
        self
    }

    /// 容器自己的规矩，要看里面现在有什么（`Container.canPlaceItem`）。
    pub fn can_place_item(mut self, f: fn(&Stack, &[Slot]) -> bool) -> Self {
        self.can_place_item = Some(f);
        self
    }

    /// 只能看：放不进去、拿不走（`mayPlace`、`mayPickup` 都是假的）。
    pub fn display_only(self) -> Self {
        Self { may_place: Some(|_| false), may_pickup: false, ..self }
    }

    /// 玩家拿走东西以后调 `f`（`Slot.onTake`）。只对容器格子起作用。
    pub fn on_take(mut self, f: TakeFn) -> Self {
        self.on_take = Some(f);
        self
    }

    /// 空着时画精灵 `sprite`（`Slot.getNoItemIcon`）。
    pub fn no_item_icon(mut self, sprite: &'static str) -> Self {
        self.no_item_icon = Some(sprite);
        self
    }

    /// 每格最多 `n` 个（`Slot.getMaxStackSize`）。
    pub fn max_stack_size(mut self, n: u8) -> Self {
        self.max = Some(n);
        self
    }
}

/// 往第 `start` 到 `end - 1` 个格子搬，`reverse` 时从后往前（`AbstractContainerMenu.moveItemStackTo` 的三个参数）。
/// 数的是菜单里的第几个格子，不是容器的第几格。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveTo {
    pub start: usize,
    pub end: usize,
    pub reverse: bool,
    /// 这一段搬动了就结束，不再搬剩下的（`quickMoveStack` 搬动以后就返回 `EMPTY` 的）。
    pub stop: bool,
}

impl MoveTo {
    pub fn new(start: usize, end: usize, reverse: bool) -> Self {
        Self { start, end, reverse, stop: false }
    }

    /// 见 [`Self::stop`]。
    pub fn then_stop(self) -> Self {
        Self { stop: true, ..self }
    }
}

/// Shift 点击的搬法（`AbstractContainerMenu.quickMoveStack`）：点的是菜单里第几个格子、里面是什么，返回依次尝试的几段；
/// 一段搬动了就不试后面的。
pub type QuickMoveFn = fn(index: usize, stack: &Stack) -> Vec<MoveTo>;

/// 规则由代码现算的菜单（compat-bridge-3 design.md D5）：格子、收什么、怎么搬都在打开以后问它，类型里写死的那份不用。
/// 一次只开着一个菜单，问的都是开着的那个。`index` 是 [`MenuLogic::slots`] 给的第几个格子。
pub trait MenuLogic: Send + Sync {
    /// 界面打开时问一次：格子。None = 打不开。
    fn slots(&self) -> Option<Vec<MenuSlot>>;
    /// 收不收（`Slot.mayPlace`）。
    fn may_place(&self, index: usize, stack: &Stack) -> bool;
    /// 放这样东西最多几个（`Slot.getMaxStackSize(ItemStack)`）。
    fn max(&self, index: usize, stack: &Stack) -> u8;
    /// Shift 点第 `index` 个格子。`slots` 是全部格子现在的东西，改成搬完以后的。
    fn quick_move(&self, index: usize, slots: &mut [Slot]);
    /// 每刻问一次还能不能开着（`AbstractContainerMenu.stillValid`）。`eye` 是玩家眼睛的位置。
    fn still_valid(&self, c: &mut BlockCtx, eye: DVec3, creative: bool) -> bool;
}

impl std::fmt::Debug for dyn MenuLogic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MenuLogic")
    }
}

/// 菜单类型（照 26.3 `MenuType`）。
#[derive(Clone, Debug)]
pub struct MenuType {
    /// 格子，按 `addSlot` 的先后。
    pub slots: Vec<MenuSlot>,
    pub quick_move: QuickMoveFn,
    /// 有的话，上面两个不用，全部问它。
    pub logic: Option<Arc<dyn MenuLogic>>,
    /// 双击能把同样的东西都收到手上（`canTakeItemForPickAll`）。
    pub pickup_all: bool,
    /// 双击也从结果格里拿：原版没改 `canTakeItemForPickAll` 的菜单（织布机）。
    pub pickup_all_result: bool,
    /// 有的话是对着方块的合成菜单：打开时造一份规则。
    pub block_rule: Option<BlockMenuFn>,
}

impl MenuType {
    pub fn new(slots: Vec<MenuSlot>, quick_move: QuickMoveFn) -> Self {
        Self { slots, quick_move, logic: None, pickup_all: true, pickup_all_result: false, block_rule: None }
    }

    /// 对着方块的合成菜单（[`crate::block_menu`]）：每个玩家打开时造一份规则，方块不用带方块实体。
    pub fn block_rule(mut self, rule: BlockMenuFn) -> Self {
        self.block_rule = Some(rule);
        self
    }

    /// 规则全部由 `logic` 现算。
    pub fn of_logic(logic: Arc<dyn MenuLogic>) -> Self {
        Self { logic: Some(logic), ..Self::new(Vec::new(), |_, _| Vec::new()) }
    }

    /// 双击什么也不收（`canTakeItemForPickAll` 总是假的，`MerchantMenu`）。
    pub fn no_pickup_all(mut self) -> Self {
        self.pickup_all = false;
        self
    }

    /// 双击收拢时结果格也算（`canTakeItemForPickAll` 总是真的，`LoomMenu`）。
    pub fn pickup_all_result(mut self) -> Self {
        self.pickup_all_result = true;
        self
    }

    /// 有几个原料格。
    pub fn inputs(&self) -> usize {
        self.slots.iter().filter_map(|s| if let SlotAt::Input(k) = s.at { Some(k as usize + 1) } else { None }).max().unwrap_or(0)
    }

    /// 接着排玩家物品栏的 36 格（26.3 `AbstractContainerMenu.addStandardInventorySlots`）：背包三排左上角在 (x, y)，
    /// 快捷栏在它下面 58 像素。
    pub fn standard_inventory_slots(mut self, x: i16, y: i16) -> Self {
        self.slots.extend((0..27).map(|k| MenuSlot::player(9 + k, x + (k % 9) as i16 * 18, y + (k / 9) as i16 * 18)));
        self.slots.extend((0..9).map(|k| MenuSlot::player(k, x + k as i16 * 18, y + 58)));
        self
    }
}

/// 注册好的菜单类型的句柄。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MenuKey(pub(crate) u16);

impl MenuKey {
    /// 注册失败时返回的（启动会失败，不会真用到）。
    pub(crate) const NONE: MenuKey = MenuKey(u16::MAX);

    /// 注册顺序里第几个。走网络用：两端的模组名单一样，编号就一样。
    pub fn index(self) -> u16 {
        self.0
    }

    /// 没有这一个也行，查的时候查不到。
    pub fn from_index(n: u16) -> MenuKey {
        MenuKey(n)
    }
}

/// 全部菜单类型，按注册顺序。存在事件总线的扩展槽里。
#[derive(Debug, Default)]
pub struct MenuTypes(Vec<(Identifier, MenuType)>);

impl MenuTypes {
    /// 建好的事件总线里的菜单类型；没有模组注册过时是空表。
    pub fn of(hooks: &Hooks) -> &MenuTypes {
        static EMPTY: MenuTypes = MenuTypes(Vec::new());
        hooks.ext::<MenuTypes>().unwrap_or(&EMPTY)
    }

    pub fn get(&self, key: MenuKey) -> Option<&MenuType> {
        self.0.get(key.0 as usize).map(|t| &t.1)
    }

    /// 完整 id（`ns:path`）。
    pub fn id(&self, key: MenuKey) -> Option<Identifier> {
        self.0.get(key.0 as usize).map(|t| t.0)
    }

    /// 按完整 id 查。
    pub fn by_name(&self, id: &str) -> Option<MenuKey> {
        self.0.iter().position(|t| t.0.as_str() == id).map(|i| MenuKey(i as u16))
    }

    /// 检查并加一种；报错里含有 id。
    pub(crate) fn add(&mut self, id: Identifier, ty: MenuType) -> Result<MenuKey, String> {
        if self.by_name(id.as_str()).is_some() {
            return Err(format!("菜单类型 {id}：这个 id 已经注册过了"));
        }
        for s in &ty.slots {
            if let SlotAt::Player(k) = s.at
                && k >= PLAYER_SLOTS
            {
                return Err(format!("菜单类型 {id}：格子指向玩家物品栏第 {k} 格，只能是 0 到 35"));
            }
            if let SlotAt::Input(k) = s.at
                && k >= INPUT_SLOTS
            {
                return Err(format!("菜单类型 {id}：格子指向第 {k} 个原料格，只能是 0 到 8"));
            }
        }
        self.0.push((id, ty));
        Ok(MenuKey(self.0.len() as u16 - 1))
    }
}

impl BlockCtx<'_, '_> {
    /// 让做这件事的玩家打开菜单 `menu`，对着 `pos` 这一格的方块实体（26.3 `Player.openMenu`），在右键处理里调。
    /// 界面是客户端给这种菜单注册的那个。`pos` 不是带模组方块实体的方块时什么也不做（写一条警告）；
    /// 登记了 [`MenuType::block_rule`] 的不要方块实体。
    pub fn open_menu(&mut self, pos: IVec3, menu: MenuKey) {
        if MenuTypes::of(&self.e.lv.hooks).get(menu).is_some_and(|t| t.block_rule.is_some()) {
            self.e.open_menu = Some(Menu::Block(pos, menu, self.e.get(pos)));
        } else if crate::block_entity::of_state(self.e.get(pos)).is_some() {
            self.e.open_menu = Some(Menu::Mod(pos, menu));
        } else {
            world::log::warn(format!("open_menu：({},{},{}) 不是带模组方块实体的方块，不打开", pos.x, pos.y, pos.z));
        }
    }
}

impl Edits<'_> {
    /// 规则现算的菜单还能不能开着，界面开着时每刻问一次（`ServerPlayer.tick`）。
    pub fn menu_still_valid(&mut self, logic: &dyn MenuLogic, eye: DVec3, creative: bool) -> bool {
        logic.still_valid(&mut BlockCtx { e: self }, eye, creative)
    }

    /// 点完以后让合成菜单的规则办它要对世界做的事。
    pub fn block_menu_commit(&mut self, rule: &mut dyn BlockMenu, pos: IVec3) {
        rule.commit(&mut BlockCtx { e: self }, pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: usize, _: &Stack) -> Vec<MoveTo> {
        Vec::new()
    }

    #[test]
    fn 玩家物品栏的排法() {
        let t = MenuType::new(vec![MenuSlot::container(0, 1, 2)], none).standard_inventory_slots(8, 84);
        assert_eq!(t.slots.len(), 37);
        let at = |i: usize| (t.slots[i].at, t.slots[i].x, t.slots[i].y);
        assert_eq!(at(1), (SlotAt::Player(9), 8, 84));
        assert_eq!(at(27), (SlotAt::Player(35), 152, 120));
        assert_eq!(at(28), (SlotAt::Player(0), 8, 142));
        assert_eq!(at(36), (SlotAt::Player(8), 152, 142));
    }

    #[test]
    fn 重名和编号超出报错带名字() {
        let id = |s: &str| Identifier::parse(s).unwrap();
        let mut t = MenuTypes::default();
        assert_eq!(t.add(id("a:x"), MenuType::new(vec![], none)), Ok(MenuKey(0)));
        assert!(t.add(id("a:x"), MenuType::new(vec![], none)).unwrap_err().contains("a:x"));
        assert!(t.add(id("a:y"), MenuType::new(vec![MenuSlot::player(36, 0, 0)], none)).unwrap_err().contains("a:y"));
        assert!(t.add(id("a:z"), MenuType::new(vec![MenuSlot::input(9, 0, 0)], none)).unwrap_err().contains("a:z"));
        assert_eq!(t.by_name("a:x"), Some(MenuKey(0)));
        assert_eq!(t.by_name("a:y"), None);
        assert!(t.get(MenuKey::NONE).is_none());
    }
}
