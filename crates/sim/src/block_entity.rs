//! 模组方块实体类型（openspec 变更 mod-item-blockentity，design.md D4、D5、D7、D8）。
//!
//! 照 26.3 `BlockEntityType`（`validBlocks`）、`EntityBlock.newBlockEntity`、`BaseContainerBlockEntity`（`getContainerSize`、
//! `getDefaultName`）、`ContainerOpenersCounter`（`onOpen`、`onClose`）。
//!
//! 有意不照搬的地方（design.md D4）：原版每个方块实体是一个类的实例，由 `newBlockEntity` 造出来；这里模组给的是"类型的
//! 数据"（带哪些方块、几格、标题、开关回调），世界里的记录仍是 [`crate::level::BlockEntity`]，存档、掉落、界面都认它，
//! 存档格式不变。要挂自己的数据用附件。
//!
//! 全部模组注册完以后检查（格子数、方块重复、方块没注册），建一张按方块下标的表，随注册表一起装（冻结）。

use crate::behavior::BlockCtx;
use crate::hooks::BlockKey;
use glam::IVec3;
use std::sync::OnceLock;
use world::BlockId;
use world::blocks::Registry;
use world::id::Identifier;

mod data;
pub(crate) use data::fit;
pub use data::{BlockEntityData, Extra, Tag, fresh_extra, fresh_extra_of};

/// 开关回调（`ContainerOpenersCounter.onOpen`、`onClose`）：参数是方块实体所在的格子，方块状态用 `c.get(pos)` 取。
pub type OpenerFn = fn(&mut BlockCtx, IVec3);

/// 一种方块实体（照 26.3 `BlockEntityType` 加 `BaseContainerBlockEntity` 的两个方法）。
#[derive(Clone, Debug)]
pub struct BlockEntityType {
    /// 带它的方块（`BlockEntityType.validBlocks`）。
    pub blocks: Vec<BlockKey>,
    /// 格子数（`getContainerSize`）：9 的倍数，9..=54；有自己菜单的（[`Self::with_menu`]）1..=54 都行。
    pub slots: u8,
    /// 有自己的菜单：不用箱子界面打开，格子数不必是 9 的倍数。
    pub own_menu: bool,
    /// 容器标题的翻译键（`getDefaultName`）。
    pub title: &'static str,
    /// 没人开着时有人打开（`ContainerOpenersCounter.onOpen`）。
    pub on_open: Option<OpenerFn>,
    /// 最后一个开着的人关上（`ContainerOpenersCounter.onClose`）。
    pub on_close: Option<OpenerFn>,
    /// 有人关上，还有别人开着；关上的是正在处理的那个玩家。
    pub on_leave: Option<OpenerFn>,
    /// 每刻回调（`EntityBlock.getTicker`，mod-menus design.md D5）。
    pub ticker: Option<TickerFn>,
    /// 自己的数据刚建出来时的样子（mod-menus design.md D4）。
    pub data: Option<fn() -> Extra>,
    /// 实现了 `Container`：漏斗、投掷器直接存取格子。
    pub container: bool,
    /// 挖掉时掉的方块物品带着自定义名字（战利品表里 `copy_components` 带 `custom_name`）。
    pub copies_name: bool,
    /// 挖掉时掉的方块物品就是中键拿到的那样（战利品表里 `copy_components` 的 `source` 是 `block_entity`）。
    pub copies_components: bool,
    /// 拆掉之前（26.3 `BlockEntity.preRemoveSideEffects`）：这一格已经是新方块，方块实体还在。
    pub pre_remove: Option<TickerFn>,
    /// 方块实体作废时释放外部缓存；命令跳过拆除副作用时也要调用。
    pub invalidate: Option<TickerFn>,
    /// 格子里的东西和自己的数据给看得到它的客户端（`BlockEntity.getUpdateTag`，原版默认是空的）。
    pub synced: bool,
    /// 上面那份里不带格子里的东西（只给有几格）。
    pub hide_items: bool,
    /// 中键、[`Self::copies_components`] 拿到什么：原版方块没有模组的行为可问，写在类型上。
    pub clone_item: Option<CloneItemFn>,
    /// 方块不画烘好的模型，只由渲染器画（`RenderShape.INVISIBLE`）。
    pub renders_block: bool,
    /// 见 [`Self::drops_components`]；None = 全留。
    pub drops_components: Option<&'static [&'static str]>,
    /// 见 [`Self::nbt`]；没写的命令看不到自己的数据。
    pub nbt: Option<(SaveNbtFn, LoadNbtFn)>,
}

