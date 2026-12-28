# mcwfurnitures Specification

## Purpose

试点模组 Macaw's Furniture 3.4.2（模组 id `mcwfurnitures`，26.3 NeoForge 版）里柜台这一族移植成 Rust 模组以后的行为：有哪些方块、朝向和形状、哪些能存东西、右键和拆掉时发生什么、开关的声音。行为照这个版本 jar 里的 `Counter`、`StorageCounter`、`CupboardCounter`、`StorageTileEntity`。这个模组其余的方块（水槽、橱柜、衣柜、抽屉、书架、桌椅、沙发）没有移植，不在本能力里。

## Requirements

### Requirement: 模组和柜台方块注册

模组列表里 SHALL 有 `mcwfurnitures`，默认不装，版本 `3.4.2`。它 SHALL 注册 96 个柜台方块和同名的方块物品，名字是 `mcwfurnitures:<木头><后缀>`，木头 24 种、后缀 4 种（`_counter`、`_drawer_counter`、`_double_drawer_counter`、`_cupboard_counter`）。硬度 2.0、爆炸抗性 2.3，属性照 jar 的 `BlockInit`（只有 `oak_` 开头的 4 个带 `noOcclusion`）。方块状态、模型、贴图、战利品表、名字 SHALL 从 `run/mods/` 里这个模组的 jar 读。创造模式物品栏 SHALL 有它的一页，标题翻译键 `itemGroup.mcwfurnitures`。

#### Scenario: 模组列表里有它

- **WHEN** 带 `--mods mcwfurnitures` 启动
- **THEN** 模组列表里有 id 是 `mcwfurnitures`、版本是 `3.4.2` 的一项

#### Scenario: 96 个方块和方块物品都查得到

- **WHEN** 启动完成，按 24 种木头（`acacia`、`birch`、`cherry`、`crimson`、`dark_oak`、`jungle`、`mangrove`、`oak`、`pale_oak`、`poplar`、`spruce`、`warped`，和它们各自带 `stripped_` 前缀的名字）乘 4 种后缀拼出 96 个名字逐个查
- **THEN** 每个名字都查得到方块，也查得到同名的物品，物品放下去是这个方块；其中有 `mcwfurnitures:oak_counter`、`mcwfurnitures:stripped_pale_oak_double_drawer_counter`、`mcwfurnitures:warped_cupboard_counter`

#### Scenario: 硬度和爆炸抗性

- **WHEN** 查 `mcwfurnitures:oak_counter` 和 `mcwfurnitures:crimson_cupboard_counter` 的方块属性
- **THEN** 两个的硬度都是 2.0，爆炸抗性都是 2.3

#### Scenario: 资源从 jar 读

- **WHEN** `run/mods/` 里有 `mcw-furniture-3.4.2-mc26.3neoforge.jar`，启动完成
- **THEN** 96 个方块各自的方块状态文件、它引用的模型和贴图、战利品表都读到了，`mcwfurnitures:oak_counter` 的英文名字和 jar 里 `en_us.json` 的 `item.mcwfurnitures.oak_counter` 相同（jar 的方块物品用默认 `Item.Properties`，语言文件里柜台只有 `item.` 开头的键）

#### Scenario: 创造模式物品页

- **WHEN** 打开创造模式物品栏
- **THEN** 有一页的标题翻译键是 `itemGroup.mcwfurnitures`，里面正好是这 96 个方块物品，先后顺序和 jar 里 `TabInit` 列它们的先后一样

### Requirement: 朝向和形状

96 个柜台方块 SHALL 都有 `facing` 属性（`north`、`east`、`south`、`west`，默认 `north`）。放置时 `facing` SHALL 等于玩家的水平朝向（照 `Counter.getStateForPlacement` 的 `getHorizontalDirection()`，不取反）。轮廓和碰撞形状 SHALL 照 `Counter` 里四个朝向各自的 `VoxelShape`，都是少了一个 1/16 格厚的面的整格。

#### Scenario: 放置时朝向跟着玩家

