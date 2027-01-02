# vanilla-structures Specification

## Purpose

原版世界里生成数据包和模组 jar 带的拼图式结构（`minecraft:jigsaw`）：读哪些结构数据、起点在哪、方块和生物怎么放进世界、地形怎么跟着改、老存档和装卸包时怎样、远景里画到哪一级，以及 `/locate structure`、`/place structure|jigsaw|template` 三条命令。

## Requirements

### Requirement: 读数据包和模组 jar 里的结构

建 `minecraft:normal` 的生成器时 SHALL 读官方 jar、装上的模组 jar、世界目录 `datapacks/` 下的包里的结构数据，后面的盖前面的同名文件。数据包和模组 jar 里定义的结构集 SHALL 启用；只在官方 jar 里定义的结构集，模组用 `Registrar::enable_structure_sets` 点了名的 SHALL 启用，没点名的 SHALL NOT 启用。点了名而数据里没有的写警告、跳过。类型是 `minecraft:jigsaw`、`minecraft:shipwreck`、`minecraft:buried_treasure` 的有起点，别的类型抽到时没有起点。读不出来的文件写警告、跳过它和引用它的，世界照样能开。没有别的包、也没有点名的结构集时 SHALL NOT 读结构数据。

#### Scenario: 数据包的结构集启用，官方的不启用

- **WHEN** 带着测试数据包（`crates/world/tests/data/structures-pack`，十个读得进来的结构集）建生成器
- **THEN** 启用的结构集正好是数据包里的十个；`minecraft:villages` 等官方结构集都不在里面，但数据包引用的官方模板池 `minecraft:empty` 读得到

#### Scenario: 坏文件不挡住世界

- **WHEN** 数据包里一个结构的 JSON 写坏了
- **THEN** 生成器建得出来，警告里有这个文件的名字，引用它的结构集不启用，别的结构集照常

#### Scenario: 没有包时不读

- **WHEN** 没有装模组 jar、世界里没有数据包
- **THEN** 生成器没有结构数据，`structures` 对任何区块都是没有

#### Scenario: 模组点名官方的结构集

- **WHEN** 没有数据包，登记处点名 `minecraft:villages` 和不存在的 `minecraft:nope`，建生成器；另外带着测试数据包再建一个
- **THEN** 前一个启用的正好是 `minecraft:villages`，警告里有 `minecraft:nope`；后一个启用的是数据包的十个加 `minecraft:villages`

#### Scenario: 还不支持的类型

- **WHEN** 登记处点名 `minecraft:igloos`，对一个选址选中的雪原区块算起点
- **THEN** 没有起点，也没有报错；`minecraft:igloo` 仍在 `all_structure_ids` 里

### Requirement: 结构起点照原版算

一个区块的结构起点 SHALL 照原版 26.3 `ChunkGenerator.createStructures`：结构集按注册表次序；集里没有一个结构的群系在群系源里的跳过；集里的结构在这个区块已经有起点的跳过整个集；过了选址（随机分布或同心环，种子和盐照原版）的照权重抽一个生成，没有片的不算。起点 SHALL 只由种子、区块位置和结构数据决定。

#### Scenario: 起点和直接拼出来的一致

- **WHEN** 用测试数据包和种子 12345，算一片 64×64 个区块里的全部起点；另外对每个启用的结构集、每个区块直接调 `structure` 的选址和拼接（它们和原版 26.3 导出的数据对过）
- **THEN** 两边的结构 id、起点区块、每一片的包围盒逐个相同；这一片里起点不少于 5 个

#### Scenario: 同一个结构不放两次

- **WHEN** 测试数据包里两个结构集放同一个结构、选址相同
- **THEN** 选中的区块只有一个这种结构的起点，是注册表次序在前的那个集放的

#### Scenario: 群系不对的没有起点

- **WHEN** 测试数据包里只许在沙漠生成的结构，选址落在森林里的区块
- **THEN** 那个区块没有它的起点

#### Scenario: 和算的先后无关

- **WHEN** 同一片区块，一次顺序单线程算起点，一次在新建的生成器上倒序、多线程算
- **THEN** 两次的起点逐个相同

### Requirement: 结构放进第一次生成的列

