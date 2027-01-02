# mod-menus Specification

## Purpose

模组注册自己的菜单类型和界面，方块右键能打开；方块实体有每刻回调、自己的存档数据和自定义名字；模组能注册方块实体渲染器。命名和语义照原版 26.3 的 `MenuType`、`AbstractContainerMenu`、`Slot`、`AbstractContainerScreen`、`BlockEntityTicker`、`BlockEntity`、`BaseContainerBlockEntity`、`BlockEntityRenderer`，和 NeoForge 26.3 的 `RegisterMenuScreensEvent`、`EntityRenderersEvent.RegisterRenderers`。

场景里的测试模组是 `rmc_test_a`，它的方块 `bin` 带 9 格的方块实体，右键打开菜单 `rmc_test_a:bin`：先 9 个容器格子（3×3，左上角 (62, 17)，间距 18），再背包 27 格（左上角 (8, 84)），再快捷栏 9 格（(8, 142) 起）。容器格子 7 每格最多 1 个，格子 8 只收圆石。Shift 点容器格子倒着搬进玩家物品栏；Shift 点玩家物品栏的圆石先往格子 8、再往格子 0 到 7 搬，别的东西往格子 0 到 7 搬。

## Requirements

### Requirement: 注册菜单类型

模组 SHALL 能在初始化时注册菜单类型（照 `MenuType`）：名字用这个模组的命名空间，按先后列出每个格子指向容器的第几格还是玩家物品栏的第几格、画在界面的哪里，以及 Shift 点击的搬法。同一个名字注册两次、玩家物品栏的格子编号超过 35 时 SHALL 启动失败，报错信息里含有菜单类型的名字。

#### Scenario: 注册成功

- **WHEN** 装上 `rmc_test_a`，按名字 `rmc_test_a:bin` 查菜单类型
- **THEN** 查得到，有 45 个格子，第 0 个指向容器第 0 格、位置 (62, 17)，第 9 个指向玩家物品栏第 9 格、位置 (8, 84)，第 36 个指向玩家物品栏第 0 格、位置 (8, 142)

#### Scenario: 名字重复

- **WHEN** 测试模组用名字 `dup_menu` 注册两次菜单类型
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:dup_menu`

#### Scenario: 玩家格子编号超出

- **WHEN** 测试模组注册的菜单类型 `bad_menu` 里有一个格子指向玩家物品栏第 36 格
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:bad_menu`

### Requirement: 方块打开自己的菜单

方块行为的右键处理里 SHALL 能打开一种菜单，对着某一格的方块实体（照 `Player.openMenu`）。界面 SHALL 按菜单类型的格子排列，里面的东西就是那个方块实体的格子和玩家的物品栏，改动立刻写回。打开和关上时 SHALL 照通用容器一样调方块实体类型的开关回调。这一格没有方块实体时 SHALL NOT 打开，写一条警告。

#### Scenario: 右键打开

- **WHEN** 玩家空手右键 (0, 64, 0) 的 `rmc_test_a:bin`，容器第 4 格里有 3 个泥土
- **THEN** 打开的是菜单 `rmc_test_a:bin`，界面 (80, 35) 的格子里是 3 个泥土

#### Scenario: 放进去的东西写回

- **WHEN** 快捷栏第 1 格有 5 个圆石，在 `bin` 的界面里点它、再点容器第 0 格，然后关上界面
- **THEN** 方块实体第 0 格是 5 个圆石，快捷栏第 1 格是空的

#### Scenario: 开关回调

- **WHEN** 一个玩家打开 `rmc_test_a:bin` 的界面，再关上
- **THEN** 方块实体类型的“打开”和“关上”回调各调了一次，先开后关

#### Scenario: 没有方块实体不打开

- **WHEN** 方块行为对着没有方块实体的一格打开菜单 `rmc_test_a:bin`
- **THEN** 没有界面打开

### Requirement: 格子的规则

菜单类型的容器格子 SHALL 能限制收什么（照 `Slot.mayPlace`）和每格最多几个（照 `Slot.getMaxStackSize`）。不收的东西 SHALL NOT 能用任何点法放进去；超过上限的部分 SHALL 留在原处。

#### Scenario: 不收的放不进去

