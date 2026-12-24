# Design

## Context

- 引擎的地形按列生成：`Planet::column` 只写自己这一列，旁边列的矿脉、树伸进来的部分由每一列各自重算一遍，所以结果和生成的先后、线程无关。原版是一个区块往周围 3×3 写。
- 全是石头的地底区段全世界共用一份（`buried`），挖到附近才放矿（`Terrain::unearth`）。一个区段先生成后放矿、和生成时就放矿，结果必须一样。
- 世界高 2048，地面高度跟真实海拔走。引擎自带的矿按"离地面多深"折算原版的 y：原版 63～−64 对应地面往下 127 格，地面不够高就压缩，再深的和最深处一样（`ore.rs` 文件头）。
- 没有群系，用五个气候带（`mod-entities` design.md D11）。
- 存档只记玩家改过的方块，没改过的区块每次进游戏按种子重新生成。所以"旧区块不动"不是天然成立的，要另外记哪些区块生成过。

- 用户 2026-12-24 晚定了冲刺之后的方向：底层恢复原版 26.3 的地形，真实地球地形移出去做成模组，数据包也要支持。所以这里分两类：
  - **长期要用的**，格式和语义照 26.3 做准：地物类型的登记、`worldgen/feature/` 和 `placed_feature/` 的读取、`minecraft:ore`、放置修饰器、NeoForge 自带的群系修改器（D1、D7 的先加后删）。
  - **临时的近似**，只为了在现在的地形上能跑，恢复原版地形时去掉，不多花工夫：群系和群系标签对到五个气候带（D7）、原版高度换到现在的地面深度和更深处的重复（D3）、`remove_features` 对到 `ore.rs` 的行。
  临时的都在 `Band`、`Depth`、`ore::scatter` 的深层循环、`ore::rows_of` 这几处，不进接口。

## Goals / Non-Goals

**Goals**：见 proposal.md。

**Non-Goals**（逐条进 `debt.md`）：

1. `minecraft:ore` 以外的原版地物类型（树、花草、湖等）；`rarity_filter` 等五种以外的放置修饰器。
2. 引用原版自己的地物、放置文件（`minecraft:ore_iron` 这类 id）：引擎启动时只读模组 jar，当作找不到，写警告。
3. `neoforge:add_carvers`、`remove_carvers`、`add_spawn_costs`、`remove_spawn_costs`：写警告跳过。
4. `HolderSet` 的 `neoforge:any`、`or`、`and`、`not` 对象写法、写在修改器里的内联放置：写警告跳过那个文件。
5. json 里的 `neoforge:conditions` 不求值。
6. 远景（LOD）、地图的远处不画模组地物；走近到完整方块的范围就有。
7. 自定义地物读到的是没有矿、没有植被的地形（见 D5），放出来的方块没有方块实体。
8. 高山表层的矿：引擎自带的矿在高山另有一份（`Hill`），模组的矿没有。
9. 群系带的标签和 `mod-entities` 一样是近似的，只多认 `minecraft:is_overworld`。
10. `add_spawns` 加引擎原有的生物时，一群几只用引擎自己的数值。
11. 模组更新后改了同一个地物的 json：旧区块里没挖过的部分按新的 json 生成（存档只记地物的名字）。
12. 超平坦世界没有地物（原版默认的超平坦也没有）。
13. 不做结构、自定义群系、改地形形状。

## Decisions

### D1 注册和数据的对应

26.3 的 `Feature` 自己就带着配置（没有 `ConfiguredFeature` 了），类型登记的是 `MapCodec<? extends Feature>`。

| 接口 | 照的原件 |
|---|---|
| `Registrar::feature_type(路径, FeatureCodec)` | `DeferredRegister.create(Registries.FEATURE_TYPE, …)` |
| `trait Feature { fn place(&self, level, random, origin) -> bool }` | `Feature.place`（没有 `ChunkGenerator` 参数） |
| `FeatureCodec = fn(&Value, &FeatureLookup) -> Result<Box<dyn Feature>, String>` | `Feature.codec()` |
| `WorldGenLevel::{block, set_block, height}` | `WorldGenLevel.getBlockState`、`setBlock`、`getHeight` |
| `RandomSource::{next_int, next_float, next_double, next_bool}` | `RandomSource` |

