# 设计

原件都在 26.3 源码 `net/minecraft/world/level/levelgen/structure/` 下，不另写路径的都指那里。

## D1 只查起点

`Structure.generate` 分两段：`findValidGenerationPoint` 给出起点的位置并查群系，`StructurePiecesBuilder` 才拼片。`locate` 只要前一段。

- `StructureKind::check(...) -> bool` 和 `generate(...) -> Option<StructureStart>` 共用前一段，判断不会各写一份。拼图式的前一段是 `Placement::start` 加群系；`max_depth` 是 0 的没有片，查也答没有。
- `ChunkGeneratorStructureState::create_structure` 里照权重抽的循环抽成一个函数，参数是「这个结构行不行」。生成时传 `generate`，找结构时传 `check`，随机数用法只有一份。
- 一个区块里各集的次序和「集里有结构已经在这里有起点就跳过整个集」的规则，也抽成一个函数，`region` 和找结构共用。
- 找结构时只走能放想要的结构的那些集还不够：前面的集放了同一种结构会让后面的集跳过。所以先看想要的集在这个区块是不是起点区块（便宜），是的再把这个区块从头照次序查一遍。
- 已经在 `regions` 缓存里的片直接用，不在的不建。

`Structures::present` 换成上面这个，`locate` 的圈、次序、`had`、`claim` 都不动。

## D2 写死的结构

`StructureData` 里 `other_kinds` 只记了步骤。认识的种类另外读成 `CodedStructure { id, biomes, step, spawn_overrides, kind }`，`kind` 是 `CodedKind { Shipwreck { beached }, BuriedTreasure }`；还不认识的种类照旧只记步骤，抽到时没有起点，也不接着抽别的。`structure()`、`structure_ids()` 仍然只给拼图式的，调用方和测试不变。两种都要的地方（抽选、`rank`、`spawn_overrides`、`/place`）用 `StructureData::kind(id)` 取 `StructureKind { Jigsaw, Coded }`，上面有 `biomes`、`step`、`spawn_overrides`、`check`、`generate`。这两种的 `terrain_adaptation` 官方都没写，写了也不读：它们不改地形。

`StructureStart` 加一个字段 `coded: Option<CodedPiece>`，和 `pieces` 只有一个有内容。`pieces` 的类型不变。`CodedPiece` 带包围盒；`reference_pos`、`spawn_boxes`、包围盒的并都把它算上。起点里的包围盒停在 y 90（原版算完起点时也是这样），真正的高度放的时候才定。原版放完以后把片的盒子挪到新高度，`StructureStart` 自己的盒子不动；用到 y 的只有 `getStructureAt` 和 `spawn_overrides`，这两种结构没有后者。

起点照 `Structure.onTopOfChunkCenter`：区块中间那一列（块坐标 +8）的高度图上最高一格实心的 y，在那里查群系。沉船用 `OCEAN_FLOOR_WG`，搁浅的用 `WORLD_SURFACE_WG`；宝藏用 `OCEAN_FLOOR_WG`。`couldValidBiomeExistOnTopOfChunkCenter` 只是提前排除，结果不变，不照抄。

## D3 沉船

片在算起点时定下：`Rotation.getRandom`、从 20 个（搁浅的 11 个）模板里抽一个，位置是区块的最小角、y 90，绕 (4, 0, 15) 转。

原版在第一次放片时才定高度：模板占的底面（没转过的长宽，从片的位置往正方向）上高度的平均（搁浅的取最低，再减半个船高和 `nextInt(3)`），之后存在片里。用的是 `*_WG` 高度图，放结构时不更新，所以平均和最低跟先后无关；`nextInt(3)` 用的是先放的那个区块的随机数，那取决于玩家从哪边走来。原版导出的对照里，3 条搁浅的都会跟着次序变（最多 830 格），海里的只差几格含水。本项目的结果只能由种子决定，所以固定下来：

- 高度取没有结构、没有地物的地形，和 `*_WG` 高度图一样；
- `nextInt(3)` 用起点区块在这个结构上的随机数。

原版先生成起点区块时就是这个结果。原版对长或高超过 32 的模板另有一套（算起点时用四个角的高度定），官方的船都没有这么大，只有数据包换掉模板才碰得到，这次不做：照普通的船定高度，出了起点周围 3×3 个区块的部分不放，记在 debt.md。

沉船的 `StructurePlaceSettings` 没有 `knownShape`，放完要沿外皮和每一格按邻居更新形状，跨区块时原版的结果和先后有关。这里整条船一次算好再按区块切开：在起点区块为中心的 3×3 个没有结构的区块上放（四种转法都不出这个范围），改动记在按起点区块的缓存里，各区块的 `Built` 取落在自己那里的。原版每个区块只放落在自己那里的方块，放完就灌水、更新形状，所以这里也一个区块一遍：先起点区块，再照离它的远近，每一遍看得到前面几遍放下的，和导出器的次序一样。写方块、灌水、更新形状用 `levelgen` 里地物模板已经照抄的那一段，拆成公开函数，不写第二份。

