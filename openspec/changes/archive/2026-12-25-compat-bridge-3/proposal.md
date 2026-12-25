# Proposal

## Why

兼容桥前两步让 jar 里的方块、物品、事件、配置能用了，但 Macaw 家具的原 jar 还装不上：它有方块实体、菜单、Java 写的界面和两个座位实体，桥里缺 194 样。最终目标是模组的原 jar 放进 mods 文件夹就能用，带储物的方块和自己的界面是绝大多数模组都有的东西，这一步把它们接上，用家具的原 jar 和移植版 `mods/mcwfurnitures` 逐项对照来验收。

## What Changes

- 方块实体：`EntityBlock`、`BlockEntity`、`BlockEntityType`、`BlockEntityTicker`、`Container` 一族、`ValueInput`、`ValueOutput`。格子和存档数据在引擎里，Java 对象是按位置缓存的副本。
- 菜单：`AbstractContainerMenu`、`MenuType`、`Slot`、`SimpleContainer`、`ChestMenu`、`ContainerLevelAccess`、`Player.openMenu`；Shift 点击、收不收、每格上限、还能不能开着，都跑 jar 里的 Java 代码。
- 界面：`AbstractContainerScreen` 的子类由 Java 画，画的东西落到引擎的界面上；`GuiGraphicsExtractor` 没接的画法链接得上，调到了写一条警告。
- 座位实体：jar 里 `Entity` 的子类能加进世界、能骑、能下来，没人坐就消失；对到引擎现有的"坐下"。
- 漏斗：是 `Container` 的方块实体能存取；`RegisterCapabilitiesEvent` 登记的物品能力收下，不是 `Container` 的写一条警告。
- 比较器：走桥的方块重写的 `hasAnalogOutputSignal`、`getAnalogOutputSignal` 起作用。
- 家具 jar 的链接检查清零，或者剩下的逐条写明为什么不影响。
- 试玩视图 `bridge-play:furniture`、`bridge-play:seat`、`bridge-play:chest-screen`。
- 量一次时间和内存，记 `bench.md`。

**和范围里写的不一样的一处**：范围要求"柜台的界面是 jar 里的 Java 代码画的"。查了 jar 的字节码，柜台打开的是原版的三排箱子界面（`StorageTileEntity.createMenu` 返回 `ChestMenu.threeRows`），jar 自己画的界面 `FurnitureStorageScreeen` 属于菜单 `example_chest`，没有方块会打开它。照 jar 的实际行为做：柜台开箱子界面；Java 画界面的能力另用测试模组和直接打开 `example_chest` 的视图验收。

不做：带 Mixin 的模组；要 AI、模型和渲染的生物；模组的网络包；Java 界面里的按钮、输入框和鼠标键盘事件；`compat-bridge-2` 的其余欠账。

## Capabilities

### New Capabilities

- `compat-bridge-block-entities`：走桥的方块实体，格子、数据、存档、每刻回调、开关、物品能力、比较器、出错。
- `compat-bridge-menus`：走桥的菜单和 Java 画的界面，打开、格子、Shift 点击、关闭、画法、出错。
- `compat-bridge-seats`：走桥的座位实体。
- `compat-bridge-furniture`：家具原 jar 和移植版一致，试玩。

### Modified Capabilities

没有。

## Impact

- 代码：`crates/jvmbridge`（主要）；`crates/sim`（`menu.rs` 菜单能带自己的逻辑，`place.rs`、`behavior.rs`、`uses.rs` 加"坐到实体上"，`block_entity.rs` 几个取值方法）；`crates/modapi`（`client/menu.rs` 界面能带自己的画法，`GuiGraphics` 加取翻译）；`crates/client`（`gui/screen/modmenu.rs`、`game/body.rs`、试玩视图）；`tools/ci/test.ps1`。
- 依赖：不加外部依赖；`jvmbridge` 多依赖工作区里的 `modapi`。
- 玩家能感知的变化：不写 `--mods mcwfurnitures` 时，家具 jar 从"装不上、跳过"变成全部方块可用。
- 存档：格式不动。方块实体类型名和格子的存法与移植版相同，两种装法的存档能互相打开。
