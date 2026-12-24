# structure-jigsaw Specification

## Purpose

从官方 jar 和数据包读模板池、结构、结构集，照 26.3 的 `JigsawPlacement` 拼出村庄、试炼密室这类拼图式结构，算出每片放哪些方块、结构放在哪些区块、怎么改周围地形的密度。结果和原版逐项一致，和线程数、先后次序无关。只有算法，还没接进世界生成。

## Requirements

### Requirement: 读结构数据

引擎 SHALL 从若干个数据包（zip、jar 或目录）读 `data/<命名空间>/worldgen/` 下的 `template_pool`、`processor_list`、`structure`、`structure_set` 和 `tags/block`、`tags/worldgen/biome`。同名文件后面的包盖掉前面的；标签照原版合并，写了 `replace` 的清掉前面的。读不了的文件 SHALL 写一条含文件路径的警告后跳过，别的文件照常。

#### Scenario: 官方 jar 和 Katter's 全部读得出来

- **WHEN** 依次加载官方 jar 和 Katter's Structures
- **THEN** 没有警告；拼图式结构有 69 个（28 加 41），模板池、处理器列表、结构集的个数和原版注册表导出的一致

#### Scenario: 后面的包盖掉前面的

- **WHEN** 两个测试包都有模板池 `t:a`，前一个只含模板 `t:one`，后一个只含 `t:two`
- **THEN** 加载后 `t:a` 里只有 `t:two`

#### Scenario: 引用不到的模板池

- **WHEN** 一个结构的 `start_pool` 是不存在的 `t:missing`
- **THEN** 有一条警告同时含 `t:missing` 和这个结构文件的路径，这个结构不登记，别的照常

### Requirement: 拼接

引擎 SHALL 照 26.3 `JigsawStructure` 和 `JigsawPlacement.addPieces` 由种子和区块坐标算出一个结构的片：每片的模板、位置、旋转、包围盒、地面高差、接口，次序也一致。地面高度、群系、世界的上下界由调用方提供。

#### Scenario: 废弃营地和村庄逐片一致

- **WHEN** 在平地（地面 y = −60）和起伏的测试地形上，对 18 个废弃营地和平原村庄各取 4 个种子加区块
- **THEN** 每一片的元素、位置、旋转、包围盒、地面高差、接口和原版导出的逐项相同

#### Scenario: 全部拼图式结构

- **WHEN** 对官方的 28 个和 Katter's 的 41 个拼图式结构，在同样两种地形上各取 8 个种子加区块
- **THEN** 片数和片清单的哈希和原版导出的一致

#### Scenario: 测试包的各种情形

- **WHEN** 测试数据包里分别有：到了深度上限走后备池、放不下时换下一个候选、放置优先级、选择优先级、`list` 和 `feature` 元素、三种别名、`start_jigsaw_name`、`use_expansion_hack`、`dimension_padding`、横竖不同的最大距离、贴地投影
- **THEN** 每一种的片清单和原版导出的一致

#### Scenario: 起点出不来

- **WHEN** 起始池抽到空元素；`start_jigsaw_name` 指的接口不存在；中心片超出 `dimension_padding`
- **THEN** 三种都没有结构，不崩溃

#### Scenario: 群系不符

- **WHEN** 起点位置的群系不在结构的 `biomes` 里
- **THEN** 没有结构

### Requirement: 片的方块

引擎 SHALL 给出一片在某个范围里要放的方块：照 `SinglePoolElement.getSettings` 的处理器次序处理，再旋转状态，只留范围以内的；`legacy_single` 不放空气。`feature` 元素给出地物的 id 和位置，不放方块。范围怎么切 SHALL 不影响合起来的结果（带 `capped` 的也一样）。

#### Scenario: 和原版放下的一致

- **WHEN** 对逐片核对的那些废弃营地和村庄，取每一片的方块
- **THEN** 每片的方块清单的哈希和原版 `processBlockInfos` 加旋转导出的一致

#### Scenario: 按区块切开再合起来

- **WHEN** 同一片分别按整片、按它碰到的每个区块取方块，投影是硬性的
- **THEN** 各区块的并集和整片取的相同

### Requirement: 选址

引擎 SHALL 照 26.3 `StructurePlacement` 判断一个区块是不是某个结构集的起点（`random_spread`、`concentric_rings`、`dimension_origin`，含频率的四种算法和排斥区），并照 `ChunkGenerator.createStructures` 按权重从结构集里挑出一个能生成的。

#### Scenario: 随机散布

- **WHEN** 对官方的 20 个 `random_spread` 结构集，3 个种子，区块坐标 −100～99
- **THEN** 起点区块的个数和哈希和原版导出的一致

#### Scenario: 同心环

- **WHEN** 要塞的结构集，3 个种子，群系分别是全平原和棋盘格
- **THEN** 128 个位置和原版导出的逐个相同

#### Scenario: 超出 int 的 salt

- **WHEN** 结构集的 `salt` 是 289841984189
- **THEN** 当作 2079175357 用（原版读 json 时只留低 32 位），起点和原版导出的一致

#### Scenario: 按权重挑结构

- **WHEN** 结构集里三个结构权重 1、2、3，其中一个群系永远不符，在 200 个起点区块上挑
- **THEN** 每个区块挑中的结构和原版导出的一致，不符的那个从不出现

### Requirement: 改地形的密度

引擎 SHALL 照 26.3 `Beardifier` 由一批片算出任意方块位置的密度贡献，四种方式（`bury`、`beard_thin`、`beard_box`、`encapsulate`）和接口的贡献都算。只提供函数，不接到地形上。

#### Scenario: 四种方式

- **WHEN** 对每种方式各一个包围盒加两个接口，采样包围盒外扩 14 格范围里的点
- **THEN** 每个点的 `f32` 和原版导出的逐位相同

#### Scenario: 真实结构

- **WHEN** 对一个平原村庄和一个试炼密室，取中心附近 9 个区块各自的密度
- **THEN** 每个区块采样值的哈希和原版导出的一致

### Requirement: 确定性

同一个种子、同一批数据，片的清单和方块 SHALL 和线程数、调用次序无关。

#### Scenario: 线程数和次序

- **WHEN** 同一批 200 个结构起点，分别用 1、2、8 个线程、正序和倒序算
- **THEN** 每个起点的片清单和方块哈希都相同