战利品：照 `placeInWorld` 的次序，本区块里每个带数据的容器取一个种子，再照 `handleDataMarker` 每个标记取一个，写在标记下面那一格的箱子上。搁浅的船在起点区块先取掉那个 `nextInt(3)`。

## D4 埋藏的宝藏

一格，在区块的 (9, 9)。从 `OCEAN_FLOOR_WG` 的高度往下找，这张高度图停在没有结构和地物的地形上；找的时候看的是当时的方块，前面步骤的湖和同一步骤里先放的结构都看得到，所以是装饰时的一个任务（`Task::Treasure`），不进 `Built`。周围只到相邻一格，出不了这个区块。

箱子放在哪一格要装饰时才知道，`Lists` 加一项「装饰时放下的方块实体」，`entities()` 并进来。箱子朝向照 `StructurePiece.reorient`。

`/place structure` 对这两种：同一段代码，在生成出来的地形上放。

## D5 四种方块

都照 `Blocks.java` 登记在 `vanilla_extra`。

- `soul_fire`：只能在 `#soul_fire_base_blocks` 上，下面换掉就灭；不蔓延、不自己灭；站在里面每次 2 点（生物已经是 2，玩家补上）。`BaseFireBlock.getState` 的选择放进引擎的 `fire_state`：下面是这个标签、又登记了 `minecraft:soul_fire` 时给灵魂火，打火石、火焰弹、闪电、火的蔓延都走它。
- `soul_lantern`：和引擎里的提灯同一个类（`LanternBlock`），走 `engine_class`，亮度 10。
- `polished_basalt`：`RotatedPillarBlock`，走 `engine_class`。
- `magma_block`：亮度 3，`step_on` 里不潜行的烫 1 点（`Cause::HotFloor`）；免火的不烫。气泡柱引擎没有，记欠账。

## D6 确认和原版一样

照村庄那次的办法：`tools/结构导出/` 加一个导出器，用原版 26.3 的 `createStructures` 和 `applyBiomeDecoration` 里结构那一段生成，把起点、逐格方块、战利品种子导出到 `mods/vanilla_extra/tests/data/structures-vanilla/`。沉船、宝藏各取不少于 6 个，营地 3 个，远古城市 1 座。沉船按先生成起点区块的次序导出；另外换三种次序导出，数出原版自己跟着次序变的格子，写进 `review.md`。

找结构：同一批点，`check` 和 `generate` 的答案逐个比；再和原版的 `findNearestMapStructure` 导出的结果比。

## D7 性能

- 找结构用 `crates/bench_hooks/examples/exploration_map.rs` 量，改前改后同一台机器、同一组点。这个程序里「没启用的结构」现在用的是宝藏，换成仍然没启用的 `minecraft:monument`。
- 多了四个结构集，每个没去过的区块都要多查它们是不是起点区块。宝藏每个区块都是候选，先算频率（百分之一）再算高度。用 `bench_structures` 量一片 64×64 的起点，和飞行时的生成。
- 沉船的缓存和 `built` 一样有上限，计入 `work()`。

## D8 幽匿斑块（1 月 1 日规划确认 A）

远古城市的拼图片段和深暗之域的群系装饰共用 `sculk_patch`。按 26.3 的 `SculkPatchFeature` 读取每轮的游标数、能量、尝试次数和两种轮数。照 `SculkSpreader` 的世界生成分支逐个移动游标，不合并；先蔓延幽匿脉络、转换基底，再生长。按原版配置和调用顺序处理催发体、感测体和能召唤的尖啸体，不另加概率。只做生成，不做运行时的经验传播。独立的 `multiface_growth` 仍跳过。

深暗之域的 `sculk_patch_deep_dark` 从跳过改成参加装饰，沿用现有写入边界和清单叠加规则。保留城市全部 1024 段比对。已有地形测试若固定了空操作的输出，只能按原版导出值更新，并在提交和交接注明。

实测单个斑块和原版相同，整座城仍有差异。幽匿会蔓延到别的区块，先放的脉络能改变下一个斑块的路线和随机数消耗；相邻模板也可能盖掉脉络。按导出器从起点向外、同圈先 z 后 x 的次序重放。只算写入范围相接的地物片和它们各自的九个区块，模板和地物照片的次序交错，晚放的模板不能提前被读到。按连在一起的第一片所在区块缓存相对模板的差值和容器种子，先备好依赖再进缓存，缓存有上限，计入 `work()`。