一列第一次生成时，包围盒和这一列相交的结构片（起点在周围 8 个区块以内）SHALL 写进去：模板的方块照原版的旋转、处理器，拼图方块换成 `final_state`，`structure_void` 不写；同一格后写的片盖先写的。引擎没有的方块 SHALL NOT 写，那一格保持没有结构时的样子，按方块 id 计数；`cave_air`、`void_air` 当 `air` 写。`liquid_settings` 是 `apply_waterlogging` 的片，能含水的方块 SHALL 照原版含水。地物片 SHALL 照原版的随机数放一次。方块实体 SHALL 带模板里的数据，能记战利品表的容器的 `LootTableSeed` 照原版取。

#### Scenario: 方块和模板一致

- **WHEN** 用测试数据包和种子 12345，取一个起点，由游戏第一次生成它的包围盒盖到的列；另外直接用 `structure` 算每一片要放的方块（它和原版 26.3 导出的数据对过）
- **THEN** 每一格最后一片写的方块（引擎有这种方块的），游戏里就是它；写了的格子不少于 100 个；拼图方块的位置上是它的 `final_state`，没有拼图方块

#### Scenario: 引擎没有的方块

- **WHEN** 测试数据包的一个模板里有一种引擎方块表里没有的方块
- **THEN** 那些格子和没有结构时的列相同；生成器的计数里这种方块的个数等于放下的片里它的个数

#### Scenario: 跨区块的片不断开

- **WHEN** 一片的包围盒跨两个区块，两列先后各自第一次生成
- **THEN** 两列里这一片的方块合起来和整片一次算出来的相同，和两列生成的先后无关

#### Scenario: 泡在水里的方块

- **WHEN** 一片 `apply_waterlogging` 的模板带着下半台阶、双层台阶和栅栏，盖到水里；另一片同样的模板是 `ignore_waterlogging`
- **THEN** 前一片里下半台阶和栅栏含水，双层台阶不含水；后一片照模板写的状态

#### Scenario: 挨着水的方块

- **WHEN** `apply_waterlogging` 的模板把栅栏放在原来不是水的格子：上面或四边挨着原有的水源；只挨着另一根刚灌上的栅栏；只挨着模板自己写的水；只有下面是水
- **THEN** 前两种含水，后两种不含水

#### Scenario: 灌上水的营火和蜡烛

- **WHEN** `apply_waterlogging` 的模板带着点着的营火、蜡烛，放进水里或者挨着原有的水源
- **THEN** 含水，而且灭了；没挨着水的照样点着

#### Scenario: 地物片

- **WHEN** 一个结构有地物片（干草堆），两种次序各生成它周围的列
- **THEN** 地物的方块都在，和次序无关，跨到邻居区块里的部分也在；生成器的计数里没有这个地物

#### Scenario: 箱子带战利品

- **WHEN** 模板里有两个写着 `LootTable` 的箱子和一个没写的木桶，第一次生成它们所在的列；其中一个箱子的位置玩家以前改过
- **THEN** 没改过的那个箱子记着这个表和一个种子，再生成一次种子相同；改过的那一格不变，也没有箱子的数据

### Requirement: 结构改地形

结构的 `terrain_adaptation` 不是 `none` 时，起点周围的地形 SHALL 照原版 `Beardifier` 改：最终密度逐方块加上 `Beardifier` 的值，`bury`、`beard_thin`、`beard_box`、`encapsulate` 各照原版的公式。`Beardifier` 影响不到的列 SHALL 和没有结构时逐方块相同。

#### Scenario: 四种都改了地形

- **WHEN** 测试数据包里 `beard_thin`、`beard_box`、`bury`、`encapsulate` 的结构各取一个起点，比起点周围的列在装饰之前的地形和没有结构时的地形
- **THEN** 四种里每一种都至少有 20 格不同；每一格不同的地方，它所在的那一列（同一个 x、z）里都有 `Beardifier` 的值不是 0 的格子（密度变了以后地表规则在这一列重铺，草、土、石头的分界跟着挪，挪到的格子本身的值可以是 0）；`beard_thin`、`beard_box` 的片正下方一格（片的包围盒底面以下、包围盒水平范围以内）是实心的格子不少于九成

#### Scenario: none 不改地形

- **WHEN** `terrain_adaptation` 是 `none` 的结构的起点周围
- **THEN** 片的包围盒以外的格子，和没有结构时的列只差在地物上；地形（装饰之前）逐方块相同

#### Scenario: 远处不受影响

- **WHEN** 一列离所有起点的包围盒都超过 3 个区块
- **THEN** 它的差别是空的，生成它不读任何模板

### Requirement: 结构附近的地物看得见结构

结构附近的区块装饰时，地形里 SHALL 已经有结构的方块：树、花草照原版的条件避开它，地物 SHALL NOT 盖掉结构里不能被替换的方块。

