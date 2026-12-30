//! 物品存取能力（openspec 变更 mod-menus，design.md D7、D8）。
//!
//! 照 NeoForge 26.3 `RegisterCapabilitiesEvent`、`Capabilities.Item.BLOCK`、`ResourceHandler<ItemResource>`、
//! `VanillaInventoryCodeHooks`。有意不照搬的地方：处理器没有自己的状态（状态都在方块实体里），所以是 `&'static`；
//! 没有事务，放和抽直接生效，返回实际动了多少。

use crate::item::{Slot, Stack};
use crate::place::{DOWN, Edits};
use glam::IVec3;
use world::{BlockId, Identifier};

/// 只读地看处理器那一格。
pub struct HandlerView<'e, 'a> {
    pub(crate) e: &'e Edits<'a>,
    pub pos: IVec3,
}

impl HandlerView<'_, '_> {
    /// 这一格是什么方块。
    pub fn state(&self) -> BlockId {
        self.e.get(self.pos)
    }

    /// 这一格方块实体的格子；没有方块实体时是空的。
    pub fn items(&self) -> &[Slot] {
        self.e.lv.entities.get(&self.pos).map_or(&[], |b| &b.items)
    }

    /// 这一格方块实体的四个数（`BlockEntity::data`）；没有方块实体时都是 0。
    pub fn numbers(&self) -> [u16; 4] {
        self.e.lv.entities.get(&self.pos).map_or([0; 4], |b| b.data)
    }

    /// 这一格方块实体自己的数据。
    pub fn data<T: 'static>(&self) -> Option<&T> {
        self.e.lv.entities.get(&self.pos)?.extra.get()
    }
}

/// 处理器放、抽时能动的世界：可以当 [`crate::behavior::BlockCtx`] 用。
pub struct HandlerCtx<'e, 'a> {
    pub(crate) e: &'e mut Edits<'a>,
    pub pos: IVec3,
}

impl<'a> HandlerCtx<'_, 'a> {
    pub fn view(&self) -> HandlerView<'_, 'a> {
        HandlerView { e: self.e, pos: self.pos }
    }

    pub fn level(&mut self) -> crate::behavior::BlockCtx<'_, 'a> {
        crate::behavior::BlockCtx { e: self.e }
    }
}

/// 物品处理器（NeoForge `ResourceHandler<ItemResource>`）。默认实现存取这一格方块实体的格子
/// （`ItemStacksResourceHandler`）。
pub trait ItemHandler: Send + Sync + 'static {
    /// 有几格（`size`）。
    fn size(&self, c: &HandlerView) -> usize {
        c.items().len()
    }

    /// 第 `index` 格是什么、多少（`getResource`、`getAmountAsLong`）。
    fn get(&self, c: &HandlerView, index: usize) -> Slot {
        c.items().get(index).cloned().flatten()
    }

    /// 第 `index` 格最多放多少 `stack`（`getCapacityAsLong`）；`stack` 是 None 时按空格子算。
    fn capacity(&self, c: &HandlerView, index: usize, stack: Option<&Stack>) -> u32 {
        let _ = (c, index);
        stack.map_or(99, |s| s.max() as u32)
    }

    /// 第 `index` 格收不收（`isValid`）。
    fn is_valid(&self, c: &HandlerView, index: usize, stack: &Stack) -> bool {
        let _ = (c, index, stack);
        true
    }

    /// 往第 `index` 格放 `amount` 个 `stack`，返回放进去几个（`insert`）。
    fn insert(&self, c: &mut HandlerCtx, index: usize, stack: &Stack, amount: u32) -> u32 {
        let v = c.view();
        if index >= self.size(&v) || !self.is_valid(&v, index, stack) {
            return 0;
        }
        let cur = self.get(&v, index);
        if cur.clone().is_some_and(|s| !s.same(stack)) {
            return 0;
        }
        let have = cur.map_or(0, |s| s.count as u32);
        let n = amount.min(self.capacity(&v, index, Some(stack)).min(u8::MAX as u32).saturating_sub(have));
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, index, stack.with((have + n) as u8)) {
            return 0;
        }
        n
    }

    /// 从第 `index` 格抽 `amount` 个 `stack`，返回抽出来几个（`extract`）。
    fn extract(&self, c: &mut HandlerCtx, index: usize, stack: &Stack, amount: u32) -> u32 {
        let Some(cur) = self.get(&c.view(), index).filter(|s| s.same(stack)) else { return 0 };
        let n = amount.min(cur.count as u32);
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, index, cur.with(cur.count - n as u8)) {
            return 0;
        }
        n
    }
}

