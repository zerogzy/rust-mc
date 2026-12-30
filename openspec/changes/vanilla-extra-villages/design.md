# 设计

原件都在 26.3 源码 `net/minecraft/world/level/` 下。

## D1 启用官方结构集

NeoForge 没有对应的登记：官方结构集在那里一直开着，模组只加自己的 json。底层不做原版内容，所以开关是我们自己的：

- `Registrar::enable_structure_sets(&[&str])`，名字写全（`minecraft:villages`）。写得不像 id 由 `build` 报错；几个模组点同一个只算一次。
- 存在 `world::generator::Registry`。`GeneratorFactory` 多一个参数 `&Registry`，生成器从那里取。不放进 `GeneratorContext`：那样每个造它的地方（二十几处）都要填，漏填就悄悄没有村庄。
- `structures::load`：结构集"不是来自官方 jar，或者点了名"就启用。没有带结构集的包、但点了名，也要读官方 jar。点了名而数据里没有的写一条警告，世界照样开。
- 缓存的键加上点名的清单。

官方集被数据包盖掉时本来就启用，用的是数据包的内容。生成记录（`Generated`）里照旧记启用的集，所以装上以前去过的列不变，`/locate` 也跳过它们。

## D2 地物片和战利品的种子一起算

原版 `ChunkGenerator.applyBiomeDecoration`：每个步骤先放结构、再放地物。每个结构 `setFeatureSeed(装饰种子, 它在这一步骤里的次序, 步骤)`，次序数的是注册表里这一步骤的全部结构，没启用的也算。这个区块里它的全部起点、全部片共用这个随机数，照片的先后用：

- 模板片：每放成一个 `RandomizableContainer` 的方块，取一个 `nextLong` 当 `LootTableSeed`（`StructureTemplate.placeInWorld`）。有没有战利品表都取。
- 地物片：`PlacedFeature.place(level, generator, random, position)`，不查群系。

两者交错，地物用掉多少随机数又看地形，所以放在同一处、照同一个先后算：

1. `Structures::build` 照旧先把模板的方块写进有结构的地形，另外给这个区块留一张单子：每个结构一段（步骤、次序），段里是"一个容器""一个地物"或"一片模板"（只有地物后面的，见下），照片的先后。同一种结构的几个起点照原版 `LongOpenHashSet` 的遍历次序（`start_order.rs`）。
2. `Decorator::decorate` 每个步骤开始时叫一次钩子。钩子照单子走，容器取种子，地物往 `Region` 里放。
3. 种子连同位置记进清单（`Lists`），由 `baked` 带出去。

地物片的大小是 0，包围盒只有一格，所以正好属于一个区块；写到邻居里的部分走清单现成的跨区块办法。

后面的模板片会盖掉前面地物片写的方块：官方村庄里约三分之一有这种区块（种子 12345 数出来 156 个里 51 个）。模板全在地物前面写的话，地物看到的格子就不同，`BlockPileFeature` 只在空格子上取后面的随机数，之后的箱子种子也会跟着变。所以：

- 一个区块里第一个地物片之后还有模板时，`build` 另留一份放第一个地物片时的样子（`Built::before`），后面每片模板写的格子也进单子。
- 装饰这个区块时中间那块从 `before` 开始，钩子照先后写模板、放地物。邻居看到的仍然是模板写完的样子。
- 没有这种情况的区块不多留，也不多写。

## D3 方块实体的数据

`Baked`、`Placed` 加 `entities`：位置、模板里的数据、`LootTableSeed`。

- `ChunkStore::bake` 只收真的写进这一列的格子的，玩家的改动优先的规矩不变。
- 和结构带的生物走同一条路：专用服务端、单人各在取 `spawned` 的地方一起取，`Game` 用现成的 `block_nbt::load` 载入。那一格已经不是方块实体时不做事。
- 每次收完生成好的列马上载入，中间不存盘、不卸列，所以箱子和它的内容一起进存档。单人的服务端两刻之间、暂停时也收列（`Level::again`），那里同样马上载入。
- 开箱时照现成的办法按表和种子出东西。

`structure` 和 `sim` 各有一份 NBT 类型，在 `sim` 里转一次。

`/place structure`、`/place jigsaw`、`/place template` 也带上数据；前两个的种子取世界的随机数，`/place template` 的取自命令给的种子。地物片在命令里仍然不放：命令写的是玩家改过的世界，要另做一个能读写它的 `WorldGenLevel`。写进 `debt.md`。

## D4 含水

`StructureTemplate.placeInWorld`，`liquid_settings` 是 `apply_waterlogging` 时（村庄是）：

- 写之前那一格是水源，写的方块有 `waterlogged` 属性：写成含水。双层台阶除外（`SlabBlock.canPlaceLiquid`）。
- 写之前不是水源的这类方块，写完整片以后看上、北、东、南、西：有水源、而且不是这一片自己写的水，就含水；反复做到没有变化。
- 邻居在别的区块里时看没有结构的地形。原版看的是当时的世界，会随区块生成的先后变；我们要求结果确定。写进 `debt.md`。

## D5 `cave_air`

引擎没有 `cave_air`、`void_air`，查方块状态时换成 `air`。

## D6 性能

村庄每 34×34 个区块一个，附近的区块要算两遍（有结构、没结构）。现有的基准和办法照用：`bench_structures` 加一个"点名启用官方集"的参数，量读数据、一列多花多少、飞行时的帧。数字写进 `bench.md`，和现有结构的数字、改之前的 main 比。

不装 `vanilla_extra`、也没有带结构集的包时，`structures` 仍是 `None`，一列怎么算和以前完全一样。

## D7 怎么确认和原版一样

- 起点和片：`crates/structure` 的拼接已经和 26.3 导出的数据对过，测试要覆盖五种村庄的起点池。
- 地物片和战利品种子：用 `tools/结构导出` 从原版导出几个村庄区块放完结构那一步的方块和 `LootTableSeed`，存进 `mods/vanilla_extra/tests/data/villages-vanilla/`（来源和格式见里面的 `说明.md`），测试逐个比。
- 画面：每种村庄先写下原版该有什么，再逐条看图。
