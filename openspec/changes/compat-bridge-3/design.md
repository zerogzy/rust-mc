# Design

## Context

- 前两步的设计在 `openspec/changes/archive/2026-12-25-compat-bridge/design.md`（下面写"一 Dn"）和 `2026-12-25-compat-bridge-2/design.md`（"二 Dn"）。一 D1（只有编号过边界，Rust 不持有 Java 对象）、一 D9（线程局部的上下文栈，出错只写一次日志、按没重写处理）继续有效。
- 引擎现成的：`BlockEntityType`、`BlockEntityData`（`sim/src/block_entity.rs`）、`MenuType`（`sim/src/menu.rs`）、`MenuScreen`（`modapi/src/client/menu.rs`）、`ItemHandler`（`sim/src/capability.rs`）、坐下（`Did::Sit`，`client/src/game/body.rs`）。
- 对家具 jar 跑链接检查：57 个类，缺 194 条（类 61、字段 29、方法 74、模组重写而桥里没有的 27、没实现的抽象方法 3）。
- jar 的事实（26.3 版 3.4.2 的字节码，`javap`）：
  - 四个带储物的方块类（`StorageCounter`、`CupboardCounter`、`TallFurniture`、`WideFurniture`）共用 `StorageTileEntity`，27 格，类型名 `mcwfurnitures:furniture_storage`，标题 `mcwfurnitures.container.threerows`。
  - `createMenu` 返回 `ChestMenu.threeRows`。菜单 `example_chest` 登记了类型和界面，没有方块打开它；它的前 27 格指向玩家物品栏 0..26。
  - `FurnitureStorageScreeen` 两行标题的颜色是 4210752，透明度是 0；26.3 的 `GuiGraphicsExtractor.text` 遇到透明度 0 不画，所以在原版里就看不见。
  - 四个储物类的 `getAnalogOutputSignal` 只有三个参数，26.3 是四个，原版不调它。
  - `ChairEntity`、`CouchEntity`：大小 0×0，分别在方块底面上方 0.7、0.4 格（`create` 收了高度参数但不用）；每刻看没有乘客、或者那一格成了空气，就把自己移除；`create` 不管坐没坐上都返回 `SUCCESS`，那一格里已经有同类实体时不再加。

## Goals / Non-Goals

**Goals:** 家具 jar 走桥装上，和移植版逐项一致，椅子沙发能坐；测试模组覆盖家具用不到的通用部分（每刻回调、自己的数据、自己的菜单和 Java 画的界面）。

**Non-Goals:** Java 界面里的控件和输入事件；`Mob` 子类；Java 写的渲染器（家具的两个渲染器什么都不画，登记收下就行）；带 `FriendlyByteBuf` 的打开菜单；模组网络包。没做的逐条记 `debt.md`。

## Decisions

### D1 Java 的类对到引擎的什么

| Java | 引擎 |
|---|---|
| `EntityBlock.newBlockEntity`、`BlockEntityType` | `Registrar::block_entity`，见 D2 |
| `EntityBlock.getTicker`、`BlockEntityTicker` | `BlockEntityType::ticker` |
| `Container`、`BaseContainerBlockEntity`、`RandomizableContainerBlockEntity` 的格子 | 方块实体的 `items` |
| `saveAdditional`、`loadAdditional`、`ValueOutput`、`ValueInput` | `BlockEntityData`，json 对象，进存档的 `extra` |
| `Player.openMenu` 给 `ChestMenu` | `BlockCtx::open_container` |
| `Player.openMenu` 给别的菜单 | `BlockCtx::open_menu`，见 D5 |
| `MenuType`、`AbstractContainerMenu`、`Slot` | `Registrar::menu_type`，带 `MenuLogic` |
| `RegisterMenuScreensEvent`、`AbstractContainerScreen` | `MenuScreenRegistrar::menu_screen`，带 `MenuPainter`，见 D6 |
| `RegisterCapabilitiesEvent`、`Capabilities.Item.BLOCK` | 收下；漏斗直接存取 `Container` 的格子，见 D4 |
| `Entity` 的子类、`addFreshEntity`、`startRiding` | 留在 Java，坐下对到 `Did`，见 D7 |
| `EntityRenderersEvent`、`EntityRenderers.register` | 收下不用，见 D7 |

### D2 注册

`ModLoading` 收集的注册表加三个，按 NeoForge `getRegistrationOrder` 的先后：声音、方块、物品、实体类型、方块实体类型、菜单、创造模式物品页。