- **WHEN** 玩家面朝北放下 `mcwfurnitures:oak_counter`，再面朝东放下一个 `mcwfurnitures:oak_drawer_counter`
- **THEN** 第一个的 `facing` 是 `north`，第二个的 `facing` 是 `east`

#### Scenario: 四个朝向的形状

- **WHEN** 查 `mcwfurnitures:oak_counter` 四个朝向的轮廓形状（单位是 1/16 格）
- **THEN** `north` 是 (0, 0, 0) 到 (16, 16, 15)；`east` 是 (1, 0, 0) 到 (16, 16, 16)；`south` 是 (0, 0, 1) 到 (16, 16, 16)；`west` 是 (0, 0, 0) 到 (15, 16, 16)；碰撞形状和轮廓形状相同

#### Scenario: 四种后缀形状一样

- **WHEN** 查 `mcwfurnitures:oak_drawer_counter`、`oak_double_drawer_counter`、`oak_cupboard_counter` 在 `facing=south` 时的轮廓形状
- **THEN** 三个都是 (0, 0, 1) 到 (16, 16, 16)

### Requirement: 橱柜柜台的合页

`_cupboard_counter` 方块 SHALL 另有 `hinge` 属性（`left`、`right`，默认 `left`）。放置时照 `CupboardCounter.getHinge`：取点击位置减去放置格坐标得到 dx、dz，玩家面朝北且 dx > 0.5、面朝南且 dx < 0.5、面朝西且 dz < 0.5、面朝东且 dz > 0.5 时是 `right`，其余是 `left`。其余三种后缀的方块 SHALL NOT 有 `hinge` 属性。

#### Scenario: 面朝北点在东半边

- **WHEN** 玩家面朝北，在点击位置 dx = 0.75 处放下 `mcwfurnitures:oak_cupboard_counter`
- **THEN** 方块的 `hinge` 是 `right`，`facing` 是 `north`

#### Scenario: 面朝北点在西半边

- **WHEN** 玩家面朝北，在点击位置 dx = 0.25 处放下 `mcwfurnitures:oak_cupboard_counter`
- **THEN** 方块的 `hinge` 是 `left`

#### Scenario: 另外三个朝向

- **WHEN** 玩家分别面朝南在 dx = 0.25、面朝西在 dz = 0.25、面朝东在 dz = 0.75 处放下 `mcwfurnitures:oak_cupboard_counter`
- **THEN** 三个的 `hinge` 都是 `right`

#### Scenario: 正好在中线上

- **WHEN** 玩家面朝北，在点击位置 dx = 0.5 处放下 `mcwfurnitures:oak_cupboard_counter`
- **THEN** 方块的 `hinge` 是 `left`

#### Scenario: 抽屉柜台没有合页属性

- **WHEN** 查 `mcwfurnitures:oak_drawer_counter` 的属性
- **THEN** 只有 `facing`，没有 `hinge`

### Requirement: 带储物的柜台右键打开 27 格

后缀是 `_drawer_counter`、`_double_drawer_counter`、`_cupboard_counter` 的 72 个方块 SHALL 带 27 格的方块实体（照 `StorageTileEntity`），界面标题翻译键是 `mcwfurnitures.container.threerows`。右键时照 `StorageCounter.useItemOn`：手里的物品就是这个方块自己的物品时不打开界面，照常放置；其余情况（空手或拿着别的物品）SHALL 打开 3 排 9 列的容器界面，手里的物品不被使用。后缀是 `_counter` 的 24 个方块 SHALL NOT 有方块实体，右键没有反应。

#### Scenario: 空手右键打开

- **WHEN** 玩家空手右键 `mcwfurnitures:oak_drawer_counter`
- **THEN** 打开了对着这一格的容器界面，3 排 9 列，标题翻译键是 `mcwfurnitures.container.threerows`

#### Scenario: 拿着别的物品右键也是打开

- **WHEN** 玩家拿着圆石右键 `mcwfurnitures:oak_cupboard_counter` 的侧面
- **THEN** 打开了它的容器界面，旁边没有放下圆石，手里的圆石数量不变

#### Scenario: 拿着同一种柜台右键是放置