/// 全用默认实现的处理器（`ItemStacksResourceHandler`）：每格都收、都能抽。
pub struct ItemStacksHandler;

impl ItemHandler for ItemStacksHandler {}

/// 按方块状态和面给处理器（`ICapabilityProvider`）；面是 `sim::place` 的方向编号，None 是不分面。返回 None = 这个面没有。
pub type ItemProvider = fn(state: BlockId, side: Option<usize>) -> Option<&'static dyn ItemHandler>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    BlockEntity(Identifier),
    Block(u16),
}

/// 登记过的物品能力，按登记的先后。存在事件总线的扩展槽里。
#[derive(Default)]
pub(crate) struct ItemHandlers(Vec<(Target, ItemProvider)>);

impl ItemHandlers {
    pub(crate) fn add_block_entity(&mut self, id: Identifier, f: ItemProvider) {
        self.0.push((Target::BlockEntity(id), f));
    }

    pub(crate) fn add_block(&mut self, block: u16, f: ItemProvider) {
        self.0.push((Target::Block(block), f));
    }

    /// 登记里没有注册过的方块实体类型。
    pub(crate) fn unknown(&self, known: impl Fn(Identifier) -> bool) -> Vec<Identifier> {
        self.0.iter().filter_map(|(t, _)| if let Target::BlockEntity(id) = t { Some(*id) } else { None }).filter(|id| !known(*id)).collect()
    }
}

/// `ResourceHandlerUtil.getRedstoneSignalFromResourceHandler`：只对有东西的格子求平均（和容器的算法不一样，照源码）。
fn handler_signal(h: &dyn ItemHandler, v: &HandlerView) -> u8 {
    let (mut sum, mut n) = (0.0f32, 0);
    for i in 0..h.size(v) {
        if let Some(s) = h.get(v, i).filter(|s| s.count > 0) {
            let cap = h.capacity(v, i, Some(&s));
            if cap > 0 {
                sum += (s.count as f32 / cap as f32).min(1.0);
                n += 1;
            }
        }
    }
    if n == 0 {
        return 0;
    }
    // Mth.lerpDiscrete(p, 0, 15)：floor(p × 14) 加上（p > 0 时）1
    let p = sum / n as f32;
    (p * 14.0).floor() as u8 + (p > 0.0) as u8
}

/// 比较器读数时看到的世界（只读）。
pub struct ComparatorCtx<'e, 'a> {
    pub(crate) e: &'e Edits<'a>,
}

impl ComparatorCtx<'_, '_> {
    pub fn get(&self, p: IVec3) -> BlockId {
        self.e.get(p)
    }

    /// 按 `pos` 这一格方块实体的格子算（`AbstractContainerMenu.getRedstoneSignalFromBlockEntity`）。
    pub fn signal_from_container(&self, pos: IVec3) -> u8 {
        self.e.lv.entities.get(&pos).map_or(0, |b| crate::redstone::fullness(b.items.iter()))
    }

    /// 按 `pos` 这一格 `side` 面的物品处理器算（`ResourceHandlerUtil.getRedstoneSignalFromResourceHandler`）；没有处理器是 0。
    pub fn signal_from_handler(&self, pos: IVec3, side: Option<usize>) -> u8 {
        self.e.item_handler(pos, side).map_or(0, |h| handler_signal(h, &HandlerView { e: self.e, pos }))
    }

    /// `pos` 这一格方块实体自己的数据。
    pub fn data<T: 'static>(&self, pos: IVec3) -> Option<&T> {
        self.e.lv.entities.get(&pos)?.extra.get()
    }

    /// `pos` 这一格方块实体的四个数（`BlockEntity::data`）；没有方块实体时都是 0。
    pub fn numbers(&self, pos: IVec3) -> [u16; 4] {
        self.e.lv.entities.get(&pos).map_or([0; 4], |b| b.data)
    }

    /// `pos` 这一格方块实体的格子；没有方块实体时是空的。
    pub fn items(&self, pos: IVec3) -> &[Slot] {
        self.e.lv.entities.get(&pos).map_or(&[], |b| &b.items)
    }
}