- **WHEN** 鼠标拿着 5 个泥土，左键点 `bin` 的容器第 8 格
- **THEN** 第 8 格还是空的，鼠标上还是 5 个泥土

#### Scenario: 每格上限

- **WHEN** 鼠标拿着 5 个泥土，左键点 `bin` 的容器第 7 格
- **THEN** 第 7 格是 1 个泥土，鼠标上剩 4 个

### Requirement: Shift 点击按菜单的搬法

Shift 点击 SHALL 照菜单类型给的搬法（照 `quickMoveStack` 和 `moveItemStackTo`）：搬法对点的是第几格、是什么东西，给出依次尝试的几段格子和每段的方向；一段搬动了就不试后面的段；每一段先补满同种的，再放进第一个能放的空格，格子的规则照样算数。

#### Scenario: 容器搬到玩家

- **WHEN** 玩家物品栏是空的，Shift 点 `bin` 的容器第 0 格里的 5 个泥土
- **THEN** 容器第 0 格是空的，快捷栏最后一格（玩家物品栏第 8 格）是 5 个泥土

#### Scenario: 按东西分流

- **WHEN** 容器是空的，Shift 点快捷栏里的 5 个圆石，再 Shift 点快捷栏里的 5 个泥土
- **THEN** 容器第 8 格是 5 个圆石，第 0 格是 5 个泥土

#### Scenario: 搬不动就不动

- **WHEN** 容器第 0 到 7 格都塞满了石头（第 7 格 1 个），第 8 格是空的，Shift 点快捷栏里的 5 个泥土
- **THEN** 快捷栏里还是 5 个泥土，容器没有变化

### Requirement: 注册界面

模组 SHALL 能在客户端部分给菜单类型注册界面（照 `RegisterMenuScreensEvent.register`）：背景贴图和贴图总大小、界面的宽高（默认 176×166）、标题的位置（默认 (8, 6)）、玩家物品栏标题的位置（默认 (8, 界面高 − 94)）、标题颜色（默认 0xFF404040）。界面 SHALL 居中，背景画贴图左上角宽高那么大的一块。标题 SHALL 是方块实体的自定义名字，没有就是类型的翻译键。一种菜单注册两次界面时 SHALL 启动失败，报错信息里含有菜单类型的名字。打开没有注册界面的菜单时 SHALL NOT 有界面打开，写一条警告（照 `MenuScreens.create`）。

#### Scenario: 默认的位置

- **WHEN** 只给贴图注册一个界面，查它的宽高和标题位置
- **THEN** 宽高是 176×166，标题在 (8, 6)，玩家物品栏标题在 (8, 72)，颜色是 0xFF404040

#### Scenario: 界面大小和居中

- **WHEN** `rmc_test_a:bin` 注册的界面宽高是 176×166，窗口的界面大小是 427×240，打开它
- **THEN** 界面左上角在 (125, 37)，容器第 0 格在 (187, 54)

#### Scenario: 没有注册界面的菜单

- **WHEN** 右键打开菜单 `rmc_test_a:no_screen` 的方块，这种菜单没有注册界面
- **THEN** 没有界面打开，日志里有一条警告，含有 `rmc_test_a:no_screen`

#### Scenario: 重复注册界面

