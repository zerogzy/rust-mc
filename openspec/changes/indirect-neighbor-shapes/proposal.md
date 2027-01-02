# Proposal

## Why

方块换态时，只有六个邻居能重算形状。旧态无法撤回隔格连接，新态也不能在相邻形状确定后补接。原版阶梯红石线和模组方块都需要这两个时机。

## What Changes

底层只对应以下原版 26.3 接口，路径相对于 `reference/原版源码-26.3/net/minecraft/world/level/`。

- `Level.java` 的 setBlock、destroyBlock 和 `block/Block.java` 的 UPDATE_LIMIT、updateOrDestroy 决定写入顺序、标志、剩余深度和服务端破坏。
- `chunk/LevelChunk.java` 的 setBlockState 决定换块成败，`ChunkPos.java`、`chunk/status/ChunkPyramid.java`、`chunk/status/ChunkStep.java` 和 `../../core/BlockPos.java` 决定 Level.isInValidBounds 的区块安全边界。
- `block/state/BlockBehaviour.java` 的 updateIndirectNeighbourShapes 与 BlockStateBase.updateNeighbourShapes 对应间接回调和直接形状更新。
- `redstone/NeighborUpdater.java` 的 executeShapeUpdate 与 `block/RedstoneWireBlock.java` 的 updateIndirectNeighbourShapes 对应单面写回、跳过红石线标志和阶梯连接。

移植与验证安排如下。

- 移植 Horizon 833aa39ae 的 horizon-world/src/level/hooks.rs 回调参数和 update.rs 三阶段调用，按 26.3 传递状态、标志和剩余深度。
- 移植同目录 redstone.rs 的斜上、斜下红石线更新，复用现有形状写回。
- 用本仓库测试模组和模拟场景检验时序与边界。Horizon 不含本项目的测试注册表，测试在本地编写。嵌套通知队列另案处理。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `block-behavior` 增加换态前后两次间接形状更新。

## Impact

涉及 sim 的换块路径、BlockBehaviour 默认方法和测试辅助，以及服务端走刻线程的栈大小。无存档、网络、资源格式变更，不引入具体模组逻辑。
