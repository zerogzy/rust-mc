# Design

## Context

- 原版 26.3 的拼图和模板在 `net/minecraft/world/level/levelgen/structure`（`pools`、`templatesystem`、`placement`、`structures/JigsawStructure`）、`levelgen/Beardifier`、`chunk/ChunkGeneratorStructureState`、`chunk/ChunkGenerator.createStructures`。
- 引擎的方块表（`crates/world`）去掉了一部分原版方块，拼图方块、结构方块都没有，所以这个 crate 不能直接用它，否则和原版对不上。
- 官方 jar：1511 个模板（`DataVersion` 5023，20 个有多个调色板）、245 个模板池、40 个处理器列表、52 个结构。Katter's Structures v2.9：1380 个模板（`DataVersion` 3465～4325，全是 `Name` / `Properties`）、12 个处理器列表、41 个结构。
- 同时在做的 `levelgen-noise` 也写随机数。两边不互相依赖，等接进游戏时再合成一份。

## Goals / Non-Goals

**Goals**：见 proposal.md 和 specs。

**Non-Goals**（逐条进 `debt.md`）：

1. 接进世界生成、存档、`/locate`、战利品、结构里的生物、写死在代码里的 16 种结构（读到时跳过，不警告）。
2. 含水蔓延（`placeInWorld` 里 `toFill` 那一段）、边缘形状更新、`feature` 元素真的放地物：要能写世界，接进游戏时做。
3. 数据修复只做 1.16 正式版（`DataVersion` 2566）以后的方块改名，见 D4；更老的模板照读，写一条警告。方块实体、实体数据不升级。
4. 包里的 `filter`、`overlays`、`neoforge:conditions` 不处理。
5. 模板的 SNBT 文本格式（原版只在开发测试时读）。

## Decisions

### D1 模块

命名照原版类名，文件按包分：

| 文件 | 对照的原版类 |
|---|---|
| `random.rs` | `LegacyRandomSource`、`BitRandomSource`、`WorldgenRandom`、`Mth.getSeed`、`Util.shuffle`、`MarsagliaPolarGaussian` |
| `nbt.rs` | `NbtIo`、`CompoundTag` |
| `geom.rs` | `BlockPos`、`Direction`、`Rotation`、`FrontAndTop`、`BoundingBox`、`StructureTemplate.transform` |
| `block.rs` | `StateDefinition`、`NbtUtils.readBlockState`、`BlockStateParser`、`BlockState.CODEC`、`rotate` |
| `pack.rs` | `ResourceManager`、`TagLoader` |
| `provider.rs` | `IntProviders`、`HeightProvider`、`VerticalAnchor`、`WeightedList` |
| `template.rs` | `StructureTemplate`、`StructurePlaceSettings`、`LegacyBlockRenameFix` |
| `processor.rs` | `StructureProcessorTypes` 登记的 11 种、`RuleTest`、`PosRuleTest`、`RuleBlockEntityModifier` |
| `pool.rs` | `StructureTemplatePool`、`StructurePoolElement` 各子类、`PoolAliasBinding` 各子类 |
| `jigsaw.rs` | `JigsawPlacement`、`JigsawJunction`、`SequencedPriorityIterator`、`JigsawBlock.canAttach` |
| `structure.rs` | `JigsawStructure`、`Structure.GenerationContext`、`StructureStart`、`PoolElementStructurePiece` |
| `placement.rs` | `StructurePlacement` 各子类、`ChunkGeneratorStructureState`、`ChunkGenerator.createStructures` |
| `beardifier.rs` | `Beardifier` |

### D2 方块表由调用方给

`BlockTable`：每个方块的 id、属性和各自的取值（次序照原版，编号方式也照原版：第一个属性变得最慢）、默认状态，每个状态两个标记：碰撞是不是整格且不是动态形状（`addToLists` 用）、外形是不是整格（`lava_submerged_block` 用）。`BlockState` 是 `u32` 编号。接进游戏时由引擎的方块表建一份，再建一张到引擎状态的对照；引擎没有的方块自然就是空气。

