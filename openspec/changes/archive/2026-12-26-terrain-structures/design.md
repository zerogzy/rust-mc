# 设计：terrain-structures

## 现在是怎样的

- `crates/structure`：读结构数据（`StructureData::load(方块表, 包)`）、选址（`ChunkGeneratorStructureState`）、拼接（`JigsawStructure::generate` → `StructureStart`）、每片在一个包围盒里要放的东西（`PoolElementStructurePiece::parts`）、`Beardifier` 的公式。都是纯函数，和原版导出的数据对过。没有调用方。
- `crates/world/src/vanilla.rs`：`minecraft:normal` 的生成器。一列 = 没装饰的地形（`bare`，只算地表上下一段）+ 周围九张清单（`vanilla/decor.rs`）。结果只由种子和位置决定，任意线程任意先后。
- 存档只存改动：`Streamer` 里每列一张"格子 → 方块"的表，读一列时先生成、再把这张表盖上去；`generated.json` 记每一列第一次生成时启用的地物名单。
- 命令框架里 `/locate`、`/place` 只有占位。

## D1 结构是"第一次生成时做的改动"

一列第一次生成时（`generated` 里还没有它），生成器除了给出没有结构的列，还给出这一列"有结构时"和它的差别：一组（格子，方块）。`Streamer` 把这组差别并进这一列的改动表（已经有的改动不动，玩家的优先），以后照常存盘。

- 去过的列以后再读：没有结构的列 + 存下来的改动。不再问结构数据，所以装包、换包、卸包都不变。
- 没去过的列：按现在装着的包。
- 老存档（这个变更之前的）：去过的列都记在 `generated` 里，不会长出结构。
- 不存结构起点。`/locate` 用现在的数据现算。

为什么不照原版存起点：这里的存档不存整块区块，去过的列是"重新生成 + 改动"。要让卸包以后方块留着，方块本身就得进存档；既然进了存档，起点就不需要了。

差别按整列比（y 从世界最低到最高），所以结构的方块、`Beardifier` 改的地形、因此挪了位置的地物都在里面。

## D2 两层地形

生成器里加一层"有结构"的地形，和现有的一层并排：

| | 没有结构（现有） | 有结构（新） |
|---|---|---|
| 没装饰的地形 | `bare` | 密度加 `Beardifier`，再写进结构的方块 |
| 清单 | `lists` | 在有结构的地形上装饰 |
| 一列 | `column()` | `with_structures()`，只给内部和远景用 |

有结构的一层在碰不到结构的地方直接用没有结构的那一层的东西（同一个 `Arc`）：

- 一个区块没有任何起点的包围盒（已经照 `terrain_adaptation` 扩过 12 格）碰到它 → 它的地形就是 `bare`。
- 一个区块周围 3×3 的地形都是 `bare` → 它的清单就是 `lists` 里的那张。
- 一列自己的地形是 `bare`、周围九张清单都是原来的 → 差别是空的，不用算。

所以没有结构集启用时，整条路径和现在一样；有结构集时，只有结构周围两圈区块多算一遍。

`ChunkGenerator` 多一个方法 `structures(cx, cz) -> Option<Arc<Baked>>`：`Baked { blocks: Vec<(格子, BlockId)>, mobs: Vec<(种类, 位置)> }`，没有差别时是 `None`。`column()` 的含义不变（没有结构的列）。

## D3 起点

`Structures`（`crates/world/src/vanilla/structures.rs`）拿着 `StructureData` 和按区块的起点缓存。一个区块的起点照 `ChunkGenerator.createStructures`：

1. 结构集按注册表次序（id 先比路径、再比命名空间）。没启用的跳过：官方 jar 里定义的结构集，不在启用表里的都不启用；数据包或模组 jar 里定义的（包括盖掉官方同名的）都启用。
2. 集里没有一个结构的群系在主世界的群系源里 → 跳过（`possibleStructureSets`）。
3. 集里的结构在这个区块已经有起点 → 跳过整个集（`existingStart`；前面的集可能放了同一个结构）。
4. `is_structure_chunk` 过了，照权重抽、生成（`create_structure`）。抽到不是拼图式的没有起点。