#### Scenario: 树不长进屋里

- **WHEN** 测试数据包的一个带屋顶的结构落在森林里，第一次生成它盖到的列
- **THEN** 每一片的包围盒里，模板写的不能被替换的方块最后都还在；包围盒里除了模板自己的，没有原木和树叶

### Requirement: 去过的地方不变

结构造成的差别（结构的方块、改过的地形、挪了位置的地物）SHALL 在一列第一次生成时并进这一列的改动、随存档保存；这一列已有的改动不被盖掉。记在 `generated` 里的列 SHALL NOT 再因为结构数据而变。

#### Scenario: 老世界装包

- **WHEN** 一个没有数据包时去过一片区块的世界，放进测试数据包再打开
- **THEN** 去过的列逐方块和原来相同，即使有起点的包围盒盖到它们；没去过的列里有结构

#### Scenario: 卸包

- **WHEN** 装着测试数据包生成了一个结构所在的列，存盘，把数据包拿掉再打开
- **THEN** 那些列逐方块和存盘前相同；没去过的列里没有结构

#### Scenario: 玩家的改动优先

- **WHEN** 一列还没生成时，在它里面结构要占的一格先写了一个方块（比如命令在没加载的列里放的），然后这一列第一次生成
- **THEN** 那一格是先写的那个方块，别的格子是结构的

### Requirement: 结构里的生物

模板里带的实体，种类引擎有的 SHALL 在它所在的列第一次生成时生成一只，位置、朝向照模板转好的，不会因为玩家走远而消失；引擎没有的种类 SHALL 跳过并按种类计数。记在 `generated` 里的列再读时 SHALL NOT 再生成。

模板里写着的数据（年龄、村民的种类和职业这些）SHALL 照 `StructureTemplate.placeEntities` 载入，拼图的片带的再按原因 `STRUCTURE` 做一遍 `finalizeSpawn`，`/place template` 的不做。`/place` 的几个命令和世界生成 SHALL 一样。

#### Scenario: 放一次

- **WHEN** 测试数据包的一个模板里有一只猫和一个村民，第一次生成它所在的列，存盘再开
- **THEN** 第一次生成时这只猫和这个村民各排进待放的队列一次，再开以后不再排；客户端取走以后那里有一只猫；没装 `vanilla_extra` 时没有村民，计数里 `minecraft:villager` 不少于 1（视图 `structure:test` 里查）

#### Scenario: 照模板里写的

- **WHEN** 装着 `vanilla_extra`，放官方平原村庄的 `unemployed`、`nitwit`、`baby` 三个村民模板，不转、转 90°、沿两个方向翻
- **THEN** 分别是没有职业的大人、傻子、小村民（年龄同模板），都穿平原的衣服，朝向是模板里的跟着转、翻以后的，离开很远也不消失

#### Scenario: 模板里的僵尸村民、羊、猫

- **WHEN** 载入官方沙漠僵尸村庄的 `nitwit`、村庄的 `sheep_1`、`cat_black`
- **THEN** 僵尸村民穿沙漠的衣服、是傻子；羊在拼图的片里重新挑颜色，`/place template` 的照模板里写的；猫身上没有引擎不认的键（`HandItems`、`variant` 这些查不到）

#### Scenario: 生成出来的村庄里有村民

- **WHEN** 找到一个平原村庄，把它各列排着的生物放进世界
- **THEN** 有村民，都穿平原的衣服，没有一个有工作职业（床和工作站要它们自己去认），没有一只算进引擎没有的

### Requirement: 结构的结果确定

同一个种子、同样的包，一列的差别 SHALL 逐格一样，和生成的先后、线程数、缓存里留着什么无关。没有启用的结构集时，生成的列 SHALL 和这个变更之前逐方块相同。

#### Scenario: 换次序和线程

- **WHEN** 测试数据包，一个结构周围 8×8 个区块，一次顺序单线程算差别，一次在新建的生成器上倒序、全部线程同时算
- **THEN** 每一列的差别相同

#### Scenario: 没有结构集时不变

- **WHEN** 不装任何包，和装一个不含结构集的数据包，各生成森林里 6×6 个区块
- **THEN** 两边逐方块相同，差别都是空的

### Requirement: 找结构的命令

`/locate structure <结构|#标签>` SHALL 照原版 `LocateCommand`：在执行位置周围 100 个区块里照 `findNearestMapStructure` 的找法找最近的起点，回答 `commands.locate.structure.success`（名字、x、`~`、z、水平距离向下取整），返回值是距离；找不到回 `commands.locate.structure.not_found`，id 不存在回 `commands.locate.structure.invalid`。起点区块去过、而且当时这个结构集没启用的不算。