/// 把方块实体自己的数据写进命令的 NBT。
pub type SaveNbtFn = fn(&crate::level::BlockEntity, &mut crate::commands::nbt::Compound);
/// 从命令的 NBT 读回来；没写的键回到默认值。
pub type LoadNbtFn = fn(&mut crate::level::BlockEntity, &crate::commands::nbt::Compound);

/// 照方块实体拿一个物品（`Block.getCloneItemStack`）：方块状态、这一格的方块实体。
pub type CloneItemFn = fn(BlockId, Option<&crate::level::BlockEntity>) -> crate::item::Slot;

/// 每刻回调（`BlockEntityTicker.tick`）：方块实体所在的格子、方块状态。
pub type TickerFn = fn(&mut BlockCtx, IVec3, BlockId);

impl BlockEntityType {
    /// 没有回调、没有自己的数据的容器类型。
    pub fn new(blocks: Vec<BlockKey>, slots: u8, title: &'static str) -> Self {
        Self { blocks, slots, own_menu: false, title, on_open: None, on_close: None, on_leave: None, ticker: None, data: None, container: true, copies_name: false, copies_components: false, synced: false, hide_items: false, pre_remove: None, invalidate: None, clone_item: None, renders_block: false, drops_components: None, nbt: None }
    }

    /// 有自己菜单的容器类型：右键里用 [`BlockCtx::open_menu`] 打开，格子数 1..=54。
    pub fn with_menu(blocks: Vec<BlockKey>, slots: u8, title: &'static str) -> Self {
        Self { own_menu: true, ..Self::new(blocks, slots, title) }
    }

    /// 中键和挖掉时掉的方块物品由 `f` 给（`getCloneItemStack` 加战利品表的 `copy_components`）。
    pub fn clone_item(mut self, f: CloneItemFn) -> Self {
        (self.clone_item, self.copies_components) = (Some(f), true);
        self
    }

    /// 挖掉时掉的物品上只留这几种组件（战利品表里 `copy_components` 的 `include`）；中键不管。
    pub fn drops_components(mut self, include: &'static [&'static str]) -> Self {
        self.drops_components = Some(include);
        self
    }

    /// 自己的数据在命令的 NBT 里怎么写、怎么读（`saveAdditional`、`loadAdditional` 加 `components`）。
    pub fn nbt(mut self, save: SaveNbtFn, load: LoadNbtFn) -> Self {
        self.nbt = Some((save, load));
        self
    }

    /// 方块的样子全部由渲染器画，不画烘好的模型。
    pub fn renders_block(mut self) -> Self {
        self.renders_block = true;
        self
    }

    /// 画面要用格子里的东西或者自己的数据：给看得到它的客户端。不加的只给有几格，改过的客户端也看不到里面。
    pub fn synced(mut self) -> Self {
        self.synced = true;
        self
    }

    /// 同 [`Self::synced`]，只给自己的数据，格子里有什么不给（开着界面的人才看得到）。
    pub fn synced_data(mut self) -> Self {
        (self.synced, self.hide_items) = (true, true);
        self
    }

    /// 加上每刻回调。
    pub fn ticker(mut self, f: TickerFn) -> Self {
        self.ticker = Some(f);
        self
    }

    /// 带一份自己的数据 `T`，随存档。
    pub fn data<T: BlockEntityData + Default + Clone + PartialEq>(mut self) -> Self {
        self.data = Some(Extra::of::<T>);
        self
    }

    /// 同 [`Self::data`]，刚建出来时是 `f` 给的那份（同一种数据，几种方块各有各的开头）。
    pub fn data_from(mut self, f: fn() -> Extra) -> Self {
        self.data = Some(f);
        self
    }

    /// 不是 `Container`：漏斗碰不到格子，除非登记了物品能力。
    pub fn not_container(mut self) -> Self {
        self.container = false;
        self
    }

    /// 拆掉之前调（`preRemoveSideEffects`）；状态是原来那个。
    pub fn pre_remove_side_effects(mut self, f: TickerFn) -> Self {
        self.pre_remove = Some(f);
        self
    }

    /// 掉落的方块物品带着自定义名字。
    pub fn copies_name(mut self) -> Self {
        self.copies_name = true;
        self
    }

    /// 掉落的方块物品照 [`crate::behavior::BlockBehaviour::get_clone_item_stack`] 带组件。
    pub fn copies_components(mut self) -> Self {
        self.copies_components = true;
        self
    }

    /// 加上"打开"回调。
    pub fn opened(mut self, f: OpenerFn) -> Self {
        self.on_open = Some(f);
        self
    }

    /// 加上"关上"回调。
    pub fn closed(mut self, f: OpenerFn) -> Self {
        self.on_close = Some(f);
        self
    }

    /// 加上"关上了，还有别人开着"回调。
    pub fn left(mut self, f: OpenerFn) -> Self {
        self.on_leave = Some(f);
        self
    }
}