测试用的完整方块表从原版导出，进仓库（`crates/structure/tests/data/blocks.txt`，和已有的 `crates/world/data/blocks.bin` 一样是事实数据）。

旋转不导出表，按属性名通用地算：`facing`、`orientation`、`axis`、`rotation`、四个方向的连接属性、铁轨的 `shape`。原版有不按这个来的方块（例如没重写 `rotate` 的），由导出的每方块哈希查出来，列在 `block.rs` 的例外表里。

### D3 地形和群系是输入

`trait Terrain`：`first_free_height(x, z, Heightmap)`、`min_y()`、`height()`、`sea_level()`、`biome(quart_x, quart_y, quart_z) -> &str`、`possible_biomes()`，`find_biome_horizontal` 有照 `BiomeSource` 写的默认实现。`trait WorldView`：处理器要读的 `block(pos)`、`height(x, z, Heightmap)`、`seed()`。都要求 `Sync`，crate 里没有别的全局状态。

### D4 老数据包

原版读模板时先跑一遍数据修复。这里只做方块改名和改属性，按 `DataVersion` 判断，对照 `DataFixers.java` 里 2566 以后的正式版之间的改动：2679 带水的炼药锅、2680 `grass_path`、3692 `grass`、4294 `creaking_heart` 的 `active`、4541 `chain`。拼图方块的 `final_state` 字符串照 `LegacyBlockRenameFix` 只改 id。4885 以前的床去掉方块实体数据（`RemoveBlockEntityTagFix`）：床后来不是方块实体了，带不带数据决定它在方块清单里排在哪一段，不去掉的话 Katter's 有 151 个模板的次序和原版不同。之间的快照版改名（2690～2717）不做。核对：Katter's 全部模板读出来的方块和原版跑过数据修复的一致；它的方块实体数据不升级，哈希里只算有没有数据，拼图接口的字段另外逐个比。

### D5 空闲空间

原版用 `VoxelShape` 记空闲空间，每放一片切一刀，形状越切越碎。这里记成"外框加已占的盒子"：目标盒内缩 0.25 以后超出外框、或和任何一个已占的盒子有交叠，就是放不下。两种写法判断的是同一件事，原因：空闲空间一直是外框减去若干整数坐标的盒子，`ONLY_SECOND` 非空等价于目标盒有一部分不在里面。坐标都是整数，内缩 0.25 就等于"挨着不算碰"，直接用整数盒子比，不碰浮点。外框上下界反过来时（`dimension_padding` 比世界还高）原版得到空形状，什么都放不下，照做。

### D6 读一次、旋转算一次

模板第一次用到才读（`OnceLock`），读完不变；四种旋转的拼图接口各缓存一份。模板池的元素持有模板的编号，拼接时不查哈希表。处理一片时按包围盒过滤：处理器列表里没有 `capped` 的先按范围筛掉再处理（原版 `processOnlyInCurrentChunk`），有 `capped` 的整片处理再筛。

原版 `placeInWorld` 会改 `blockInfo.nbt`（`LootTableSeed`），我们不写世界，不做。

### D7 坏数据

原版加载注册表时一个文件坏了，整个世界打不开。这里和引擎别处读模组数据一样：写一条警告、跳过这个文件，引用它的也跳过。这是有意的偏差，原因是数据包是玩家自己放的，一个坏文件不该让存档进不去。整数照 Gson 和 `Codec.INT` 读：超出 `int` 的只留低 32 位，Katter's 的 `salt` 就是这样。

模板缺失照原版当 0 大小的空模板（`getOrCreate`）。

### D8 浮点