impl Edits<'_> {
    /// `p` 这一格 `side` 面的物品处理器（`level.getCapability(Capabilities.Item.BLOCK, pos, side)`）：按登记的先后，
    /// 第一个返回了处理器的。没登记过的是 None（原版容器不在这里，漏斗直接按容器存取）。
    pub fn item_handler(&self, p: IVec3, side: Option<usize>) -> Option<&'static dyn ItemHandler> {
        let list = &self.lv.hooks.ext::<ItemHandlers>()?.0;
        let id = self.get(p);
        let block = world::blocks::reg().state(id).block;
        let ty = crate::block_entity::of(block).map(|t| t.id);
        list.iter()
            .filter(|(t, _)| match *t {
                Target::BlockEntity(i) => ty == Some(i),
                Target::Block(b) => b == block,
            })
            .find_map(|(_, f)| f(id, side))
    }

    /// 地形里带来的方块还没有方块实体，往里放东西之前先建上。
    fn wake(&mut self, p: IVec3) {
        if crate::block_entity::of_state(self.get(p)).is_some() {
            self.entity(p);
        }
    }

    /// 往 `p` 这一格 `side` 面的处理器放 `stack`，从第 0 格起挨个试（`ResourceHandler.insert` 不带格子编号的那个），返回放进去几个。
    pub fn handler_insert(&mut self, p: IVec3, side: Option<usize>, stack: &Stack) -> u32 {
        let Some(h) = self.item_handler(p, side) else { return 0 };
        self.wake(p);
        let mut c = HandlerCtx { e: self, pos: p };
        let (n, want) = (h.size(&c.view()), stack.count as u32);
        let mut done = 0;
        for i in 0..n {
            if done >= want {
                break;
            }
            done += h.insert(&mut c, i, stack, want - done).min(want - done);
        }
        done
    }

    /// 往第 `index` 格放（测试和模组用；游戏里漏斗走 [`Self::handler_insert`]）。
    pub fn handler_insert_at(&mut self, p: IVec3, side: Option<usize>, index: usize, stack: &Stack, amount: u32) -> u32 {
        self.wake(p);
        self.item_handler(p, side).map_or(0, |h| h.insert(&mut HandlerCtx { e: self, pos: p }, index, stack, amount))
    }

    /// 从第 `index` 格抽。
    pub fn handler_extract_at(&mut self, p: IVec3, side: Option<usize>, index: usize, stack: &Stack, amount: u32) -> u32 {
        self.item_handler(p, side).map_or(0, |h| h.extract(&mut HandlerCtx { e: self, pos: p }, index, stack, amount))
    }

    /// 漏斗 `p` 往 `q` 的 `side` 面的处理器放 1 个（`VanillaInventoryCodeHooks.insertHook`）：漏斗的第一个放得进的格子。
    pub(crate) fn hopper_into_handler(&mut self, p: IVec3, q: IVec3, side: usize) -> bool {
        if self.item_handler(q, Some(side)).is_none() {
            return false;
        }
        for i in 0..self.entity(p).items.len() {
            let Some(s) = self.entity(p).items[i].clone() else { continue };
            if self.handler_insert(q, Some(side), &Stack { count: 1, ..s.clone() }) == 1 {
                self.entity(p).items[i] = s.with(s.count - 1);
                return true;
            }
        }
        false
    }

    /// 漏斗 `p` 从上面 `q` 的处理器抽 1 个（`VanillaInventoryCodeHooks.extractHook`）：第一个抽得动、自己也装得下的格子。
    pub(crate) fn hopper_from_handler(&mut self, p: IVec3, q: IVec3, h: &'static dyn ItemHandler) -> bool {
        let n = h.size(&HandlerView { e: self, pos: q });
        for i in 0..n {
            let Some(s) = h.get(&HandlerView { e: self, pos: q }, i) else { continue };
            let one = Stack { count: 1, ..s.clone() };
            if crate::item::insert(&mut self.entity(p).items.clone(), one.clone()) != 0 {
                continue;
            }
            if h.extract(&mut HandlerCtx { e: self, pos: q }, i, &s, 1) == 1 {
                crate::item::insert(&mut self.entity(p).items, one);
                return true;
            }
        }
        false
    }

    /// 漏斗上面那一格的处理器（`HopperBlockEntity.getSourceContainerOrHandler`，面是下面）。
    pub(crate) fn handler_above(&self, q: IVec3) -> Option<&'static dyn ItemHandler> {
        self.item_handler(q, Some(DOWN))
    }
}