哪个方块带哪种方块实体，不看 `BlockEntityType` 列的方块（家具列了 432 个，带不带以方块自己说的为准），照原版的做法问方块：是 `EntityBlock`，用默认状态调 `newBlockEntity(BlockPos.ZERO, 状态)`，返回的不是 null，它的 `getType()` 就是类型。类型没列这个方块时照原版抛异常，模组装不上。同一个对象顺便问出格子数（`Container.getContainerSize`）、标题（`getDefaultName`）、有没有每刻回调（`getTicker`）、物品能力。这一步在 `prepare` 里做，还没碰引擎的注册表，出错就整个模组跳过。

引擎要求格子数是 9 的倍数、9 到 54：不是 `Container` 的按 9 格注册并标 `not_container`；不是 9 的倍数的进到 9 的倍数，多出来的格子菜单和 Java 都看不到，漏斗会用到（写一条警告）；超过 54 的写错误、模组跳过。

### D3 数据谁是主

引擎是主，Java 对象是副本。

- 格子：主是引擎的 `items`。界面、漏斗、挖掉时撒出来都直接动它，不进 JVM。
- 别的字段：主是引擎方块实体上的 `JavaData`（实现 `BlockEntityData`），里面是一份 json 和一个编号。编号在建出来时从全局计数器取，不进存档。
- Java 对象：`rmc.bridge.BlockEntities` 按位置缓存。要用时先问引擎这一格的编号：对得上用缓存的，对不上（挖了重放、换了世界、搬走了）旧的标成 `remove`，重新 `newBlockEntity` 再 `loadAdditional`。所以没进存档的字段（开着的人数之类）在方块还在时不丢。换世界时清空缓存；超过 4096 个时把编号对不上的扫掉。

一次回调里的同步：

1. 第一次碰到某个方块实体时（`Level.getBlockEntity`、每刻、开关、能力），把引擎的格子整个抄进 Java，留一份快照。
2. 回调结束时（最外层），逐格和快照比，变了的写回引擎（`BlockCtx::set_item`，会通知比较器）；调过 `setChanged` 的再 `saveAdditional` 成 json 交给引擎。
3. Java 里换方块（`setBlock`、`destroyBlock`、`removeBlock`）之前先做一次第 2 步，之后再抄一次。不然"先撒出里面的东西、再拆方块"会让引擎把没清掉的格子再撒一遍。

`ItemStack` 多带两个数（引擎 `Stack` 的 `tag`、`title`），Java 只搬不看，挪来挪去不丢潜影盒里的东西和铁砧起的名字。

`ContainerHelper.saveAllItems` 照原版写 `Items`。对到引擎格子的方块实体，交给引擎的 json 去掉这一项（格子引擎自己存），所以存档和移植版一样。自定义名字由引擎存，Java 的 `getCustomName` 去问引擎。

能读写方块实体的只有能写世界的上下文（一 D9 的 `Edit`、二 D5 的用物品）。只读的回调、事件监听、吃完里 `getBlockEntity` 返回 null，写一次警告。

### D4 每刻、开关、能力、比较器

- 每刻：有 `getTicker` 的类型用同一个 `TickerFn`，每个方块实体每刻进一次 JVM；没有的不进。引擎的 `ticker` 是裸函数指针，桥按方块状态找回模组，不改引擎。
- 开关：原版由菜单的构造函数调 `startOpen`、由 `removed` 调 `stopOpen`。桥照样由 Java 的 `ChestMenu` 调，声音因此由 jar 的 `ContainerOpenersCounter` 放。引擎类型的 `on_open` 不登记，`on_close` 用来调 Java 菜单的 `removed`。
- 能力：是 `Container` 的，登记收下、不用。NeoForge 26.3 的漏斗（`HopperBlockEntity.getContainerOrHandlerAt`）先看 `Container`，有就直接存取格子，不问能力；引擎的漏斗也是这个先后。家具的 `StorageTileEntity` 是 `Container`，所以漏斗存取的就是界面里那 27 格。它登记的处理器重写的是 `getStack`、`setStack`，26.3 的 `StacksResourceHandler` 没有这两个方法，没人调；处理器另有一份自己的格子，漏斗用不到，只有别的模组的管道会碰到，照原样不管。不是 `Container` 的，处理器里的格子是模组自己的数据，和引擎的 `items` 不是一份，还不支持：写一条警告、不登记，记 `debt.md`。
- 比较器：`hasAnalogOutputSignal` 在注册时按状态算好；`getAnalogOutputSignal`（26.3 的四个参数）重写了的回调 Java，没重写的是 0。家具的是旧签名，所以读数是 0，照原样。`getSignal` 一类不在这一步。

### D5 菜单

原版两端各有一个菜单对象，靠网络包同步。桥里只有 `createMenu` 造的那一个，界面直接用它，所以不用同步 `ContainerData`。

