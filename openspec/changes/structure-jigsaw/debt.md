# structure-jigsaw 欠下的事

`crates/structure` 只有算法，没有接进游戏。接进原版地形时先看这一份。

## 不支持的（design.md 的 Non-Goals）

1. 接进世界生成、存档、`/locate`、战利品、结构里的生物、写死在代码里的 16 种结构（要塞、海底神殿等；结构集里留着它们的 id，按权重挑到它们时返回没有）。
2. 含水蔓延（`placeInWorld` 里 `toFill` 那一段）、边缘形状更新、`feature` 元素真的放地物：要能写世界。现在 `PiecePart::Template` 只给一个"要不要含水"的标记，`PiecePart::Feature` 只给 id 和位置。
3. 数据修复只做 1.16 正式版（`DataVersion` 2566）以后的方块改名，和 4885 去掉床的方块实体数据；别的方块实体、实体数据不升级。更老的模板照读，写一条警告。
4. 包里的 `filter`、`overlays`、`neoforge:conditions` 不处理。
5. 模板的 SNBT 文本格式（原版只在开发测试时读）。

## 接进去时调用方要做的

- `create_structure` 之前先查这个集里的结构有没有哪个已经在这个区块生成过，有就跳过整个集（`ChunkGenerator.createStructures` 的 `existingStart`）。别的结构集也可能放同一个结构，导出对照数据时就碰上过。
- 原版先按群系去掉不可能生成的结构集（`possibleStructureSets`），再逐个判断。这里没有这一步：结果一样，只是多算；同心环对没有合适群系的世界也会照算一遍。
- `parts` 只对和片的 `bounding_box` 相交的区块调用。`list` 元素里的地物每个相交的区块都会给一次，原版就是这样。
- `list` 里的地物放不下时，原版不再放它后面的元素。这里不知道地物放没放成，`parts` 把后面的也给出来，调用方要自己停。
- 实体的 `Pos`、`UUID`、`block_pos` 和朝向由放置的一方改（`StructureTemplate.placeEntities`），这里只给转好的位置。
- 箱子的 `LootTableSeed` 由放置的一方写。
- 模板第一次用到才读，平均一个 2.7 ms（`bench.md`）：放在后台线程，或者进世界前先读好。

## 和别的代码重复的

- 随机数（`LegacyRandomSource`、`WorldgenRandom`、`Util.shuffle`）`change/levelgen-noise` 也有一份。接进地形时合成一份。
- 方块表是调用方给的：引擎的方块表去掉了一部分原版方块，对不上原版的模板。接进游戏时要有一张"原版状态 → 引擎方块"的表，去掉的方块怎么代替要用户定。

## 和原版有意不同的

- 一个文件坏了，原版整个世界打不开；这里写警告、跳过它和引用它的（design.md D7）。标签里少一个必需的条目时，原版去掉整个标签，这里只去掉那一条。
- 没有数据的拼图方块原版会崩，这里当它不是接口。
- 模板的坐标、尺寸超过 1048576，或者全部调色板加起来超过 16777216 个方块时当坏文件；解压后超过 64 MB 的也是。