`structure::Terrain` 的实现：`first_free_height` 用 `levelgen` 新加的"一列的地面高度"（最终密度不带 `Beardifier`，原版算高度时也不带）；群系用 `noise_biome`。同心环的原点照原版用生成器的 `origin()`。

起点只由种子、位置和数据决定。一列要哪些片：周围 8 个区块以内的起点里，包围盒和这一列相交的（`createReferences`）。

## D4 结构的方块什么时候写

结构的方块在装饰之前就写进"有结构"那一层的地形里（原版是每个装饰步骤先放这一步的结构、再放地物）。这样装饰时高度图看得见屋顶，树和花草的存活检查会挡掉长在屋里、屋顶上的。和原版的差别只在比结构的步骤早的地物（见提案）。

一个区块里片的次序：结构按注册表次序、同一结构的起点按起点区块的 (x, z)、片按清单次序；后写的盖先写的。`parts` 的参照点、包围盒照 `StructureStart.placeInChunk`（参照点是第一片中心的 x、z 和底面 y；包围盒是这个区块 16×16、y 从最低加 1 到最高）。

- 拼图方块换成 `final_state`、`structure_void` 不放：`parts` 已经做了。
- `list` 元素里的地物（`PiecePart::Feature`）：这一步不放，计数，记 `debt.md`（Katter's 和自己写的包里有多少个，收尾时数）。
- 含水蔓延、边缘形状更新：不做，记 `debt.md`。
- 方块实体的数据：不带（箱子是空的）。
- 引擎没有的方块（`block_for` 认不出）：不写，这一格保持地形原样，按方块 id 计数。计数挂在生成器上，`/locate` 旁边不加新命令，写世界时打一条日志、视图里断言。

结构的方块状态和 `levelgen` 的 `State` 是两份表（两份 `blocks.txt` 格式不同，编号不通用），靠文字转：`blocks.text(状态)` → `State::by_name`，反过来 `State::full_name()` → `blocks.parse`；每种状态第一次碰到时转一次、记下来（`Structures::states`、`back`）。转不出来的就是引擎没有的方块。

实现时补的细节：

- 起点按 16×16 个区块一片缓存；一个结构最多伸到离起点 8 个区块（`REACH`）。一列的差别只在周围 3 个区块内碰得到结构时才算，别的列直接没有差别。
- 没有一个包带 `worldgen/structure_set` 时不读官方 jar 的结构数据。
- 生成记录的名单里，启用的结构集记成 `structure_set:<id>`，和地物名排在一起。
- 处理器看到的世界只有正在写的这个区块，区块外当空气。
- 差别并进改动时，每一格照读档的办法把周围的区段算作挖开；这一列记进"要存"和"远景要重画"。
- 客户端另外认 `--datapack <目录、zip 或 jar>`（可写几次），视图和试包用。

## D5 Beardifier

`levelgen` 的 `generate_band_with` 多一个参数 `beard: Option<&Beardifier>`：逐方块在最终密度上加 `beard.sample(x, y, z)`（官方预设的最终密度最外层就是 `add(…, beardifier)`，在插值之后）。只算地表上下一段的那个范围，要并上这个区块里 `Beardifier` 影响到的 y 范围和结构片的 y 范围（按 8 格对齐）。

`Beardifier::for_structures_in_chunk(起点, 区块)` 已经有。

## D6 远景

细的两级（一格宽 1、2 格）的地面和树冠本来就是从整列算的：没记在 `generated` 里的列改成用"有结构"的那一层。记过的列还是用没有结构的列，上面盖存下来的改动（现有的 `TopOverrides`）。粗的几级不变，不画结构，记 `debt.md`。

## D7 生物

