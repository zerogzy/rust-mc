# Design

## Context

第一波的 `block-entity` 做好了：类型表（按方块下标查）、随方块建和移除、格子随存档、借箱子界面打开、开关回调。欠的几样在它的 `debt.md` 第 3 到 8 条。`docs/冲刺.md`「第二波」给了本变更的范围和临时例外。

现有代码的几个事实，决定了做法：

- 世界里的方块实体是 `sim::level::BlockEntity` 一个结构，存档是 `save::Inside`，字段都可省略。
- 界面 `gui::screen::Screen` 的点击、拖动、双击、数字键都只认 `slots: Vec<(SlotRef, x, y)>`，`SlotRef::Inv(k)` 是玩家物品栏第 k 格（0 到 8 快捷栏），`SlotRef::Box(k)` 是容器第 k 格。编号和原版 `Inventory` 的一样。
- 漏斗、投掷器走 `is_container`、`ports`、`put_into`；比较器走 `analog`，先看方块状态的 `flag::ANALOG`。

jar 的事实（`javap`，Macaw's Furniture 3.4.2）：

- `StorageTileEntity.createMenu` 返回 `ChestMenu.threeRows`。`FurnitureStorageContainer`（菜单 `example_chest`）只有注册，没有方块打开它；它前 27 格绑定的是玩家物品栏第 0 到 26 格，不是容器。
- `StorageTileEntity` 继承 `RandomizableContainerBlockEntity`，是 `Container`，漏斗不经过能力就能存取；`FurnitureCapabilities` 另登记了 `Capabilities.Item.BLOCK`，每个面一样。
- 几个方块类的 `getAnalogOutputSignal(BlockState, Level, BlockPos)` 少一个 `Direction` 参数，不是覆写。

## Goals / Non-Goals

**Goals:** 规格里的两个能力；新代码放新文件，共用文件只加几行；存档格式兼容。

**Non-Goals**（都记进 `debt.md`）：

1. 格子数不是 9 的倍数、少于 9 格或没有格子的方块实体类型（`block-entity` 规格写明了 9 到 54，不能改）。
2. 菜单的数据同步（`ContainerData`）和界面里的进度条、按钮、自己画的内容。
3. 菜单里装备格、副手格、结果格；菜单的 `clickMenuButton`、`stillValid` 自定义（用现有的规则：方块没了就关）。
4. 不对着方块实体打开的菜单（物品打开的界面）。
5. 物品以外的能力（流体、能量）、实体和物品上的能力、事务（`TransactionContext`）、能力缓存和失效通知。
6. 管道一类老模块（沉浸工程、通用机械）经过能力存取：它们走 `put_into`、`ports`，容器自动能用，处理器只接了放。
7. 战利品表填容器（`RandomizableContainerBlockEntity`）、上锁（`LockCode`）。
8. 战利品表的 `copy_components` 从 jar 里读：掉落带不带名字由类型自己写明。
9. 渲染器的提取和提交两步（`BlockEntityRenderState`）、画到方块外时的裁剪、`shouldRenderOffScreen`、自定义观看距离。
10. 能坐的实体（椅子、沙发）：试点里没有移植椅子，做了也没有能坐的东西。
11. 厨房吊柜（第二样带格子的家具）：等用户定，见 D9。

## Decisions

### D1 菜单是数据，不是对象

`sim::menu`：

```rust
pub struct MenuType { pub slots: Vec<MenuSlot>, pub quick_move: QuickMoveFn }
pub struct MenuSlot { pub at: SlotAt, pub x: i16, pub y: i16, pub may_place: Option<fn(&Stack) -> bool>, pub max: Option<u8> }
pub enum SlotAt { Container(u8), Player(u8) }
pub type QuickMoveFn = fn(index: usize, stack: &Stack) -> Vec<MoveTo>;
pub struct MoveTo { pub start: usize, pub end: usize, pub reverse: bool }   // moveItemStackTo(stack, start, end, reverse)
pub struct MenuKey(u16);
```

