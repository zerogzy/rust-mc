## Context

`/locate structure` 和 `/place structure|jigsaw|template` 已经走通了"命令 → `Host::terrain()` → `ChunkGenerator` 的方法"这条路（terrain-structures design.md D8）。这次照同一条路补其余的。群系现在完全由种子算出来，没有地方记"这里被改过"。

## Goals / Non-Goals

**Goals**：五条命令的语法、权限（2 级）、语言键、返回值照原版 26.3；改过的群系存得住，玩家看得见。

**Non-Goals**：内联写法的地物（`/place feature {…}`）；没加载的区块里的兴趣点；改过的群系影响以后的世界生成；联机同步。都记 `debt.md`。

## Decisions

### D1 改过的群系放在生成器里，生成时不看它

`NoiseBasedChunkGenerator` 加 `edited: RwLock<HashMap<(i32, i32), Arc<ChunkBiomes>>>`，一个区块一份完整的群系（改过才有）。

- **查当前群系**的（`biome`、`climate`、`biomes`、`surface_biomes`）先看 `edited`，没有再照旧算。`biome` 本来就从一个区块的 `ChunkBiomes` 里取，换一份就行；放大到方块的抖动照旧。
- **生成**用的（`decor.rs`、`far.rs`、`structures.rs`、`zone`）照旧走 `chunk_biomes`、`noise.surface_biomes`，不看 `edited`。原版改群系只动已经生成的区块，邻居以后生成时会读到改过的群系；这里不读，保证同一列每次算出来都一样。偏差记 `debt.md`。
- `edited` 是空的时候不加锁以外的开销：先看一个 `AtomicBool`。

放在生成器而不是 `ChunkStore` 里：群系的查询全在 `Terrain` 上，颜色图在后台线程里拿着 `Arc<Terrain>` 算，放在 `ChunkStore` 里要改全部调用方。

### D2 地表的群系

`climate`、`biomes`、`surface_biomes` 问的是"地表"的群系。改过的区块里取法：照旧算出没改过的地表群系，再取改过的那份在地表高度的四分之一格。地表高度用生成器已有的地面高度。只对落在 `edited` 里的点多算。

### D3 存档

世界目录多一个 `biomes.json`：`{"version": 1, "palette": [群系名…], "chunks": {"x,z": [[次数, 第几个]…]}}`，按 `ChunkBiomes` 的下标次序做游程。`Generated` 的办法照搬：有变化才写，写不成下次再写，坏了写警告、当作没有。不认识的群系名（换了数据）那一格还原成算出来的。

`Terrain` 建好以后再放进去（`load_biomes`），不给 `GeneratorContext` 加字段（会波及二十来个文件）。

### D4 改完以后谁要刷新

- `ChunkStore` 每列缓存的气候：改到的列清掉。
- 客户端的颜色图：`Terrain` 有一个改动序号，`ClimateTint` 看到变了就重算。原版世界的颜色图一点 32 格，改很小的一片颜色不准；记 `debt.md`。
- 小地图：改到的列放进 `touched`。

### D5 `/fillbiome`

照 `FillBiomeCommand`：两个角先对齐到 4 格；体积按对齐后的方块数算，超过 `maxBlockModifications`（现在是常量 32768，命令甲做 `gamerule` 时改成读规则）报 `commands.fillbiome.toobig`；涉及的区块有一个没加载报 `argument.pos.unloaded`；数的是真的变了的四分之一格；一格没变报 `commands.fillbiome.no_changes`。范围判断照原版用四分之一格的最小角在不在范围里。

没有群系的世界（超平坦、真实地球）：报群系不存在。

### D6 `/locate biome`

照 `findClosestBiome3d`：先筛出生成器可能给出的群系里符合的，一个都没有就直接是"找不到"。竖直取样 `outFromOrigin(y, min+1, max+1, 64)`，水平 `spiralAround(200, 东, 南)`，每个点单独查噪声群系（不放大、不看 `edited`，原版问的是 `BiomeSource`）。距离含 y。

找不到时要查 401×401 列、每列 6～7 层，约一百万个点。按螺旋的先后切成块并行算，取次序最前的命中，结果和一个一个查相同。

### D7 `/locate poi`

兴趣点就是特定的方块状态（床只算床头）。不建索引，当场扫：半径 256 格里已加载的区块，先看区段调色板里有没有，有再逐格看。取三维距离最近的；一样近的，原版取流里先到的，这里照区块、区段、下标的次序取第一个。引擎没有的方块自然找不到。种类和标签的名单照 `PoiTypes` 和 jar 里的三个标签写死在代码里，标签由测试和 jar 核对。

命令要读整列：`Host::column(cx, cz)`，默认 `None`。

### D8 `/place feature`

`levelgen` 的地物通过 `WorldGenLevel` 读写世界，装饰时用的实现是 `Region`（3×3 个区块）。命令也用它：从真实世界取这 3×3 个区块的方块（引擎方块按名字和属性对到地物的方块状态；对不上的，比如模组方块，当成基岩，地物不会顶掉它），放完把和原来不一样的格子写回世界。群系用现在的（认 `edited`）。随机数原版用 `level.getRandom()`，不可重现，这里用 `Level` 的随机源取种子。

先查周围 3×3 区块都加载着（`argument.pos.unloaded`）。放不成报 `commands.place.feature.failed`，已经写了的也照写回去（原版失败时写过的不会退回）。引擎没有的方块不放。写回时不通知邻居，和 `/place structure` 一样。光照当成 15（原版读真实的光，只有蘑菇这类看它），记 `debt.md`。

### D9 模板的镜像

`structure` 的旋转是按属性名算的，每个方块用原版导出的哈希核对（`blocks.txt` 最后一栏）。镜像照同样的办法：按属性名算，`Dump.java` 多导出两种镜像的哈希，测试逐个方块核对。位置和生物的坐标照 `StructureTemplate.transform`：先镜像、再旋转，轴心在 `pos`；`PlaceCommand` 不做位置修正，所以镜像后的模板长在 `pos` 的另一边。范围里写了 `place template` 要做全，所以 terrain-structures 留给用户定的"镜像做不做"在这里做掉。

## Risks / Trade-offs

- [找不到群系时太慢] → 并行；量一次，写进 `bench.md`。
- [`edited` 的锁拖慢查群系] → 没改过时只读一个原子量；跑一次改前改后对照。
- [别的命令会话同时改 `cmd/mod.rs`] → 只删自己的行，实现放新文件。