`Baked.mobs` 里是模板里每个实体的 id（`minecraft:cat` 这样的）和位置，认不认得不在 `world` 里分（种类表在 `sim`）；`Streamer` 在并进改动的同时把它们放进一个待取的队列（`spawned`），客户端每帧取走：引擎认得的在权威一侧生成（带"不会因为走远消失"的标记），不认得的按 id 计数（`Game::absent_mobs`）。只在一列第一次生成时有，所以只放一次；不记生成记录的世界（超平坦）不排队。

## D8 命令

`game` 的世界接口（`EditWorld`）和命令的宿主（`Host`）各加一个 `terrain()`，把地形递给命令；找最近的结构、在一处生成一个结构的片、从一个模板池拼接、放一个模板是生成器（`ChunkGenerator`）上的四个函数，算出要放什么，命令查加载、写世界。命令本身在 `sim/src/commands/cmd/structure.rs`。

- `/locate structure <结构|#标签>`：照 `ChunkGenerator.findNearestMapStructure`，半径 100。随机分布的按环往外找（每环只走边，步长 `spacing`；每个结构集取这一环上第一个命中的，集和集之间比远近，哪一环有命中就停）；同心环的逐个位置比远近。"这里有没有"是现算起点；起点区块记在 `generated` 里、而且当时的名单里没有这个结构集的，当作没有（对应原版存档里记着"这里没有"）。回答里的距离是水平距离向下取整，y 显示 `~`。
- `/place structure <结构> [位置]`：不看群系生成一次，包围盒里的列都要已加载，逐区块放。放下去的方块走普通的改动。
- `/place jigsaw <池> <目标> <深度 1..20> [位置]`：照 `JigsawPlacement.generateJigsaw`。
- `/place template <模板> [位置] [旋转] [镜像] [完整度] [种子] [strict]`：照 `StructureTemplate.placeInWorld`；镜像不是 `none` 时失败（见提案）。

消息用原版的翻译键。`structure` 加一张结构标签表（`tags/worldgen/structure`）。

## D9 数据从哪来、什么时候读

`GeneratorContext` 加 `packs: &[PathBuf]`：官方 jar 之外的包，次序是装上的模组 jar、再是世界的 `datapacks/`（后面的盖前面的）。客户端在建生成器之前收集（现在 `datapacks/` 到开命令引擎时才读，要提前）。读结构数据（不含模板，模板第一次用到才读）在建生成器时做；`packs` 是空的就不读，也不建 `Structures`。

模板第一次用到要读盘解压（平均一个 2.7 ms）：生成本来就在后台线程，不卡画面；数字记 `bench.md`。

## D10 随机数

`levelgen::random::RandomSource` 的旧式那一支改成包一层 `structure::random::LegacyRandom`（`levelgen` 已经依赖 `structure`）。`levelgen::feature::WorldgenRandom` 取数的方式不同，不并。

## 结果确定

起点、两层地形、清单、差别都是（种子，位置，数据）的纯函数，缓存只影响快慢。场景测试照 `vanilla-features` 的做法：换次序、换线程数、挤掉缓存重算，逐格相同。

## 和原版核对

- 起点：自己写的数据包（`crates/world/tests/data/structures-pack/`，从 `crates/structure/tests/data/pack` 里挑、加地形适配的四种写法）在原版 26.3 里用同一个种子导出一片区块的起点（结构 id、起点区块、每片的包围盒），和引擎的逐个比。
- 方块：同一片里导出几个区块的方块，和引擎的比。对不上的格子要都能归到：地物叠法（`vanilla-features`）、结构在地物之前放、没做的含水蔓延和 `list` 里的地物。归不进去的算缺陷。
- 导出走 `tools/结构导出`（已有 `Dump.java`、`导出.ps1`）。

## 不做的

- 写死在代码里的结构类型、官方 jar 的结构集、村民、地下结构的玩法（刷怪笼、宝库）。
- 改默认预设。
- 结构方块实体的数据、战利品、`list` 里的地物、含水蔓延、边缘形状更新、镜像。
- 远景粗几级里的结构。
- 联机时只发"这一列有哪些结构"而不是逐格的改动。
