# compat-bridge-block-entities Specification

## Purpose

走兼容桥的 NeoForge 26.3 模组 jar 的方块实体：类型怎么注册，格子和引擎怎么保持同一份，自己的数据怎么存档，每刻回调、物品能力（漏斗）、比较器读数怎么接，出错时怎么处理。

## Requirements

### Requirement: 方块实体类型

走桥的模组往 `BLOCK_ENTITY_TYPE` 注册的类型 SHALL 注册到引擎，名字不变。方块带不带方块实体 SHALL 照原版问 `newBlockEntity`：返回 null 的、不是 `EntityBlock` 的不带。格子数、标题 SHALL 取自这个方块实体。类型没有列出这个方块时 SHALL 按模组装不上处理，日志里有方块的 id。

#### Scenario: 注册上

- **WHEN** 装上测试模组 `rmc_test_menus`，它的方块 `bin` 带 9 格的容器方块实体，标题是 `rmc_test_menus.container.bin`
- **THEN** 引擎里 `rmc_test_menus:bin` 属于类型 `rmc_test_menus:bin`，9 格，标题是 `rmc_test_menus.container.bin`

#### Scenario: 列在类型里但不带

- **WHEN** 类型的方块列表里有方块 `plain`，它不是 `EntityBlock`
- **THEN** 引擎里 `plain` 不带方块实体

#### Scenario: 类型没有列出方块

- **WHEN** 装一个模组，它的方块 `newBlockEntity` 返回的方块实体类型没有列出这个方块
- **THEN** 这个模组没装上，别的模组照常，日志里有一条错误含这个方块的 id

### Requirement: 格子和引擎是同一份

Java 代码经 `Container` 读到的 SHALL 是引擎里现在的东西，写的 SHALL 在这次回调结束前写回引擎。没动过的格子 SHALL 原样不变，包括物品带的名字。

#### Scenario: Java 读到界面放进去的

- **WHEN** 引擎往 `bin` 第 3 格放 5 个圆石，再让 Java 代码读第 3 格
- **THEN** 读到 5 个圆石

#### Scenario: Java 写的引擎看得到

- **WHEN** Java 代码把 `bin` 第 0 格的 5 个圆石拿走 2 个，放进第 8 格
- **THEN** 引擎里第 0 格是 3 个圆石，第 8 格是 2 个圆石

#### Scenario: 起过名字的物品挪一格

- **WHEN** `bin` 第 0 格是一把铁砧起名"小刀"、磨损 7 的铁剑，Java 代码把它挪到第 1 格
- **THEN** 引擎里第 1 格是铁剑，名字是"小刀"，磨损 7，第 0 格是空的

#### Scenario: 先撒东西再拆方块不会多出来

- **WHEN** `bin` 里有 5 个圆石，Java 代码先调 `Containers.dropContents`，再把这一格换成空气
- **THEN** 掉出来的圆石一共 5 个

### Requirement: 自己的数据和存档

调过 `setChanged` 以后，`saveAdditional` 写的内容 SHALL 进存档；读档以后 `loadAdditional` SHALL 读到同样的内容。没进存档的字段 SHALL 在方块还在时保持。方块挖掉重放 SHALL 是新的。

#### Scenario: 存了再读

- **WHEN** `clock` 的 `saveAdditional` 写整数 `ticks`、文字 `label` 和子对象 `more`，走到 `ticks` 是 10，存档，读到新的世界里
- **THEN** Java 代码读到 `ticks` 是 10，`label` 和 `more` 里的值不变

#### Scenario: 没存的字段接着用

- **WHEN** `clock` 有一个不写进存档的计数，世界走 10 刻
- **THEN** 这个计数是 10

#### Scenario: 挖掉重放

- **WHEN** `ticks` 是 10 的 `clock` 被挖掉，同一格再放一个，走 1 刻
- **THEN** `ticks` 是 1

### Requirement: 每刻回调

方块的 `getTicker` 给了回调的 SHALL 每刻调一次，里面能读写方块实体和世界。没给的 SHALL 不进 JVM。

#### Scenario: 每刻一次

- **WHEN** 放下 `clock`，世界走 10 刻
- **THEN** `ticks` 是 10，进 JVM 的次数比没放时多 10

#### Scenario: 没有回调的不进

- **WHEN** 放下 `bin`，世界走 10 刻
- **THEN** 进 JVM 的次数和没放时一样

### Requirement: 物品能力

方块实体是 `Container` 时，漏斗 SHALL 直接存取它的格子，能放进去、能抽出来，不管模组有没有登记物品能力（`Capabilities.Item.BLOCK`）。这和 NeoForge 26.3 一样：漏斗先看 `Container`，没有才问能力。不是 `Container` 的方块实体登记了物品能力时，SHALL 写一条含类型 id 的警告，漏斗碰不到它，模组照常装上。

#### Scenario: 漏斗放进去

- **WHEN** `bin` 登记了物品能力，上面的漏斗里有 3 个圆石，等漏斗搬完
- **THEN** `bin` 里有 3 个圆石

#### Scenario: 不认得的处理器

- **WHEN** 模组给类型 `clock` 登记了自己写的 `ResourceHandler`
- **THEN** 模组装上，日志里有一条警告含 `rmc_test_menus:clock`

### Requirement: 比较器

方块重写了 `hasAnalogOutputSignal` 和 26.3 的四个参数的 `getAnalogOutputSignal` 时，比较器 SHALL 读到它返回的值。只有旧的三个参数的写法 SHALL 读到 0。

#### Scenario: 读数来自 Java

- **WHEN** `meter` 的 `getAnalogOutputSignal` 返回第 0 格的数量，第 0 格有 7 个圆石，旁边放比较器
- **THEN** 比较器读到 7

#### Scenario: 旧写法读到 0

- **WHEN** 方块只有三个参数的 `getAnalogOutputSignal`，里面装满东西
- **THEN** 比较器读到 0

### Requirement: 方块实体出错

方块实体的方法抛异常 SHALL 不让游戏退出，写一条含方块 id、方法名和异常类名的错误，同一个方块的同一个方法只写一次。抛异常之前改了的格子 SHALL 照样写回。

#### Scenario: 每刻都抛

- **WHEN** `bad_clock` 的每刻回调先把第 0 格的东西挪到第 1 格再抛 `IllegalStateException`，世界走 5 刻
- **THEN** 日志里只有一条含 `rmc_test_menus:bad_clock` 和 `IllegalStateException` 的错误，东西的总数不变
