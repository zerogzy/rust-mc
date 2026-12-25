# 区块边界上的地物（feature-borders）

## Why

原版世界的地物是每个区块各自在没装饰过的地形上装饰、再把九张清单叠起来（`terrain-features` D1）。这样能任意线程、任意先后生成，但区块边界上会有后叠的区块的树长在先叠的邻居的树冠底下：数出来森林 2.9%～3.7%、针叶林 2.0%～2.9%、丛林 15.6%～17.1% 的树的树干底上方有别的区块的树叶或原木，84% 离边界 0～1 格（`2026-12-26-terrain-flight-frames/summary.md`）。原版里这些树长不出来。

用户 2026-12-25 19:30 定了不照原版"一个区块装饰完下一个才看得到它"的做法（只能排成一条线算），要保持多核；20:42 点头用"叠的时候整棵去掉"。

## What Changes

- 清单里记下哪些格子属于同一棵树（含巨型蘑菇、倒木，和落在它上面的雪、挂在它上面的藤蔓）。
- 叠清单时，一棵树的树干底上方如果有排在它前面的邻居清单写的、挡 `OCEAN_FLOOR` 高度图的方块（树叶、原木、蘑菇方块等），这棵树整组不写。判断只看邻居装饰出来的清单，不看邻居的树自己有没有被去掉。
- 生成的吞吐按线程数量出来：森林、丛林各一片，1、4、8、16 个线程每秒多少列；加线程不涨的地方查出原因，能顺手改的改。
- `count_overlap` 改成数改完以后的结果。

不做：装饰两遍、分批装饰、照原版按先后装饰；被截掉的原木；远景粗的几级的树冠表。

## 原版里是怎么回事（核对过的）

- 树的放置（`VegetationPlacements.treePlacementBase`，26.3）：次数、`InSquarePlacement`、水深过滤、`PlacementUtils.HEIGHTMAP_OCEAN_FLOOR`、群系过滤。黑森林的 `DARK_FOREST_VEGETATION`、红树林的 `TREES_MANGROVE` 自己写了一遍，也是 `HEIGHTMAP_OCEAN_FLOOR`；蘑菇岛的 `MUSHROOM_ISLAND_VEGETATION` 用 `PlacementUtils.HEIGHTMAP`（`MOTION_BLOCKING`）。
- `Heightmap.Types.OCEAN_FLOOR` 看的是标签 `#minecraft:blocks_motion_in_heightmap`，树叶、原木、蘑菇方块都在里面；`MOTION_BLOCKING` 再加上流体。所以邻居的树冠先在的话，取到的位置在树冠顶上。
- `TreePlacements` 一共 48 个放置，44 个带 `PlacementUtils.filteredByBlockSurvival(树苗)`，树苗在树叶上活不了；另外 4 个是下界的 `CRIMSON_FUNGI`、`WARPED_FUNGI`（不在主世界）和 `SPRUCE_ON_SNOW`、`PINE_ON_SNOW`（要求脚下是雪块或细雪）。6 种倒木（`FALLEN_*`）在那 44 个里。
- 巨型蘑菇 `AbstractHugeMushroomFeature.isValidPosition` 要求脚下 `canPlaceOn`（泥土、菌丝一类），树叶和蘑菇方块上放不了。
- 结论：主世界地表的树、倒木、巨型蘑菇，落到别的树冠顶上都长不出来。本项目里对应 `levelgen` 的三种地物：`Tree`、`FallenTree`、`HugeMushroom`。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `vanilla-features`：新增「边界上的树不长在邻居的树冠底下」；「原版世界里有地表的地物」的手算对照跟着改叠法；「地物的结果确定」加一个线程和全部线程的场景。

## Impact

- `crates/levelgen`：`WorldGenLevel` 加两个有默认实现的方法（一棵树开始、结束），`Region` 记每格属于哪棵树；三种地物各加两行。放置的结果、取随机数的次序不变。
- `crates/world`：`vanilla/decor.rs` 的清单和叠法；`bin/count_overlap.rs`、`bin/bench_worldgen.rs`。
- 生成结果变了：新生成的区块边界上少一些树。已经生成并存过的区块不变（D3）；老存档里新旧区块交界处可能留下半棵树，不做兼容。
- 和原版不一样的地方见 design.md「和原版的差别」。