/// 注册好的一种方块实体：完整 id 和类型。
#[derive(Debug)]
pub struct Registered {
    pub id: Identifier,
    pub ty: BlockEntityType,
}

/// 检查过的类型表：类型按注册顺序，另有按方块下标查类型的表。
#[derive(Debug, Default)]
pub struct Table {
    types: Vec<Registered>,
    /// 方块下标 → `types` 的下标；`NONE` 是不带方块实体。
    by_block: Vec<u16>,
}

const NONE: u16 = u16::MAX;

impl Table {
    /// 检查模组注册的类型（按注册顺序）并建表：格子数是 9 的倍数而且在 9..=54（有自己菜单的 1..=54），列表里的方块都在 `reg` 里注册过（键和
    /// 注册表对得上），一个方块最多属于一种类型。不过时返回的报错信息里含有出问题的类型的 id。
    pub fn build(list: &[(Identifier, BlockEntityType)], reg: &Registry) -> Result<Table, String> {
        let mut t = Table { types: Vec::with_capacity(list.len()), by_block: if list.is_empty() { Vec::new() } else { vec![NONE; reg.blocks.len()] } };
        for (id, ty) in list {
            if ty.own_menu && !(1..=54).contains(&ty.slots) {
                return Err(format!("方块实体类型 {id}：格子数 {} 不对，要在 1 到 54 之间", ty.slots));
            }
            if !ty.own_menu && (ty.slots == 0 || ty.slots % 9 != 0 || ty.slots > 54) {
                return Err(format!("方块实体类型 {id}：格子数 {} 不对，要是 9 的倍数、9 到 54（ChestMenu 一排 9 格，最多 6 排）", ty.slots));
            }
            for k in &ty.blocks {
                // 注册失败的方块拿到的键是空气；手写的键要和注册表里这个下标的方块对得上
                let known = k.id != Identifier::AIR && reg.blocks.get(k.block as usize).is_some_and(|b| b.ident == k.id);
                if !known {
                    return Err(format!("方块实体类型 {id}：方块列表里的 {} 没有注册", k.id));
                }
                let slot = &mut t.by_block[k.block as usize];
                if *slot != NONE {
                    return Err(format!("方块实体类型 {id}：方块 {} 已经属于方块实体类型 {}，一个方块最多属于一种", k.id, t.types[*slot as usize].id));
                }
                *slot = t.types.len() as u16;
            }
            t.types.push(Registered { id: *id, ty: ty.clone() });
        }
        Ok(t)
    }

    /// 方块下标 `block` 属于哪种类型。
    pub fn of(&self, block: u16) -> Option<&Registered> {
        match *self.by_block.get(block as usize)? {
            NONE => None,
            i => self.types.get(i as usize),
        }
    }

    /// 有没有类型 `id`。
    pub fn has(&self, id: Identifier) -> bool {
        self.types.iter().any(|t| t.id == id)
    }

    /// 一种类型也没有。
    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }
}

static TABLE: OnceLock<Table> = OnceLock::new();

/// 装类型表，只能一次；`hooks::Built::install` 装好注册表以后调。
pub(crate) fn install(t: Table) -> Result<(), String> {
    TABLE.set(t).map_err(|_| "方块实体类型表已经冻结：已经装过一次，不能再装".to_string())
}

