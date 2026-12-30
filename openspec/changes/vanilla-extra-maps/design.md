# 设计

## Context

照的 26.3 源码：`world/level/storage/loot/functions/ExplorationMapFunction.java`、`world/item/MapItem.java`（`applyNewSavedData`、`renderBiomePreviewMap`）、`world/level/saveddata/maps/MapItemSavedData.java`（`tickCarriedBy`、`addDecoration`、`calculateDecorationLocationAndType`、`decorationTypeForPlayerOutsideMap`）、`MapDecorationTypes.java`、`world/item/component/MapDecorations.java`、`world/level/chunk/ChunkGenerator.java`（`findNearestMapStructure`、`tryAddReference`）、`world/level/levelgen/structure/StructureStart.java`、`world/inventory/CartographyTableMenu.java`。

已经有的：`Vanilla::locate_structure`（`/locate` 用，等于 `createReference = false` 的那条路），`ChunkGenerator::biome`（`Level.getBiome`），`StructureData::structure_tag`，`sim::map::Map`，战利品函数 `filtered`、`discard`。物品 `filled_map` 的 `tag` 是地图编号，很多地方按名字认它。

## Goals / Non-Goals

目标：宝箱、`/loot`、`/item modify`、以后制图师的交易共用同一个函数。不做的见 proposal。

## Decisions

### D1 哪些物品是地图

原版 16 种都是 `MapItem`。物品属性加一项 `ItemProps::map()`（和望远镜的 `spyglass()` 一样写在属性里），按名字认 `filled_map` 的地方（画、发包、拿在手里、展示框、提示框、制图台的地图格）改成问 `sim::map::is_map`。只认 `filled_map` 的照旧：工作台的放大（`rules.rs`）、制图台的加纸放大（物品标签 `extendable_maps`）。工作台的复制认全部 17 种（`map_cloning.json` 用 `#clonable_maps`），不看有没有编号。拿在手里时有编号的才展开，没有的画成普通物品（`FirstPersonHandsAndItemsRenderer` 看的是 `MAP_ID`）；这两条以前 `filled_map` 也不对，一起改。

物品由 `vanilla_extra` 登记，不进底层；没装时 `is_map` 只有 `filled_map`，和现在一样。

不选用 `filled_map` 加不同的名字：26.3 是单独的物品，战利品表、交易、`/give` 都按它们的 id 写。

### D2 目标标记记在物品上

照原版放在组件 `minecraft:map_decorations`（键 `+` → 种类、x、z、转角 180），不放进 `Map`。服务端算标记时，除了旗帜、展示框、玩家，再加上带着这张图的人手里那叠、展示框里那叠的组件。同一个键只画一次。原版把见过的标记留在内存里的图上，物品不在了也还画到重开世界；这里每次现算，只在两叠同编号、组件不同的地图（只有命令造得出）上看得出差别，记进 `debt.md`。

### D3 不限距离

`Map` 加 `unlimited`（`unlimitedTracking`）：为真时标记在图外也画在边上，320 以外的玩家是 `player_off_limits`。放大、锁住的抄本带着它。存档 `MapData` 加一项，假的不写，旧存档读进来是假。

### D4 找过的结构

`Level` 记一份「结构 id + 起点区块」的集合（原版 `StructureStart.references`，最多 1）。函数在 `skip_existing_chunks` 为真时：先把战利品所在的那座（`destination` 里的、包围盒包住这一点的）记上，再找没记过的最近一座，找到的也记上。记上的随存档；旧存档是空的。

原版找的时候碰到一座就记一座（`tryAddReference`），所以要找的结构分在几个结构集里、同一圈各找到一座时，没选中的也记上了；同心环的也一样。原版自己的数据里一张地图只找一个结构集，数据包才看得出来。照原版做。

`ChunkGenerator` 加 `locate_unclaimed_structure`（带「认下这一座」的函数，认不下的跳过），`/locate` 用的 `locate_structure` 变成「都认得下」的那一种；所在的那座由新加的 `structure_at` 找。集合放在 `Level` 里而不是生成器里：生成器的结果只由种子决定，多个线程共用。

一个维度一份。多个世界那条线（`level-identity`）在改 `Level`，合的时候照它放每个维度数据的地方放。

### D5 水陆轮廓

`renderBiomePreviewMap`：128×128 个点，在海平面取 `ChunkGenerator::biome`，按标签 `water_on_map_outlines`（从官方 jar 或数据包读）分水陆，再按周围 8 格的水数定颜色。`Mth.sin` 用正弦表，不用标准库的 `sin`。没有群系的世界（按气候带的、超平坦）没有结构，走不到这里。

### D6 花的时间

`search_radius` 是圈数，一圈是一个间距（村庄 34 区块）；找不到时宝箱要走完 101×101、交易要走完 201×201 个格子。原版也在主线程上找，会卡。水陆轮廓也要花时间：默认比例盖 32×32 个区块，`ChunkGenerator::biome` 每个没缓存的区块要把整个区块的群系算出来，而轮廓一个区块只取 16 个点，所以没生成过的区块只算用到的点，结果要和 `biome` 一样。

先照原版做，量「标签里的结构没启用」「附近就有」「一圈都没有」三种找法和轮廓；超过一刻（50 ms）的把数字写进 `debt.md` 并在留言板报「要定」，不自己改成分几刻算。

## Risks / Trade-offs

- 按名字认地图的地方有十几处，漏一处就是某个地方不画。写测试时每一处各有一条用 `plains_village_map` 的。
- 和 `item-data-accessors`、`level-identity` 两条线碰同样的文件；动手前看留言板，后合的照 main 的改。
