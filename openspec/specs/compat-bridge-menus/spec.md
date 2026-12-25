# compat-bridge-menus Specification

## Purpose

走兼容桥的 NeoForge 26.3 模组 jar 的菜单和界面：方块打开 Java 写的菜单，格子的规则、Shift 点击和还能不能开着跑 jar 里的代码，界面由 jar 里的 `AbstractContainerScreen` 子类画。

场景里的测试模组是 `rmc_test_menus`。它的方块 `bin` 带 9 格的方块实体，右键打开自己的菜单 `rmc_test_menus:bin`：先 9 个容器格子（3×3，左上角 (62, 17)，间距 18），再背包 27 格（左上角 (8, 84)），再快捷栏 9 格（(8, 142) 起）；容器第 7 格每格最多 1 个，第 8 格只收圆石。

## Requirements

### Requirement: 打开菜单

Java 的 `Player.openMenu` SHALL 照 26.3 打开：`createMenu` 返回 `ChestMenu` 的开引擎的箱子界面；返回登记过类型的菜单的开这种菜单；返回 null 的不开。菜单类型没有登记过界面时 SHALL NOT 有界面打开，写一条含菜单类型 id 的警告。

#### Scenario: 箱子菜单

- **WHEN** 方块的 `createMenu` 返回 `ChestMenu.threeRows`，容器是它自己 27 格的方块实体，玩家右键它
- **THEN** 打开的是对着这一格的箱子界面，三排，标题是方块实体的标题

#### Scenario: 自己的菜单

- **WHEN** 玩家右键 `bin`
- **THEN** 打开的是菜单 `rmc_test_menus:bin`，有 45 个格子，第 0 个指向容器第 0 格、位置 (62, 17)，第 9 个指向玩家物品栏第 9 格，第 36 个指向玩家物品栏第 0 格

#### Scenario: 返回 null

- **WHEN** 方块的 `createMenu` 返回 null，玩家右键它
- **THEN** 没有界面打开，日志里没有错误

### Requirement: 格子的规则跑 Java

`Slot.mayPlace` 和 `Slot.getMaxStackSize` SHALL 由 jar 里的代码决定。

#### Scenario: 收不收

- **WHEN** 问 `bin` 的菜单，第 8 个格子收不收泥土、收不收圆石
- **THEN** 不收泥土，收圆石

#### Scenario: 每格上限

- **WHEN** 问 `bin` 的菜单，第 7 个格子最多放几个圆石，第 0 个格子最多放几个圆石
- **THEN** 分别是 1 和 64

### Requirement: Shift 点击跑 Java

Shift 点击 SHALL 调菜单的 `quickMoveStack`，`moveItemStackTo` 照 26.3 的规则：先补满同种的，再放进空格，格子的规则算数。东西的总数 SHALL 不变。

#### Scenario: 容器搬到玩家

- **WHEN** 玩家物品栏是空的，Shift 点 `bin` 容器第 0 格里的 5 个泥土
- **THEN** 容器第 0 格是空的，玩家物品栏第 8 格是 5 个泥土

#### Scenario: 先补满再放空格

- **WHEN** 容器第 2 格有 60 个圆石，别的格子是空的，Shift 点快捷栏里的 10 个圆石，`quickMoveStack` 往容器第 0 到 7 格顺着搬
- **THEN** 容器第 2 格是 64 个，第 0 格是 6 个，快捷栏那格是空的

#### Scenario: 搬不动

- **WHEN** 容器第 0 到 6 格各有 64 个石头，第 7 格有 1 个，Shift 点快捷栏里的 5 个泥土
- **THEN** 什么都没变

### Requirement: 还能不能开着

开着 Java 菜单时 SHALL 每刻调一次 `stillValid`，返回假时 SHALL 关上界面。关上时 SHALL 调菜单的 `removed` 一次。

#### Scenario: 方块没了

- **WHEN** `bin` 的菜单开着，用 `stillValid(ContainerLevelAccess, Player, Block)` 判断，把这一格换成石头
- **THEN** 下一刻 `stillValid` 是假

#### Scenario: 走远了

- **WHEN** `bin` 的菜单开着，玩家离它 20 格
- **THEN** 下一刻 `stillValid` 是假

#### Scenario: 开关各一次

- **WHEN** 打开再关上 `bin`，它的 `startOpen`、`stopOpen` 各记一次
- **THEN** 先记一次开，再记一次关

### Requirement: 界面由 Java 画

模组用 `RegisterMenuScreensEvent` 登记的界面 SHALL 由它的 Java 代码画，每帧进一次 JVM。界面的宽高 SHALL 取自 Java 对象，居中。贴图、文字、色块 SHALL 按 Java 给的坐标、大小、颜色画出来，颜色的透明度是 0 的文字照 26.3 不画。在 `super.extractContents` 之前画的 SHALL 在格子下面，之后画的 SHALL 在格子上面。

#### Scenario: 画的内容对得上

- **WHEN** `bin` 的界面宽高 176×166，先 `blit` 背景，再 `super.extractContents`，重写的 `extractLabels` 在 (8, 6) 用不透明的颜色画标题，最后画一个色块；界面左上角在 (125, 37)
- **THEN** 画出来依次是：(125, 37) 处 176×166 的背景、(133, 43) 处的标题、格子、色块

#### Scenario: 透明的文字不画

- **WHEN** 界面用颜色 4210752 画一行字
- **THEN** 这行字没有画

#### Scenario: 没接的画法

- **WHEN** 界面连着两帧调 `GuiGraphicsExtractor` 里没接的画法
- **THEN** 别的照常画，日志里只有一条警告含这个画法的名字

### Requirement: 菜单和界面出错

菜单和界面的 Java 代码抛异常 SHALL 不让游戏退出，写一条含菜单 id、方法名和异常类名的错误，同一处只写一次。`quickMoveStack` 抛异常时 SHALL 当没点过，东西不变。

#### Scenario: Shift 点击抛异常

- **WHEN** `quickMoveStack` 先把点的格子清空再抛 `IllegalStateException`，Shift 点两次
- **THEN** 全部格子不变，日志里只有一条含 `quickMoveStack` 和 `IllegalStateException` 的错误

#### Scenario: 画界面抛异常

- **WHEN** 界面画完背景以后抛异常，连着画两帧
- **THEN** 背景和格子照样画，日志里只有一条错误
