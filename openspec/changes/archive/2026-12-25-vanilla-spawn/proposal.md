# 原版世界照原版找出生点

## Why

原版世界（`minecraft:normal`）的出生点现在沿用引擎的老规则：从原点那一列往外找最近的干地。原点可能在大海中间，300 格里没有陆地就落在水里。`earth-mod` 做完以后新建世界默认就是原版地形，出生在海里没法玩，所以要赶在它前面合回。

## What Changes

- 选 `minecraft:normal` 新建世界时，世界出生点照 26.3 `MinecraftServer.setInitialSpawn`：按气候找离原点近的宜居处，绕着那个区块试 11×11 个区块，取第一个站得住的地方。算好记进存档。
- 第一次进世界、没有床时重生，照 `PlayerSpawnFinder.findSpawn`：在世界出生点周围 10 格里挑一处不卡在方块里、不在液体里的。
- 指南针、`/spawn`、命令的世界重生点跟着世界出生点。
- 真实地球、超平坦、模组的预设不变；老存档不变。
- 另有单独一个提交修截图视图 `fluids:show` 偶发的画面不对（只改测试视图，不改玩法）。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `vanilla-terrain`：加三条需求——世界出生点、玩家落在哪、出生点记进存档。

## Impact

- `crates/levelgen`：读 `spawn_target`，照抄 `NoiseSpawnFinder`。
- `crates/world`：`ChunkGenerator` 加一个有默认实现的方法 `origin`。
- `crates/game`：新模块 `spawn`，`Game` 加世界出生点。
- `crates/client`：建世界、存档、指南针、`/spawn`。存档多一个可以没有的字段，旧存档照读。
- `tools/地物导出`：导出原版的出生点做对照。
