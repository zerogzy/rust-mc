# vanilla-coded-structures Specification

## Purpose

规定原版结构的定位、沉船和埋藏宝藏的生成及其战利品。说明定位命令和探险地图如何在不拼片的情况下找到同一个结构，以及放置命令如何处理写死的结构。

## Requirements

### Requirement: 找结构不拼片

找最近的结构（`/locate structure`、探险地图）时 SHALL 只算起点的位置和群系，不拼片、不建整片区块的起点；找到的结构和区块 SHALL 和拼出整座再看的一样：同样的圈和次序、照权重抽的结果、同一个结构不放两次的规则、`max_depth` 是 0 的没有起点，以及去过的区块那条规则。

#### Scenario: 和拼出来的一样

- **WHEN** 用测试数据包和种子 12345，对 64×64 个区块里的每个区块、每个启用的结构，分别问「这里有没有起点」和直接算起点
- **THEN** 两边逐个相同；其中有起点的不少于 5 个，有选址选中但群系不对的，有照权重抽第一个不行、第二个行的

#### Scenario: 深度 0 的没有

- **WHEN** 一个拼图式结构的 `size` 是 0，选址和群系都对
- **THEN** 找不到它，和直接算起点一样

#### Scenario: 找的时候不建起点

- **WHEN** 在新建的生成器上找一个周围 20 圈都没有的结构
- **THEN** 找不到；生成器的 `structure_regions` 缓存里仍然一片都没有

#### Scenario: 和原版找到的一样

- **WHEN** 种子 12345，从 8 个位置找村庄、远古城市、沉船、埋藏的宝藏
- **THEN** 找到的结构和坐标与原版 26.3 `ChunkGenerator.findNearestMapStructure` 导出的逐个相同

### Requirement: 沉船

`minecraft:shipwreck` SHALL 照 26.3 `ShipwreckStructure`、`ShipwreckPieces`：起点在区块中间那一列的海底（`is_beached` 的在地表）查群系；转向和模板照原版的随机数从 20 种（搁浅的 11 种）里抽；y 是船底占的那一块海底高度的平均，搁浅的是最低处减半个船高再减 0 到 2；不写模板里的空气，照原版灌水和按邻居更新形状。高度 SHALL 取没有结构和地物的地形，减的那个数用起点区块的随机数，所以结果和生成的先后无关。`map_chest`、`treasure_chest`、`supply_chest` 标记下面的箱子 SHALL 分别用 `chests/shipwreck_map`、`shipwreck_treasure`、`shipwreck_supply`，种子照原版取。

#### Scenario: 方块和原版一样

- **WHEN** 种子 12345，取海里和搁浅的沉船各不少于 3 条，生成它们盖到的列
- **THEN** 船的包围盒里每一格和原版 26.3 先生成起点区块时导出的相同

#### Scenario: 箱子和原版一样

- **WHEN** 上面那些船
- **THEN** 每个箱子的位置、战利品表、`LootTableSeed` 和原版导出的相同

#### Scenario: 和先后无关

- **WHEN** 一条跨两个以上区块的船，一次从起点区块开始生成，一次倒过来、多线程生成
- **THEN** 两次逐格相同，箱子的数据也相同

### Requirement: 埋藏的宝藏

`minecraft:buried_treasure` SHALL 照 26.3 `BuriedTreasurePieces`：在区块的 (9, 9) 从海底往下找第一个下面是砂岩、石头、安山岩、花岗岩或闪长岩的格子放箱子；六面的空气和液体填上：不在上面、而且它下面也是空气或液体的填底下那种方块，别的填这一格原来的方块（原来是空气或液体就填沙子）。箱子朝向照 `StructurePiece.reorient`，战利品表是 `chests/buried_treasure`，种子照原版取。找到世界底都没有的不放。

#### Scenario: 和原版一样

- **WHEN** 种子 12345，取不少于 6 处宝藏，生成那一列
- **THEN** 箱子的位置、朝向、`LootTableSeed` 和箱子周围一圈 3×3×3 的方块与原版 26.3 导出的相同

#### Scenario: 旁边是水

- **WHEN** 要放箱子的那一格原来是水，北面是水、北面的下面是石头，东面和东面的下面都是水，下面是石头
- **THEN** 北面变成沙子，东面变成石头，上面的水变成沙子

### Requirement: 放写死的结构

`/place structure` 对沉船和埋藏的宝藏 SHALL 照原版 `PlaceCommand` 放：不查群系，方块和箱子照上面两条，地形取生成出来的。

#### Scenario: 放一条沉船

- **WHEN** 执行 `/place structure minecraft:shipwreck` 和 `/place structure minecraft:buried_treasure`，要盖到的列都已加载
- **THEN** 都成功；世界里有船的木板和带战利品表的箱子，宝藏那个区块的 (9, 9) 那一列有箱子