对照的源文件：`levelgen/feature/{Feature,AbstractOreFeature,OreFeature,BlockReplacement}.java`、`levelgen/placement/{PlacedFeature,FeaturePlacer,CountPlacement,HeightRangePlacement,InSquarePlacement,RarityFilter,BiomeFilter}.java`、`levelgen/heightproviders/`、`levelgen/VerticalAnchor.java`、`util/valueproviders/`、`structure/templatesystem/*Test.java`、NeoForge `common/world/{BiomeModifier,BiomeModifiers}.java`。

解析在方块注册表建好以后做（`build_all_in` 里 `content.finish()` 之后），因为 json 里写的是方块名。一个文件出错只丢那个文件，写一条带路径的警告；引用它的放置、修改器跟着丢，各写一条。

`IntProvider` 认整数、`constant`、`uniform`、`biased_to_bottom`、`very_biased_to_bottom`、`trapezoid`、`clamped`；`HeightProvider` 认直接写锚点、`constant`、`uniform`、`trapezoid`、`biased_to_bottom`、`very_biased_to_bottom`；`RuleTest` 除 `random_blockstate_match` 外的 9 种全认（26.3 自带的矿石 json 就用到 `any_of`、`all_of`、`not`、`tag_match`、`height_match`）。

### D2 每列各算各的

`world::worldgen::Table` 是冻结的只读表：每个带一份 (步骤, 放置地物) 的名单。生成目标列 B 时，对 3×3 里每一列 A：按 A 的气候带取名单，每个地物用 `hash(种子, A, 步骤, 地物名)` 开一个随机数，照 `FeaturePlacer` 走一遍修饰器，得到放置点；每个点再用自己的种子放地物，只把落在 B 里的方块写进去。

- 种子里用地物的**名字**，不用原版的序号：多装一个模组不改变别的模组的矿。
- 随机数是 `ore.rs` 现有的 splitmix64，不和原版逐位一样（地形本来就不一样）。
- 矿石里每一格要用随机数的地方（`random_block_match`、露空丢弃）用 `hash(矿脉种子, 格子)`，因为 A 的矿脉在别的列里看不到那一格现在是什么，按顺序取随机数会让两列算出来的不一样。
- 同一个带、同一步骤里加两次的同一个地物只放一次（原版 `applyBiomeDecoration` 用集合去重）。

`biome` 修饰器：引擎的气候带按列算，修饰器又都不出这一列，名单里有它才会走到这里，所以永远通过。

### D3 高度

原版的 y 换到引擎：`v ≤ 63` 时 `y = top − (63 − v) / squeeze`，`squeeze = 127 / clamp(top, 1, 127)`；`v > 63` 时 `y = top + (v − 63)`。`top` 是 A 列地面最低处，和 `ore.rs` 用的一样。`above_bottom` 从 −64 起，`below_top` 从 319 起，`relative_to_sea_level` 从 63 起（主世界）。v < −64 的、换出来 y < 1 的不放（没有高度修饰器的在世界最底下 y = 0，自定义地物一般自己查地面高度）。

`minecraft:ore` 另外照 `ore.rs` 的两条规矩：

- 地层压薄到一半以下的（`squeeze > 2`），按 `2 / squeeze` 的概率留下，不把整份矿塞进薄薄一层。
- 地面往下超过 127 格的深处和最深处一样：往下每 16 格一层，用自己的种子再走一遍修饰器，只收 v 在 −64～−49 的点。

`height_match` 用反过来换算的 v。

### D4 矿石

`minecraft:ore` 照 `OreFeature.doPlace`（包括去掉被大球包住的小球、每格只试一次）。先放引擎自带的矿，再放模组的矿；按格子里现在的方块试 `targets`，所以不会盖掉引擎的矿。空气相邻的检查看的是没有矿、没有植被的地形。

和引擎自带的矿一样只写要写的区段（`which`），`column` 和 `unearth` 都走同一个函数。共用的石头区段离地面至少 3 格，四周不会有空气，`unearth` 时不用地形数据。

### D5 自定义地物

