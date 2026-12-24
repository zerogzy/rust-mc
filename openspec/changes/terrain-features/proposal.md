# 提案：terrain-features

## Why

世界预设 `minecraft:normal` 现在只有地形、群系和地表方块，光秃秃的：没有树、花草、雪和冰。地物的算法（`levelgen-features`）已经做完，和原版逐方块对过，但没接进游戏。这是原版地形的第二步，把两头接上。

## What Changes

- `minecraft:normal` 生成一列时放原版主世界地表的全部地物：树、花草、水里的植物、珊瑚、石堆、冰山、沙漠井、雪层、水面结冰。
- 每个区块在没装饰过的地形上各自装饰，得到一张改动清单，留着共用；一列的最终样子是地形加自己和周围八个区块的清单，按固定次序叠上去。结果和生成的先后、线程无关。
- 已经生成过的区块不变：这个变更之前去过的地方不会长出树来，新去的地方有。
- 模组的地物和原版地物按装饰步骤排先后；模组地物读到的是真正的地形方块，不再是每格地面的近似。
- 天然的蜂巢里住着蜜蜂。
- 远景和地图带上树、雪和冰：细的几级和真正生成的列一样，粗的几级按群系的疏密近似。
- 视图 `terrain:<forest|jungle|snow|reef>`，和原有的 `terrain:desert` 一起带方块数的检查。

## Capabilities

### New Capabilities

- `vanilla-features`：原版世界里的地表地物，怎么叠、怎么和存档、模组地物、远景配合。

### Modified Capabilities

无。`vanilla-terrain` 的「原版主世界的方块」写着每一格等于去掉地物以后的地形，和这个变更对不上。规划会话定了现有目录只加不改，所以由 `vanilla-features` 写明那条说的是放地物之前的地形，改写原文留到收尾说明里提。

## Impact

- `crates/levelgen`：`FeatureChunk` 只存地表附近一段，`Region` 记下每处改动属于哪一步。算法不动。
- `crates/world`：`vanilla.rs`（拆出子模块）、`worldgen`（模组地物读地形的入口、步骤）、`lod.rs`（树冠）、`generator.rs`（trait 加一个有默认实现的方法）。
- `crates/client`：地图的树冠、截图视图。
- 存档：`generated.json` 的名单里多一项，格式和版本号不变。
- 真实地球、超平坦的生成结果逐方块不变。
- 不做：结构、洞穴、含水层、矿、深板岩、只在地下的地物、原版的生物名单、默认预设的改动。