- **WHEN** 测试模组给同一种菜单 `rmc_test_a:twice` 注册两次界面
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:twice`

### Requirement: 方块实体每刻回调

方块实体类型 SHALL 能带一个每刻回调（照 `BlockEntityTicker`）：方块所在的区块在走刻时，每刻调一次，参数是这一格的位置和方块状态，回调里能读写方块实体的格子和数据、改方块。方块没了 SHALL 不再调；读档以后 SHALL 接着调。没有回调的类型 SHALL NOT 调任何东西，方块实体也不会因此被移除。

#### Scenario: 每刻一次

- **WHEN** 放下 `rmc_test_a:bin`（它的每刻回调把自己数据里的 `ticks` 加 1），世界走 10 刻
- **THEN** 数据里的 `ticks` 是 10

#### Scenario: 挖掉就停

- **WHEN** `rmc_test_a:bin` 走了 3 刻后换成石头，再走 5 刻
- **THEN** 回调一共调了 3 次

#### Scenario: 读档后接着走

- **WHEN** `rmc_test_a:bin` 走了 4 刻，存档、读档，再走 6 刻
- **THEN** 数据里的 `ticks` 是 10

#### Scenario: 没有回调的不受影响

- **WHEN** 放下没有每刻回调的 `rmc_test_a:crate`，格子 0 放 5 个圆石，世界走 10 刻
- **THEN** 方块实体还在，格子 0 还是 5 个圆石

### Requirement: 方块实体自己的数据随存档

方块实体类型 SHALL 能带一份自己的数据：方块实体建出来时用默认值，方块行为和每刻回调里能取出来改，存档时调它的 `save_additional`、读档时调 `load_additional`（照 `BlockEntity.saveAdditional`、`loadAdditional`）。同一个方块改属性时数据 SHALL 留着，换成别的方块时一起没了。当前存档格式里没有这份数据时 SHALL 照常读，数据是默认值。版本低于 4 的世界按 level-storage 拒绝打开。

#### Scenario: 存下再读回来

- **WHEN** 把 `rmc_test_a:bin` 数据里的 `label` 改成 `甲`，存档再读档
- **THEN** 读回来的 `label` 是 `甲`

#### Scenario: 旧存档没有数据

- **WHEN** 读一份方块实体记录里没有这份数据的存档，这一格是 `rmc_test_a:bin`，格子 0 有 5 个圆石
- **THEN** 读得出来，格子 0 是 5 个圆石，`label` 是空串

#### Scenario: 换方块就没了

- **WHEN** `label` 是 `甲` 的 `rmc_test_a:bin` 换成石头，再换回 `rmc_test_a:bin`
- **THEN** `label` 是空串

### Requirement: 自定义名字

改过名的方块物品放下以后，带格子的模组方块实体 SHALL 记住这个名字，界面标题用它（照 `BaseContainerBlockEntity.getName`），随存档。挖掉时掉的方块物品 SHALL 只在方块实体类型写明“掉落带名字”时带着它（对应战利品表里的 `copy_components` 带 `custom_name`）；没写明的不带。

#### Scenario: 放下后标题是名字

- **WHEN** 把改名为 `零件` 的 `rmc_test_a:bin` 放在 (0, 64, 0)，打开界面
- **THEN** 标题是 `零件`

#### Scenario: 名字随存档

- **WHEN** 上面那个方块存档再读档
- **THEN** 方块实体的名字还是 `零件`

#### Scenario: 写明的掉落带名字

- **WHEN** `rmc_test_a:bin`（写明掉落带名字）和 `rmc_test_a:crate`（没写明）都用名字 `零件` 放下，再算它们的掉落
- **THEN** `bin` 掉的物品名字是 `零件`，`crate` 掉的物品没有自定义名字

### Requirement: 方块实体渲染器

模组 SHALL 能在客户端部分给方块实体类型注册一个渲染器（照 `RegisterRenderers.registerBlockEntityRenderer`）：每帧对画得到的这种方块实体调一次，参数里有位置、方块状态、格子里的东西、这一帧的刻内进度、光照和以这一格的角为原点的矩阵，用世界画图接口画。没有注册渲染器的类型 SHALL NOT 多画东西。给没注册过的类型名注册时 SHALL 写一条警告，不影响启动。

#### Scenario: 每个方块实体调一次

- **WHEN** 世界里有两个 `rmc_test_a:bin`，相机在旁边，画一帧
- **THEN** `bin` 的渲染器调了两次，位置各是那两格

#### Scenario: 太远不画

- **WHEN** `rmc_test_a:bin` 离相机 100 格，画一帧
- **THEN** 它的渲染器没有调

### Requirement: 试点 Macaw 家具的菜单和界面

`mcwfurnitures` SHALL 照 jar 注册菜单类型 `mcwfurnitures:example_chest`（`FurnitureStorageContainer`）和它的界面（`FurnitureStorageScreeen`）：63 个格子，前 27 个在 (8, 18) 起 9 列 3 排，照 jar 指向玩家物品栏第 0 到 26 格；接着背包 27 格 (8, 84)，快捷栏 9 格 (8, 142)。Shift 点前 27 格倒着搬到后 36 格，点后 36 格顺着搬到前 27 格。背景是 `mcwfurnitures:textures/gui/generic_27.png`，256×256，宽高 176×166。柜台 SHALL 照 jar 继续打开三排箱子菜单（`ChestMenu.threeRows`），没有方块打开 `example_chest`。

#### Scenario: 菜单类型照 jar

- **WHEN** 装上 `mcwfurnitures`，查菜单类型 `mcwfurnitures:example_chest`
- **THEN** 有 63 个格子，第 0 个和第 26 个指向玩家物品栏第 0、26 格，位置 (8, 18)、(152, 54)；第 27 个指向玩家物品栏第 9 格，位置 (8, 84)；第 62 个指向玩家物品栏第 8 格，位置 (152, 142)

#### Scenario: Shift 点击照 jar

- **WHEN** 查 `example_chest` 对第 0 格和第 30 格的 Shift 搬法
- **THEN** 第 0 格是往 27 到 62 倒着搬，第 30 格是往 0 到 26 顺着搬

#### Scenario: 界面和贴图

- **WHEN** 查 `example_chest` 注册的界面，按贴图名在 `run/mods/` 的家具 jar 里找
- **THEN** 贴图是 `mcwfurnitures:textures/gui/generic_27.png`，jar 里有，大小 256×256；界面 176×166

#### Scenario: 柜台还是三排箱子

- **WHEN** 空手右键 `mcwfurnitures:oak_drawer_counter`
- **THEN** 打开的是通用的三排箱子界面，不是 `example_chest`

### Requirement: 界面里画动物和自己的字

模组的菜单界面 SHALL 能在背景和标题之后再画字（`extractLabels`），画的时候读得到对着的方块实体的物品和同步过来的数据；SHALL 能放一只跟着鼠标转的动物，按方块实体的数据决定画不画。

#### Scenario: 鸡笼界面

- **WHEN** 打开装着鸡的鸡笼，再打开空的鸡笼
- **THEN** 前一个画着一只鸡和它饱几分，后一个没有鸡

### Requirement: 只能看的格子

模组菜单的格子 SHALL 能设成只能看：放不进去，点了、Shift 点了 SHALL 都拿不走（`mayPlace`、`mayPickup`）。

#### Scenario: 点只能看的格子

- **WHEN** 只能看的格子里有东西，左键点它，再 Shift 点它
- **THEN** 东西还在那一格，鼠标上和背包里都没有多出来

### Requirement: 格子自己看放不放得进

模组菜单的格子 SHALL 能照放进来的东西和容器里现有的东西定放不放得进（`Slot.mayPlace`）；鼠标放和 Shift 搬 SHALL 都照它。

#### Scenario: 分两类的架子

- **WHEN** 打开高级厨具架，拿石头点第一格；再拿打火石点第一格和第六格
- **THEN** 石头哪也放不进，打火石放不进第一格，放得进第六格

### Requirement: 对着生物的菜单

生物的右键处理 SHALL 能给右键的玩家打开一种菜单，对着这只生物（照 `Player.openMenu` 和 `Merchant`）。格子里的东西、放得进什么、结果是什么由登记在实体类上的菜单规则决定，由服务端结算。标题由菜单规则在打开时给，没给的照菜单类型的翻译键。单人和专用服务器 SHALL 一样。

#### Scenario: 右键打开

- **WHEN** 玩家右键一只登记了菜单的测试生物
- **THEN** 玩家开着这种菜单，对着的是这只生物

#### Scenario: 放原料出结果

- **WHEN** 测试生物的菜单规则是 1 个圆石换 1 个泥土，玩家把 5 个圆石放进原料格，点一下结果格
- **THEN** 鼠标上是 1 个泥土，原料格剩 4 个圆石

#### Scenario: 专用服务器上的玩家

- **WHEN** 连着专用服务器的玩家右键测试生物，放原料、拿结果
- **THEN** 他的客户端开着登记的界面，看到的格子和服务端一样

#### Scenario: 菜单的标题

- **WHEN** 菜单规则的标题分别是纯文字「老王」、翻译键、没有，专用服务器上的玩家各打开一次
- **THEN** 他的界面上分别写着「老王」、那个键的译文、菜单类型的译文

### Requirement: 对着生物的菜单什么时候关

生物死了、不在了，或者离玩家超过实体交互距离加 4 格，或者换成别的界面时，菜单 SHALL 关掉，并让菜单规则知道。关掉时原料格里的东西 SHALL 还给玩家，物品栏放不下的掉在玩家那里（照 `MerchantMenu.removed`）。

#### Scenario: 生物死了

- **WHEN** 菜单开着、原料格里有 5 个圆石，测试生物死了
- **THEN** 菜单关了，5 个圆石回到玩家的物品栏

#### Scenario: 走远了

- **WHEN** 菜单开着，玩家被传送到 20 格外
- **THEN** 菜单关了

#### Scenario: 换成别的界面

- **WHEN** 菜单开着、原料格里有 5 个圆石，模组的命令给他打开工作台的界面
- **THEN** 菜单规则收到一次关掉，5 个圆石回到玩家的物品栏

### Requirement: 菜单多发的数据和按钮

菜单规则 SHALL 能给开着它的客户端发一份自己的数据，变了才再发；界面 SHALL 能发一个按钮编号给菜单规则。没开着这个菜单的玩家发来的按钮 SHALL NOT 有效果。

#### Scenario: 数据变了

- **WHEN** 菜单开着，菜单规则的数据从 `1` 变成 `2`，再过 20 刻不变
- **THEN** 客户端先后收到 `1` 和 `2`，各一次

#### Scenario: 数据比界面先到

- **WHEN** 客户端先收到 1 号容器的数据 `1`，再收到打开 1 号容器界面的包
- **THEN** 界面一打开就有数据 `1`；换开 2 号容器时没有 1 号的数据

#### Scenario: 没开着就按

- **WHEN** 一个玩家开着测试生物的菜单，另一个没开着菜单的玩家用那个菜单的容器编号发来按钮 3
- **THEN** 菜单规则没有收到按钮

### Requirement: 对着方块的合成菜单

模组 SHALL 能登记一种对着一格方块打开的菜单，原料格是菜单自己的，不在方块实体里（照 `ItemCombinerMenu`、`LoomMenu`、`CartographyTableMenu`）。收什么、出什么、拿走时用掉什么、按钮做什么由登记的规则决定，由服务端结算；规则 SHALL 能看世界里的地图。这一格不需要方块实体。单人和专用服务器 SHALL 一样。

#### Scenario: 放原料出结果

- **WHEN** 测试方块的规则是 1 个圆石换 1 个泥土，玩家右键它，把 5 个圆石放进原料格，点一下结果格
- **THEN** 鼠标上是 1 个泥土，原料格剩 4 个圆石

#### Scenario: 两个人各开各的

- **WHEN** 两个玩家开着同一格方块的菜单，其中一个放进 5 个圆石
- **THEN** 另一个的原料格还是空的

#### Scenario: 按钮

- **WHEN** 玩家开着菜单，按下按钮 1，再按下没有的按钮 99
- **THEN** 规则两次都收到编号；按 1 以后结果换成规则定的另一样，按 99 没有变

#### Scenario: 专用服务器上的玩家

- **WHEN** 连着专用服务器的玩家右键测试方块，放原料、拿结果
- **THEN** 他的客户端开着登记的界面，看到的格子和服务端一样

### Requirement: 对着方块的合成菜单什么时候关

那一格不再是打开时的那种方块，或者离玩家超过方块交互距离加 4 格，或者换成别的界面时，菜单 SHALL 关掉。关掉时原料格里的东西 SHALL 还给玩家，放不下的掉在玩家那里（照 `AbstractContainerMenu.clearContainer`）。

#### Scenario: 方块被挖了

- **WHEN** 菜单开着、原料格里有 5 个圆石，那一格变成空气
- **THEN** 菜单关了，5 个圆石回到玩家的物品栏

#### Scenario: 打开之前方块就没了

- **WHEN** 玩家右键测试方块，同一刻里菜单打开以前，那一格变成空气或石头
- **THEN** 最迟下一刻菜单关了，这期间点它没有用

#### Scenario: 走远了

- **WHEN** 菜单开着、原料格里有 5 个圆石，玩家被传送到 20 格外
- **THEN** 菜单关了，5 个圆石回到玩家的物品栏

#### Scenario: 退出时

- **WHEN** 连着专用服务器的玩家开着菜单、原料格里有 5 个圆石，断开后重新连上
- **THEN** 5 个圆石在他的物品栏里