`WorldGenLevel::block` 读到的是地形本身（`Ground::block_at`，没有矿和植被）加上这一次 `place` 自己写过的格子；这样 A 的地物不管给哪一列算，读到的都一样。写的范围是 A 周围 3×3 列（原版 `ensureCanWrite`），超出的不写、返回 false。读要用到 B 周围 5×5 列的地形，只有装了自定义地物时才去取。

步骤在 `vegetal_decoration` 之前的，在花草之后、树之前写，顶掉那一格的花草；这一步和之后的，在树之后写。落在共用石头区段里的先记在 `Column::mods` 里，`unearth` 时再放，不重跑模组代码。

模组的 `place` panic 时写一条错误日志（地物名、区块），panic 照常往外传，和事件处理器一样。

### D6 旧区块不动

`world::generated::Generated`：几组"地物名单"（放置地物的 id；去掉的自带矿写成 `!minecraft:ore_iron_small`）和每个区块属于哪一组（按 32×32 的区域存位图）。

- `Streamer` 收到生成好的一列时，没记过的记成当前这组；存档时有变化才写 `<世界>/generated.json`（同样走 `.tmp`、`.bak`）。
- 打开世界时，记过的列只放它那一组里有的地物；没记过的列用当前的名单。
- 旧存档没有这个文件：玩家改过的列（`regions/` 里有的）算作在没有地物的时候生成的，其余当没生成过。原因：旧存档根本没记去过哪里。这是能做到的最近似，收尾说明里写明。
- 文件和备份都坏了：写警告，按没有这个文件处理，不挡住开世界。
- 超平坦不记。

存档版本号不变：老游戏不认识这个文件，不读也不删。

### D7 群系修改器

照 `BiomeModifier.Phase`，全部 ADD 做完再做 REMOVE。文件按 jar 的顺序、jar 里按名字。`neoforge:none` 什么也不做。

- 问气候带用 `mod-entities` 的 `BandLookup`，外面包一层：五个带都算在 `minecraft:is_overworld` 里（带矿石的模组几乎都写它）。包在外面是因为 `entity-types` 的规格写着"别的标签哪个带都没有"，冲刺里不改已有规格。
- 一个修改器一个带都没匹配上（比如只写了群系名），写一条警告。
- `remove_features`：从名单里去掉；`minecraft:` 的自带矿去掉的是 `ore.rs` 里对应的行（`ore.rs` 每行写上原版放置名），去掉时随机数照样取，别的矿不变。引擎里没有的原版地物写警告。
- `remove_spawns`：从五个带的名单里去掉，原有的种类写 `minecraft:<名字>`。名单空了那个带就不生成（现在的代码会在空名单上 panic，要改）。
- 实体类型标签读 jar 的 `tags/entity_type/`，放置地物标签读 `tags/worldgen/placed_feature/`。

### D8 测试手段

- `Terrain::stub(Stub { ground, code })`：不下载地球数据的平地，地面、气候代号固定，其余走 `Planet` 的真实代码。CI 上能跑 `column`、`unearth`、`Streamer`、`session`。
- 测试模组 `rmc_test_g`（`crates/modtest/src/testgen.rs`）：方块 `ore`、`marker`、`pillar`；地物类型 `rmc_test_g:marker`（在原点放一个 `marker`，不看原来是什么，数个数和高度用）、`rmc_test_g:pillar`（在地面上立一根，横着伸出 `arm` 格，测跨区块）。`testgen::Pack` 在 `rmc-test-` 临时目录里拼 jar。
- "不装模组不变"：开工前在没改过的代码上算出 `ore::fill` 结果的哈希，写成常量。
- 截图：client 加一个 cargo 特性 `testmods`，开了才把 `rmc_test_g` 编进去，发布的游戏里没有；`--ui-test worldgen:<ore|pillar>`。
- 性能：`crates/world/src/bin/bench_worldgen.rs`，平地上生成 2000 列，分没有地物、10 种矿、10 种矿加一种自定义地物三种。

## Risks / Trade-offs

- 9 列各跑一遍修饰器，矿多了生成会变慢 → 只在有地物时跑，先按包围盒跳过碰不到的矿脉，跑分记数字。
- `generated.json` 随探索变大：每个 32×32 区域约 260 字节。
- 自定义地物不确定（用了全局状态）会让相邻区块对不上 → 接口文档写明 `place` 只能用给的随机数。