#### Scenario: 找到最近的

- **WHEN** 测试数据包的世界里执行 `/locate structure ws:thin`
- **THEN** 成功，回答里的坐标是照原版的找法找到的 `ws:thin` 起点（执行位置所在的那一格里的那个，和直接算起点比出来的同一个），距离是到它的水平距离向下取整；这个起点的区块记成去过、当时没有这个结构集时，跳过它报下一圈的

#### Scenario: 标签

- **WHEN** 执行 `/locate structure #ws:houses`（标签里有两种结构）
- **THEN** 成功，名字显示成 `#ws:houses (实际找到的结构 id)`

#### Scenario: 找不到和不存在

- **WHEN** 执行 `/locate structure minecraft:village_plains`（官方的，没启用），和 `/locate structure ws:nope`、`/locate structure #ws:nope`
- **THEN** 前一个失败 `commands.locate.structure.not_found`，后两个失败 `commands.locate.structure.invalid`

### Requirement: 放结构的命令

`/place structure <结构> [位置]`、`/place jigsaw <池> <目标> <深度> [位置]`、`/place template <模板> [位置] [旋转] [镜像] [完整度] [种子] [strict]` SHALL 照原版 `PlaceCommand`：参数的范围和默认值、要求盖到的列已加载（否则 `argument.pos.unloaded`）、成功和失败的翻译键照原版。`/place structure` 不看群系。模板先镜像、再旋转，轴心是给的位置。

#### Scenario: 放一个结构

- **WHEN** 执行 `/place structure ws:twice <位置>`
- **THEN** 成功 `commands.place.structure.success`；位置所在区块为起点生成的每一片，包围盒里都有模板的方块；模板里的猫放下了

#### Scenario: 从模板池拼

- **WHEN** 执行 `/place jigsaw ws:hut ws:hut_door 3 <位置>`，和深度写 0、21
- **THEN** 前一个成功，放下的方块不少于起始模板的方块数；后两个是语法错误

#### Scenario: 放模板

- **WHEN** 执行 `/place template ws:hut <位置> clockwise_90`，和 `/place template ws:hut <位置> none none 0.5 7`
- **THEN** 第一个放下的每一格等于模板顺时针转 90° 后的方块；第二个放下的格子数在模板方块数的 30% 到 70% 之间，同样的种子再放一次结果相同

#### Scenario: 镜像放模板

- **WHEN** 执行 `/place template ws:hut <位置> none left_right`、`… none front_back`、`… clockwise_90 front_back`
- **THEN** 前两个分别是模板沿 z、沿 x 翻过来的样子，第三个是先沿 x 翻、再顺时针转 90° 的样子；有朝向的方块朝向跟着翻

#### Scenario: 没加载和不存在

- **WHEN** 位置在没加载的列里；模板 id 不存在
- **THEN** 分别失败 `argument.pos.unloaded`、`commands.place.template.invalid`

### Requirement: 远景里看得见近处的结构

远景一格宽 1 格和 2 格的两级里，没去过的列 SHALL 用有结构的列算地面和上面的东西；去过的列照旧用没有结构的列加存下来的改动。

#### Scenario: 细的两级有结构

- **WHEN** 测试数据包，一个结构所在的区块没去过，问远景一格宽 1 格和 2 格那两级在结构墙上一列的高度
- **THEN** 等于有结构的列在那里最高的远景画得出来的方块（整格的方块、树叶，和 far-roofs 说的半砖、楼梯、玻璃），而且高于没有结构时的；同一列记成去过以后，远景和没有结构时相同

### Requirement: 看得见结构

客户端 SHALL 有测试视图 `structure:test`（测试数据包的世界，站到离原点最近的一座露出地面的 `ws:thin` 小屋旁边，断言结构写的方块在世界里、有木板和圆石、小屋里有猫、没放的方块只有测试包里引擎没有的那三种）和 `structure:katters`（`--datapack` 给出 Katter's Structures，站到离原点最近的一个露出地面的启用的结构旁边截图，断言结构写的方块在世界里）。视图失败时退出码非 0。

#### Scenario: 两个视图

- **WHEN** 用 release 客户端 `--offscreen` 跑 `structure:test` 和 `structure:katters`（后一个要本机的 Katter's jar）
- **THEN** 都以退出码 0 结束并写出截图；截图里看得见结构
