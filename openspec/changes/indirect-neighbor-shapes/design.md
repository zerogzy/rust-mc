# Design

## Context

sim 的 Edits::set 已检查换态及放置回调结果，shapes 依次访问六邻。BlockCtx 只有默认深度入口。原版红石线另有信号通知，不能替代形状更新。

## Goals / Non-Goals

提供可写的间接回调，补全普通换块的三阶段及阶梯线。主动通知队列、活塞专用批处理和模组动力算法不在本次范围。

## Decisions

1. 移植 Horizon 833aa39ae crates/horizon-world/src/level/hooks.rs 的 update_indirect_neighbour_shapes 签名至 BlockBehaviour，使用本地 BlockCtx、BlockId、IVec3 和 u32。传入阶段对应状态，读取世界仍见当前值。测试模组 watcher 记录调用，借现有测试模组交互发起指定标志和深度的写入。
2. 移植同目录 update.rs 的三阶段至 place.rs。对照 26.3 Level.setBlock、BlockBehaviour.BlockStateBase.updateNeighbourShapes 和 NeoForge Level.java.patch，放置检查后按写入的目标状态传递，直接形状写回传入剩余深度，普通显式写入默认 Block.UPDATE_LIMIT 512。保留原有编辑预算。形状破坏按 Block.updateOrDestroy 和 Level.destroyBlock 仅在服务端转交深度。
3. 移植 redstone.rs 的 wire_update_indirect，对照 RedStoneWireBlock.updateIndirectNeighbourShapes，在连接方向同层不是线时依次检查下、上线，沿反方向取邻态，复用单面更新。按 NeighborUpdater.executeShapeUpdate 的 128 位跳过线。

## Risks / Trade-offs

源码对照补充：对照 Level.isInValidBounds、ChunkPos.isValid、ChunkPyramid、ChunkStep 和 BlockPos，按区块安全边界检查入口，不能把 Horizon 的出生范围当作有效写入范围。按 LevelChunk.setBlockState 区分移除时被替换（失败）和 onPlace 后又换态（成功但不再发起形状更新）。破坏只在写入成功时发出 BlockBroken。

间接回调内显式换块仍默认 512。为防错误回调不断重新发起满深度写入，独立统计可写回调嵌套，达到 UPDATE_LIMIT 时拒绝继续从该回调发起写入，同时从既有编辑总预算扣除回调的写入。预算和嵌套计数不改变传给回调的剩余深度。

逐格热路径避免新分配和锁。形状深度与既有回调防递归及总预算分开。用 sim 集成场景直接读状态与调用序列，不需 GPU、客户端、存档或网络改动。