`openMenu`：先关掉开着的，调 `createMenu`，返回 null 就不开。是 `ChestMenu`、容器是某一格的方块实体、大小对得上的，调 `open_container`，后面全是引擎的箱子界面。别的菜单要登记过类型，记下菜单对象和位置，调 `open_menu`。容器找不到位置的（不是对着方块实体的）写警告、不开。

引擎的 `MenuType` 是写死的一份数据，`quick_move` 是裸函数，装不下 Java 的菜单。加一个可省略的字段：

```rust
pub trait MenuLogic: Send + Sync {
    /// 界面打开时问一次：格子。None = 打不开。
    fn slots(&self) -> Option<Vec<MenuSlot>>;
    fn may_place(&self, index: usize, stack: &Stack) -> bool;
    fn max(&self, index: usize, stack: &Stack) -> u8;
    /// Shift 点第 index 个格子。slots 是全部格子现在的东西，改成搬完以后的。
    fn quick_move(&self, index: usize, slots: &mut [Slot]);
    /// 每刻问一次还能不能开着。
    fn still_valid(&self, c: &mut BlockCtx, eye: DVec3, creative: bool) -> bool;
}
```

`MenuType.logic: Option<Arc<dyn MenuLogic>>`，没有时走原来的路，移植版一行不改。`MenuSlot` 保持 `Copy`。

Java 的格子按它的容器对：打开的那个方块实体 → `SlotAt::Container`，玩家物品栏 0..36 → `SlotAt::Player`。别的容器（`SimpleContainer`、盔甲格）引擎的界面没有地方放，这个格子不显示，写一条警告；两边的格子编号另记一张表。

Shift 点击：引擎把全部格子的东西交给 Java，`quickMoveStack` 照原版的规则循环调（返回空或者换了东西就停），`moveItemStackTo` 在 Java 里照 26.3 的源码写，做完把全部格子读回来。这时没有世界的上下文，`setChanged` 记下来，下一次 `still_valid` 时再交给引擎。

`stillValid`：每刻一次，返回假就关界面。原版的 `Container.stillValidBlockEntity` 要玩家的位置，`still_valid` 的入口把位置带过去。返回假时 Java 当场调 `removed`（照 `ServerPlayer.tick` 里的 `closeContainer`）：方块要是已经没了，引擎不会再触发"关上"回调；方块还在的，后来的"关上"碰到空菜单，不做第二次。

客户端打开时只问一次格子和大小，有一样问不到就不开。Shift 点击的结果里，动了锁着的格子（手上拿着的背包）或方块实体没有的格子时，整个不算：写不进去的东西会丢。

`example_chest` 没有方块打开它，`jvmbridge::show_menu(id)` 用客户端那个构造函数直接打开，只给测试和测试视图用。

### D6 Java 画的界面

界面打开时照登记的构造函数造一个 Java 的 `Screen`，取 `imageWidth`、`imageHeight` 给引擎排位置；第一次画之前调 `init`。

每帧进一次 JVM：`Callbacks.screenPaint(宽, 高, 鼠标 x, 鼠标 y, 部分刻)`，Java 依次调 `extractBackground`、`extractRenderState`。`GuiGraphicsExtractor` 的画法各是一次本地方法调用，Rust 只把它们记进一张表（贴图块、精灵、文字、色块，坐标已经加上 `pose` 的平移）。Java 的基类画到格子时记一个记号。引擎在画格子之前放记号前面的那些，画完格子再放后面的；手上拿的东西和提示框照旧由引擎最后画，`extractCarriedItem`、`extractTooltip` 的基类什么都不做。

先记再放，不当场画：引擎的格子和 Java 的画法要交错，当场画就得从 Java 里回头调引擎的界面，而界面这时正被借着。

`MenuScreen` 加可省略的 `painter: Option<Arc<dyn MenuPainter>>`（打开、画、关上三个方法），没有时走原来的路。`GuiGraphics` 加 `translate(键, 参数) -> 文字`，默认实现返回键；量字宽（`Font.width`）在画的期间直接问它，别的时候按每个字 6 像素估。

照 26.3：`text` 的颜色透明度是 0 时不画。基类 `extractLabels` 画标题和物品栏标题，模组重写了就走它的。

接的画法：`blit` 的几个重载、`blitSprite`、`fill`、`text`、`centeredText`、`pose` 的平移。`pose` 的缩放旋转、`item`、`scissor`、渐变链接得上，调到了写一条警告、不画。

### D7 座位实体

做。实体对象留在 Java（`rmc.bridge.Entities` 的一张表），引擎不登记这种实体：引擎的 `entity-types` 都是有血量、有模型的生物，而这两种实体大小是 0、什么都不画，作用只有"让人坐在这"。