原版每打开一次就造一个菜单对象，双方各存一份再同步。本项目界面直接读写方块实体，菜单只要说明格子怎么排、怎么搬，用一份数据就够。`quickMoveStack` 在原版里都是"按格子编号和物品分支，调一两次 `moveItemStackTo`"，写成返回几段区间能表达，还能直接接上 `Screen::quick_ranges`（它本来就返回这种列表）。放弃的做法：让模组写完整的 `quickMoveStack` 回调，那要把整套点击代码从 client 挪到 sim。

`Registrar::menu_type(path, MenuType) -> MenuKey`。菜单类型表存在事件总线的扩展槽里，不另建全局表：`MenuTypes::of(&hooks)`，再 `get(key)`、`by_name(id)`、`id(key)`。助手：`MenuSlot::container(i, x, y)`、`MenuSlot::player(i, x, y)`、`MenuType::standard_inventory_slots(x, y)`（接上背包加快捷栏 36 格）。

### D2 打开菜单

`BlockCtx::open_menu(pos, key)`。`Edits::open_menu` 从 `Option<IVec3>` 改成 `Option<Menu>`，`open_container` 填 `Menu::Chest`，`open_menu` 填新的 `Menu::Mod(IVec3, MenuKey)`。`Edits::view` 的模组分支对两种都调开关回调。

### D3 界面

`modapi::client::menu`：`MenuScreen { texture, texture_size, size, title, inventory_label, label_color }`，`MenuScreenRegistrar::menu_screen(key, MenuScreen)`，存在扩展槽里。client 新文件 `gui/screen/modmenu.rs`（`screen.rs` 的子模块，能用它的私有字段）放三件事：`Screen` 按菜单类型排格子、画背景和两行字、按格子规则判断。`gui/screen.rs` 的 `place`、`may_place`、`max_for`、`quick_ranges`、`draw_block`、`boxes` 各加一个分支转过去。

没有注册界面的在 `main.rs` 打开界面那一处挡掉，写警告，也不调开关回调（原版服务器会开、客户端不显示，然后立刻关；这里没有两端，直接不开）。

规则用格子在菜单里的下标查。`may_place(SlotRef)` 只拿得到 `Box(k)`，所以按 `SlotAt::Container(k)` 找菜单里第一个指向它的格子；玩家格子不带规则。

### D4 方块实体的数据

```rust
pub trait BlockEntityData: Any + Send + Sync {
    fn load_additional(&mut self, input: &Map<String, Value>);
    fn save_additional(&self, output: &mut Map<String, Value>);
}
```

`BlockEntityType::data::<T: BlockEntityData + Default + Clone + PartialEq>()` 记下怎么建默认值。`level::BlockEntity` 加 `extra: Extra`（装着 `Option<Box<dyn …>>`，能克隆和比较）。取用：`BlockCtx::data::<T>(pos) -> Option<&mut T>`，另有 `items`、`set_item` 读写格子。

存档：`Inside` 加可省略的 `extra: Option<Map>`，输出是空表就不写。读档按方块的类型建默认值，再 `load_additional`。方块不再有数据时丢掉这一项。版本号仍是 3，旧程序读新存档会忽略这个字段（serde 默认忽略不认识的字段），新程序读旧存档得到默认值。放弃的做法：用已有的附件存。附件是别人挂上去的数据，和方块实体自己的字段在原版和 NeoForge 里是两回事，兼容桥也要按两回事对接。

### D5 每刻

`BlockEntityType::ticker(fn(&mut BlockCtx, IVec3, BlockId))`。`Level::tickers` 收下带回调的模组方块实体：`Edits::entity` 新建时、`Level::adopt` 读档时。`Edits::block_entities` 加 `Kind::Mod` 分支：有回调就调；没有就只把这一格移出 `tickers`，不碰方块实体。注意原来的兜底分支会连方块实体一起删，模组方块不能落到那里。

### D6 自定义名字

放下时 `placed_with` 里“有格子就记名字”的条件加上模组方块实体。`Edits::drops` 里名字抄回物品的条件：模组方块只在类型写了 `copies_name()` 时抄。家具 jar 的战利品表没有 `copy_components`，所以柜台不写。标题先看 `BlockEntity.title`，再用翻译键。

### D7 物品能力

`sim::capability`：

