# 自审

冲刺的做法：不派审查子代理，自己对着原文审一遍。

## 对着原文查的

- `spawnMobsForChunkGeneration`：撞着方块、规则不过时原文是 `continue`，原地再试；位置不行、生不出来时才挪。第一版写成了都挪，写的时候就改了。
- `spawnCategoryForPosition`、`isRightDistanceToPlayerAndSpawnPoint`、`isValidSpawnPostitionForType`、`isValidPositionForMob`：次序和界限逐行对过。
- 上限里算哪些：原文只跳过 `isPersistenceRequired`、骑着的和拴着的。引擎的 `KEEP` 比它宽（喂过、剪过毛的都带），第一版拿 `KEEP` 筛会少算，改成只跳过拴着的。原文真跳过的几种（驯服过的猫、孵出来的小动物等）引擎分不出来，会多算几只，上限到得早一点。
- `PathfinderMob.checkSpawnRules` 看的亮度：生成区块时 `WorldGenRegion.getSkyDarken` 是 0，第一版用了当时的，同一个区块夜里回来动物会不一样。改了，加了「夜里回来也一样」。
- `getMobsAt`：结构只换每刻的自然生成，区块生成时的不换；挑和核对用的是同一份名单。
- `View` 的每个产品实现都转发了 `biome_at`、`biome_data`、`spawn_boxes`（漏一个就悄悄退回气候带，不报错）：`game::access` 两处、`game::command`、`sim::place`、`sim::mob::ai::ctx`、`server::world::edit`、`client::main`、`world::{chunks, stream}`。

## 会数生物的测试和基准

- `net_acceptance` 数牛的那一段在超平坦世界里跑，没有群系，走的还是气候带，和以前一样。
- `crowd_bench` 的 `mobs` 场面在原版地形里让动物自己生成，只数和种类会变，和以前的数字不能直接比。
- 别的都在没有群系的世界里跑，走的还是气候带，断言一条没改。