`Beardifier` 的核表、同心环用到 `pow`、`cos`、`sin`。标准库的结果随平台变，用 `libm` 包（纯 Rust，`Cargo.lock` 里已经有）。核表截成 `f32`，和 Java 的逐位相同由导出数据核对。其余是加减乘除和开方，本来就确定。

### D9 对照数据怎么导出

`tools/结构导出/`：`Dump.java` 用本机官方 jar 里的代码跑，JDK 用 `JAVA25` 环境变量或参数给的目录，不写死。用 `WorldLoader` 照 `GameTestServer` 的办法加载官方数据、测试包、Katter's，然后：

- `GenerationContext` 直接构造，`ChunkGenerator` 用 `FlatLevelSource` 的子类，只重写 `getBaseHeight`。平地是默认超平坦（地面 −60）；起伏的测试地形是整数公式 `64 + floorMod(x*7 + z*13, 11) + floorDiv(floorMod(x, 64), 8)`，Rust 那边写同一个公式。群系判断默认恒真，群系另有场景。
- 处理器要读的世界用 `java.lang.reflect.Proxy` 实现 `WorldGenLevel`，方块由位置的公式给：地面以下在石头、泥土、草方块、基岩、水、岩浆里轮，以上是空气和水。`getLevel().getSeed()` 用不跑构造函数的 `ServerLevel` 子类。
- 测试包 `crates/structure/tests/data/pack/` 由 `tools/结构导出/make_pack.py` 生成（自己写的小模板，不含原版内容），进仓库，CI 上也能跑它的对照。
- 输出文本文件到 `crates/structure/tests/data/`。逐项核对的写明细，全量的写条数加哈希（FNV-1a 64，对规定格式的文本行算），明细只在本机导出目录留着查错。

官方 jar 和数据包 jar 只当数据读，里面的函数文件不跑。

### D10 测试放哪

| 文件 | 内容 | 在哪跑 |
|---|---|---|
| `tests/scenario_structure_templates.rs` | 读模板、旋转、每种处理器（测试包） | CI |
| `tests/scenario_structure_jigsaw.rs` | 测试包的拼接、选址公式、密度、线程 | CI |
| `tests/jar_structure_templates.rs` | 官方 jar 和 Katter's 的模板、处理器列表 | 本机清单 |
| `tests/jar_structure_jigsaw.rs` | 官方 jar 和 Katter's 的结构、选址、真实结构的密度 | 本机清单 |

官方 jar 用 `assets::find_jar` 找（dev-dependency，不进正式依赖）。Katter's 依次找环境变量 `RMC_DATAPACK_DIR`、本 worktree 的 `run/datapacks/`、worktree 旁边的 `jars/`、主工作区旁边的 `rust-mc-wt/jars/`；不放 `run/mods/`，游戏会把那里的 jar 当模组扫。核对文件的 SHA-256 太麻烦，用文件大小加模板个数断言是同一份。找不到就失败。

### D11 基准

`examples/bench_structure.rs`（用得到 dev-dependency 里的 `assets` 和测试公用件），需要官方 jar 和 Katter's，不进 `cargo test`。只在收尾前跑一次（2026-12-25 02:10 起的规矩）。项目：读全部模板、加载全部数据、拼一个平原村庄 / 试炼密室 / 远古城市 / 堡垒遗迹、取它们的全部方块、一个区块的选址判断、一个区块的密度。每项单线程，几轮取中位数，总共不超过一分钟。对照是现有地形平地一列 63.9 µs（`2026-12-25-mod-worldgen/bench.md`）。

## Risks / Trade-offs

- 随机数的取数次序错一次，后面全错 → 从第一组起就和原版导出对照，出错时用本机的明细找到第一处不同。
- 导出程序用了反射和 `Proxy`，可能和真实世界里的结果有差别 → 输入（高度、方块、种子）全是我们给的公式，原版的算法代码本身没有改。
- 方块表 `blocks.txt` 跟着原版版本走 → 导出脚本一条命令重做。