```rust
pub trait ItemHandler: Send + Sync + 'static {   // ResourceHandler<ItemResource>
    fn size(&self, c: &HandlerView) -> usize;
    fn get(&self, c: &HandlerView, index: usize) -> Slot;                     // getResource + getAmount
    fn capacity(&self, c: &HandlerView, index: usize, s: Option<&Stack>) -> u32;
    fn is_valid(&self, c: &HandlerView, index: usize, s: &Stack) -> bool;
    fn insert(&self, c: &mut HandlerCtx, index: usize, s: &Stack, amount: u32) -> u32;
    fn extract(&self, c: &mut HandlerCtx, index: usize, s: &Stack, amount: u32) -> u32;
}
pub type ItemProvider = fn(BlockId, Option<usize>) -> Option<&'static dyn ItemHandler>;
```

每个方法都有默认实现，存取这一格方块实体的 `items`。处理器没有自己的状态，状态都在方块实体里，所以是 `&'static`。没有事务：漏斗先看自己装不装得下，再从处理器抽；抽出来几个就放几个。

`Registrar::item_handler_block_entity(类型的完整 id, provider)`、`item_handler_block(BlockKey, provider)`，按登记的先后存在事件总线的扩展槽里；全部模组初始化完检查类型都注册过。`Edits::item_handler(pos, side)` 顺着这张表找第一个返回了处理器的；登记的数量很少，不另建索引。

是不是容器：`BlockEntityType` 默认是（`BaseContainerBlockEntity`），`not_container()` 关掉。漏斗的次序照 NeoForge 的 `getContainerOrHandlerAt`：先容器，再处理器。`is_container`、`ports` 对 `Kind::Mod` 查类型；`hopper_push`、`hopper_pull`、`dispense` 在容器判断之后加处理器的分支。

### D8 比较器

`BlockBehaviour` 加 `has_analog_output_signal(&StateView) -> bool`（注册时每个状态算一次，写进 `flag::ANALOG`）和 `get_analog_output_signal(&ComparatorCtx, state, pos, dir) -> u8`。`ComparatorCtx` 只读，给 `signal_from_container(pos)`、`signal_from_handler(pos, side)` 两个助手。`analog` 的签名加方向，`ComparatorBlock` 传的是 `facing.getOpposite()`。

处理器的算法照源码只对有东西的格子求平均，和容器的算法不一样，不是笔误。

### D9 试点

- `mods/mcwfurnitures/src/menu.rs` 照 jar 注册 `example_chest` 的菜单和界面，写明来源。柜台登记物品能力（每个面同一个默认处理器），`has_analog_output_signal` 返回真，读数用默认的 0。
- 第二样家具停下等用户定。候选是厨房吊柜 `_kitchen_cabinet`、`_double_kitchen_cabinet`、`_glass_kitchen_cabinet`：`Cabinet` 继承 `StorageCounter`、`CabinetHinge` 继承 `CupboardCounter`，只换了四个形状，共 72 个方块。用户同意以后要做的：给 `mcwfurnitures` 写 MODIFIED（方块数、物品页的内容和先后），再加方块和测试。

### D10 渲染器

`modapi::client::block_entity`：`register_block_entity_renderer(类型 id, Fn(&mut dyn WorldGraphics, &BlockEntityRenderCtx))`。`live::emit` 循环完以后调一次新文件里的函数，对 64 格以内（`BlockEntityRenderer.getViewDistance`）、类型有渲染器的每个方块实体调它。没有任何渲染器时整个函数一次判断就返回。

## Risks / Trade-offs

- [漏斗、比较器是热路径] → 新分支都放在 `Kind::Mod` 或查表之后；收尾和 main 对照跑 `bench_hooks`。
- [每刻回调里把自己这一格换掉] → 回调只拿位置，每次取数据都重新查；换掉以后 `data` 返回空。
- [存档丢数据] → 往返、旧存档两个场景都有测试；数据是空表时不写，已有方块的存档内容不变。
- [`Screen` 是共用文件，几个会话都在改] → 逻辑放 `gui/screen/modmenu.rs`，`screen.rs` 每处只加一个分支。
- [`mcw` 的 `example_chest` 前 27 格和快捷栏、背包重复指向同一格] → 这是 jar 的样子，照搬；没有方块打开它，玩家碰不到。
