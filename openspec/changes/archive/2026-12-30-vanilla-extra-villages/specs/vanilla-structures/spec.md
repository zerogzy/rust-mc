## MODIFIED Requirements

### Requirement: 读数据包和模组 jar 里的结构

建 `minecraft:normal` 的生成器时 SHALL 读官方 jar、装上的模组 jar、世界目录 `datapacks/` 下的包里的结构数据，后面的盖前面的同名文件。数据包和模组 jar 里定义的结构集 SHALL 启用；只在官方 jar 里定义的结构集，模组用 `Registrar::enable_structure_sets` 点了名的 SHALL 启用，没点名的 SHALL NOT 启用。点了名而数据里没有的写警告、跳过。类型不是 `minecraft:jigsaw` 的结构抽到时没有起点。读不出来的文件写警告、跳过它和引用它的，世界照样能开。没有别的包、也没有点名的结构集时 SHALL NOT 读结构数据。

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