- `addFreshEntity`：放进表里，返回真。只收 `Entity` 的直接子类这一类没有外形的；`Mob`、`LivingEntity` 的子类写一条警告、返回假。
- `getEntitiesOfClass`：在表里按类和范围找。引擎的生物不在里面，要找生物的写一次警告。
- `startRiding`：引擎多一种结果 `Did::Ride { entity, pos, at }`，客户端的 `Seat` 多带实体编号。`at` 是实体的位置，引擎已经按 `Avatar.DEFAULT_VEHICLE_ATTACHMENT`（0.6）往下放。
- 每刻：表里有实体时，借 `PlayerTick` 事件进一次 JVM，把全部实体各 `tick` 一次；表是空的不进。里面 `remove` 了的从表里拿掉。
- 下来：客户端每刻看坐着的实体还在不在，不在了就起来；反过来，坐着的地方换了、没了（按潜行、骑别的、睡觉、死、传送），告诉 Java 那个实体没有乘客了，下一刻它自己消失。放在一处比较"上一刻坐的是哪个"，不在每个清空 `seat` 的地方各写一遍。
- 起来站在哪：照 `getDismountLocationForPassenger`，实体的 (x, 顶面, z)，也就是坐的那一点。
- 换世界时清空表。存档不存座位：原版会连着乘客一起存，读档以后还坐着；这里读档以后站在椅子上。记 `debt.md`。

渲染器的登记收下不用。两个渲染器只重写了不会被调的旧签名，什么都不画。

### D8 出错

照一 D9：方块实体、菜单、界面、实体的每个方法抛异常时，写一条含 id、方法名、异常类名的错误，同一处只写一次。每刻回调出错跳过这一次；`createMenu` 出错不开界面；`quickMoveStack` 出错这一下当没点；`stillValid` 出错关界面；画界面出错，这一帧已经记下的照放；实体的 `tick` 出错移除这个实体，免得每刻重来。出错的那次回调，已经改了的格子照样写回，不能让东西凭空没了或者多出来。

### D9 每刻、每帧进几次 JVM

| 时候 | 次数 |
|---|---|
| 带每刻回调的方块实体 | 每个每刻 1 次 |
| 没有每刻回调的方块实体（家具全是） | 0 |
| 开着 Java 菜单 | 每刻 1 次（`stillValid`） |
| 开着 Java 画的界面 | 每帧 1 次 |
| 柜台的箱子界面开着 | 0；打开、关上各 1 次 |
| 有座位实体 | 每刻 1 次，不管几个 |

### D10 测试手段

- 测试模组 `testmod/rmc_test_menus`：方块 `clock`（每刻数据加 1，隔一段调 `setChanged`）、`bin`（9 格，自己的菜单和 Java 界面，限定收什么和上限）、`stool`（座位）、`meter`（四个参数的比较器）、各种抛异常的方块。
- `scenario_compat_bridge_menus.rs`（`jvmbridge`）：方块实体、菜单逻辑、座位的 Java 那半，用 `modtest` 的世界。界面的画法用一个记下来的假 `GuiGraphics`。
- `scenario_bridge_seat.rs`（`client`）：坐下、起来、实体没了，不需要 JVM，用假的实体表。
- `jar_compat_bridge_furniture.rs`（`jvmbridge`，本机清单）：照 `jar_compat_bridge_foods.rs`，移植版和走桥各在一个子进程里跑同一段脚本，逐行比。移植版没有的方块（其余带储物的、椅子、沙发）按 jar 的数值写死期望。
- 试玩视图写在新文件 `client/src/bridge_furniture.rs`。
- 数字：`jvmbridge/tests/bench_bridge.rs`，`#[ignore]` 的计时测试，只打印不断言；内存用 `Get-Process` 读自己启动的客户端。这个 `#[ignore]` 是新写的计时程序，不是关掉已有的测试。

## Risks / Trade-offs

- [每刻回调的方块实体多了会慢：每个每刻一次 JVM 加一次格子比较] → 量出来记 `bench.md`；真成问题再改成一次进 JVM 走完全部。
- [方块实体的字段改了却没调 `setChanged`，存档里是旧的] → 原版同样不保证存，照原样。
- [`newBlockEntity` 在注册时就调，早于原版] → 只用默认状态调一次；构造函数里读世界的会抛异常，模组跳过并写明原因。
- [菜单只有一个对象，模组按"客户端造的那个"写的分支走不到] → 原版单机里服务端的那个才说了算，影响只在显示。
- [和 `game-crate` 会话撞 `camera.rs`、`body.rs`] → 只加必须的几行，每组开始前合一次 main。