/// 方块下标 `block` 属于哪种方块实体类型；不带方块实体、或者还没装表时是 None。
pub fn of(block: u16) -> Option<&'static Registered> {
    TABLE.get()?.of(block)
}

/// 方块状态 `state` 属于哪种方块实体类型（[`of`] 按状态查）。
pub fn of_state(state: BlockId) -> Option<&'static Registered> {
    let t = TABLE.get()?;
    if t.is_empty() {
        return None;
    }
    t.of(world::blocks::reg().state(state).block)
}

/// 装好的表里叫 `id`（完整 id）的类型。
fn named(id: &str) -> Option<&'static Registered> {
    TABLE.get()?.types.iter().find(|r| r.id.as_str() == id)
}

/// 装好的表里有没有类型 `id`（完整 id）。
pub fn exists(id: &str) -> bool {
    named(id).is_some()
}

/// 类型 `id`（完整 id）说没说要给客户端（[`BlockEntityType::synced`]）；没有这种类型时是 None。
pub fn is_synced(id: &str) -> Option<bool> {
    named(id).map(|r| r.ty.synced)
}

/// 中键点方块状态 `state` 拿到什么（`Block.getCloneItemStack`）：先问方块实体类型，再问方块行为；None = 方块自己的物品。
pub fn clone_item(state: BlockId, entity: Option<&crate::level::BlockEntity>) -> crate::item::Slot {
    match of_state(state).and_then(|t| t.ty.clone_item) {
        Some(f) => f(state, entity),
        None => crate::behavior::of_state(state)?.get_clone_item_stack(state, entity),
    }
}

/// 方块状态 `state` 只由方块实体渲染器画。
pub fn renders_block(state: BlockId) -> bool {
    of_state(state).is_some_and(|t| t.ty.renders_block)
}

/// 方块状态 `state` 的方块实体的每刻回调。
pub(crate) fn ticker_of(state: BlockId) -> Option<TickerFn> {
    of_state(state)?.ty.ticker
}

/// 方块状态 `state` 的方块实体有几格；不带模组方块实体时是 0。
pub fn slots_of(state: BlockId) -> usize {
    of_state(state).map_or(0, |t| t.ty.slots as usize)
}

impl BlockCtx<'_, '_> {
    /// 让做这件事的玩家打开 `pos` 这一格的容器（26.3 `Player.openMenu`），在右键处理（`use_item_on`、`use_without_item`）
    /// 里调。打开的是现有的箱子界面：9 列，排数 = 格子数 ÷ 9，标题是类型注册时给的翻译键（design.md D7）。
    /// `pos` 不是带模组方块实体的方块、或者类型有自己的菜单时什么也不做（写一条警告）。
    pub fn open_container(&mut self, pos: IVec3) {
        if of_state(self.e.get(pos)).is_some_and(|t| !t.ty.own_menu) {
            self.e.open_menu = Some(crate::uses::Menu::Chest(pos, None));
        } else {
            world::log::warn(format!("open_container：({},{},{}) 不是带模组方块实体的方块，或者它有自己的菜单，不打开", pos.x, pos.y, pos.z));
        }
    }
}

impl crate::place::Edits<'_> {
    /// 打开 / 关上模组方块实体的容器（`Edits::view` 的模组分支，design.md D8）：维护 `viewers`，从 0 变 1 时调类型的
    /// "打开"回调、从 1 变 0 时调"关上"回调（26.3 `ContainerOpenersCounter.incrementOpeners`、`decrementOpeners`）。
    pub(crate) fn mod_view(&mut self, p: IVec3, t: &'static Registered, open: bool) {
        let be = self.entity(p);
        let was = be.viewers;
        be.viewers = if open { was.saturating_add(1) } else { was.saturating_sub(1) };
        let now = be.viewers;
        let f = if was == 0 && now > 0 {
            t.ty.on_open
        } else if was > 0 && now == 0 {
            t.ty.on_close
        } else if !open && now > 0 {
            t.ty.on_leave
        } else {
            None
        };
        if let Some(f) = f {
            f(&mut BlockCtx { e: self }, p);
        }
        self.flush();
    }
}