- **WHEN** 生存玩家拿着 `mcwfurnitures:oak_drawer_counter` 右键另一个 `mcwfurnitures:oak_drawer_counter` 的侧面
- **THEN** 没有打开界面，被点的那一面旁边放下了一个新的 `mcwfurnitures:oak_drawer_counter`

#### Scenario: 拿着另一种柜台右键是打开

- **WHEN** 玩家拿着 `mcwfurnitures:birch_drawer_counter` 右键 `mcwfurnitures:oak_drawer_counter`
- **THEN** 打开了 `oak_drawer_counter` 的容器界面，没有放下新的方块

#### Scenario: 普通柜台不能存东西

- **WHEN** 放下 `mcwfurnitures:oak_counter`，玩家空手右键它
- **THEN** 这一格没有方块实体，没有打开界面

#### Scenario: 里面的东西随存档

- **WHEN** 在 `mcwfurnitures:oak_double_drawer_counter` 的第 1 排第 1 格放 5 个圆石，存档，再读回来
- **THEN** 这一格方块实体的格子 0 是 5 个圆石，方块的 `facing` 和存之前一样

### Requirement: 开关的声音

带储物的柜台，没有人开着时有人打开、最后一个人关上时 SHALL 各放一次声音（照 `StorageTileEntity` 里的开关计数器）：`_cupboard_counter` 放 `mcwfurnitures:block.cabinet_open` 和 `mcwfurnitures:block.cabinet_close`，`_drawer_counter` 和 `_double_drawer_counter` 放 `mcwfurnitures:block.drawer_open` 和 `mcwfurnitures:block.drawer_close`。音量 0.5，音高是 `nextFloat() * 0.1 + 0.9`。开关 SHALL NOT 改变方块状态（`openerCountChanged` 是空的）。

#### Scenario: 抽屉柜台的开关声

- **WHEN** 玩家打开 `mcwfurnitures:oak_drawer_counter` 的界面，再关上
- **THEN** 这一格的位置先放了一次 `mcwfurnitures:block.drawer_open`，后放了一次 `mcwfurnitures:block.drawer_close`，音量都是 0.5，音高都在 0.9 到 1.0 之间

#### Scenario: 橱柜柜台的开关声

- **WHEN** 玩家打开 `mcwfurnitures:oak_cupboard_counter` 的界面，再关上
- **THEN** 这一格的位置先放了一次 `mcwfurnitures:block.cabinet_open`，后放了一次 `mcwfurnitures:block.cabinet_close`，音量都是 0.5

#### Scenario: 开关不改方块状态

- **WHEN** 玩家打开 `mcwfurnitures:oak_cupboard_counter`（`facing=east`、`hinge=right`）的界面，再关上
- **THEN** 打开着和关上以后，这一格的方块状态都还是 `facing=east`、`hinge=right`

### Requirement: 拆掉时里面的东西掉出来

带储物的柜台被挖掉或换成别的方块时，27 格里的东西 SHALL 掉出来（照 `BlockEntity.preRemoveSideEffects`）。生存玩家挖掉柜台，方块 SHALL 掉它自己 1 个（照 jar 里的战利品表）；掉出来的柜台物品里不带原来的东西。

#### Scenario: 生存模式挖掉有东西的柜台

- **WHEN** `mcwfurnitures:oak_drawer_counter` 的格子 0 有 5 个圆石、格子 26 有 3 个 `minecraft:bread`，生存玩家把它挖掉
- **THEN** 世界里多了三个掉落物：1 个 `mcwfurnitures:oak_drawer_counter`、5 个圆石、3 个面包；这一格没有方块实体

#### Scenario: 再放下是空的

- **WHEN** 把上一步掉出来的 `mcwfurnitures:oak_drawer_counter` 捡起来再放下
- **THEN** 新放下的这一格方块实体 27 格全是空的

#### Scenario: 普通柜台只掉自己

- **WHEN** 生存玩家挖掉 `mcwfurnitures:oak_counter`
- **THEN** 世界里只多了一个掉落物：1 个 `mcwfurnitures:oak_counter`
