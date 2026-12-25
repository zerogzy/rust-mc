# 设计

## 现状

`Game::ready` 等脚下的列加载好，从 (0, 0) 起每 8 格一圈往外找干地。它靠世界里已经生成的列，找得越远等得越久。`respawn`、`find_bed`、指南针、`/spawn` 都把原点当世界出生点，写死在各处。

## 决定

### D1 分两层，各照各的原件

| 这里 | 26.3 |
|---|---|
| `levelgen::ChunkGenerator::origin` | `NoiseBasedChunkGenerator.getOrigin`、`NoiseSpawnFinder`、`SpawnTargetPoint` |
| `world` 的 `ChunkGenerator::origin` | `ChunkGenerator.getOrigin` |
| `game::spawn::world_spawn` | `MinecraftServer.setInitialSpawn`、`PlayerSpawnFinder.getSpawnPosInChunk` |
| `game::spawn::Search` | `PlayerSpawnFinder.findSpawn`、`fixupSpawnHeight` |

`world` 的 `origin` 默认返回 None，意思是"用引擎的老规则"。只有原版的生成器返回 Some，所以真实地球、超平坦、模组的生成器都不变。没有写成"默认 (0, 0)"：那样会把别的预设也换成新规则。

### D2 世界出生点直接问生成器，玩家落在哪问世界

世界出生点在 `session::open` 里算，那时还没有加载任何列，所以直接叫 `Terrain::column`。新世界没有玩家的改动，生成器给的就是世界里会有的。最多试 121 个区块，算过的地形留在生成器的缓存里，加载时不用重算。

玩家落在哪要看世界里真正的方块：重生时出生点附近可能已经盖了房子。先把人放在世界出生点，列照常按远近加载，候选的那一列加载好了再判断。出生半径 10 格，候选最远在隔壁的区块。

### D3 站得住的判断

照 `getLevelRespawnPos`：最高的挡路方块或液体往下找，碰到液体就算不行，碰到顶面是整格的就站在它上面。原版还用另外两张高度图排除水面，和"碰到液体就停"等价，不写。

原版的树叶能站人，引擎里人会穿过树叶（Passable Foliage）。世界出生点按原版算（树叶算整格），才能和原版对上；玩家落脚按引擎的碰撞箱（树叶不能站），不然会落在树冠上再掉下来。身体放不放得下照原版，树叶算挡路，免得站在树干顶上、埋在树冠里。

### D4 出生半径和随机

`RESPAWN_RADIUS` 的默认值 10。引擎没有这条游戏规则，写成常量。原版从哪个候选开始是随机的，这里也随机；世界边界、冒险模式的分支引擎没有对应的东西，不做。

### D5 存档

`WorldData` 加 `world_spawn`，没有就是 None，按老规则。以前建的原版世界没有这一项，出生点不动。

## 和原版不一样的

- 引擎的地形没有洞穴、含水层和结构，地物是叠起来的，所以同一个种子的世界出生点会和真的 26.3 差几格到隔壁区块。对照数据用同样去掉洞穴的地形导出，剩下的差别只来自地物叠加。
- 种子只有 32 位。
- 奖励箱不做。

## 风险

- 海里的种子要试很多区块。量最慢的种子，进世界多出来的时间写进 `bench.md`。
