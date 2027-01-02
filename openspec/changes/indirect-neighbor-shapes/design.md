# Design

## Context

sim 的 Edits::set 已检查换态及放置回调结果，shapes 依次访问六邻。BlockCtx 只有默认深度入口。原版红石线另有信号通知，不能替代形状更新。

## Goals / Non-Goals

提供可写的间接回调，补全普通换块的三阶段及阶梯线。主动通知队列、活塞专用批处理和模组动力算法不在本次范围。

另外两件也不在本次范围：

- 兼容桥的 JavaBlock 不转发 updateIndirectNeighbourShapes，jar 里的方块重写了它也不会被调到。记进 docs/待办.md。
- on_place、neighbor_changed、affect_neighbors_after_removal 里自己反复写回造成的递归。它们在三阶段之前执行，决策 5 的层数管不到，本变更之前就是这样。

## Decisions

1. 移植 Horizon 833aa39ae crates/horizon-world/src/level/hooks.rs 的间接形状回调签名至 BlockBehaviour，名字按本地拼写为 update_indirect_neighbor_shapes，使用本地 BlockCtx、BlockId、IVec3 和 u32。传入阶段对应状态，读取世界仍见当前值。测试模组 watcher 记录调用，借现有测试模组交互发起指定标志和深度的写入。
2. 移植同目录 update.rs 的三阶段至 place.rs。对照 26.3 Level.setBlock、BlockBehaviour.BlockStateBase.updateNeighbourShapes 和 NeoForge Level.java.patch，放置检查后按写入的目标状态传递，直接形状写回传入剩余深度，普通显式写入默认 Block.UPDATE_LIMIT 512。保留原有编辑预算。形状破坏按 Block.updateOrDestroy 和 Level.destroyBlock 仅在服务端转交深度。destroy_with_limit 返回那次写入是否成功，BlockCtx::destroy_block 原样返回（26.3 Level.destroyBlock 返回 setBlock 的结果），空气仍返回 false。外层写入的标志 16 只管那一次写入，不传给嵌套在它里面的引擎写入（本变更之前这些写入不看这一位）。
3. 移植 redstone.rs 的 wire_update_indirect，对照 RedstoneWireBlock.updateIndirectNeighbourShapes，在连接方向同层不是线时依次检查下、上线，沿反方向取邻态，复用单面更新。按 NeighborUpdater.executeShapeUpdate 的 128 位跳过线。
4. 放置时又改了这一格的，外层不发三阶段，由改它的那次写入自己发。26.3 Level.setBlock 对所有方块都这样判断，不分原版和模组。
   - changed 在没装模组方块时也返回“这一格还是不是 id”，不再固定返回真。结果不随装没装模组变。
   - 红石线：RedstoneWireBlock.onPlace 经 DefaultRedstoneWireEvaluator.updatePowerStrength 调 setBlock(pos, 带电态, 2)，三阶段是这次内层写入发的。引擎的 wire_strength 用 put 写带电态，所以放置那次调用在 put 之后、排邻居更新之前补上三阶段：旧态是刚放下的未带电线，新态是带电线，标志 2，剩余深度 511，与外层的标志和深度无关。被线换掉的方块收不到旧态间接更新，原版也是。直接更新已经会叫侦测器，原来那段只叫侦测器的循环留给平时的功率变化。
   - 侦测器：ObserverBlock.onPlace 熄灭用的标志是 18，含 16，内外两次都不发形状更新。引擎照样不发。
   - 没有采用“只在有模组方块参与时跳过，其余按当前状态补发”：线换掉可替换的模组方块时仍然漏发，侦测器会多发，外层带标志 16 或深度 0 时线也会漏发。
5. 间接回调重入的上限放在三阶段上，不放在 BlockCtx 的入口上。
   - set_block_with_limit 不再拦写入。set_with_limit 和决策 4 的红石线共用一个执行三阶段的函数，Edits 记它嵌套了几层，进入时已有 UPDATE_LIMIT 层就跳过三阶段，写入照样成功。set、edits().set、destroy_block、点火和催熟都经过这里。
   - 一条写入链的上限照 26.3，计数和调用次序原样移植：Block.UPDATE_LIMIT = 512（world/level/block/Block.java:110）；Level.setBlock(pos, state, flags, updateLimit) 只在 updateLimit > 0 时调旧态间接、新态直接、新态间接，三处都传 updateLimit - 1（world/level/Level.java:218–253）。只由形状更新连起来的一串，深度从 512 减到 1，正好用 512 层。
   - 回调里改用三参 setBlock 写入时，26.3 重新从 512 算起（world/level/LevelWriter.java:16–18），引擎照样。嵌套层数只另管这一种情形：方块在间接回调里不停改写，原版在这里一直递归到爆栈；引擎同样以 512 为上限，超过的那次写入照样成功、不发形状更新，不让进程崩掉。仓库里没有这样的方块。
   - 层数限制不了次数：每次写入调两次间接回调，自己改自己的方块会翻倍增长。已经在间接回调里时，再调一次间接回调扣 1 点既有编辑预算，预算为 0 就不调。最外层的间接回调不扣预算，也不因预算为 0 跳过。
   - 层数和“正在间接回调里”都存旧值再还原，不用加一减一。两者不改变传给回调的剩余深度。
   - 走刻的线程栈都定为 8 MB，和客户端主线程、逻辑线程一样：专用服务器在主线程走刻，现在是 1 MB，给 crates/server 加和 crates/client/build.rs 相同的 /STACK；单人的服务端线程由 IntegratedServer::start 创建，用的是 Rust 默认的 2 MB，不受客户端的 /STACK 影响，显式写 stack_size。
   - 512 层在 dev 编译下占多少栈还没有量过，不假定 1 MB 够。测试在自己建的 8 MB 线程里跑，回调里取局部变量的地址，用最浅和最深的差算出实际用量，断言不超过 2 MB（产品栈的四分之一）。超了先找占得多的函数，不放宽数字。

## Risks / Trade-offs

源码对照补充：对照 Level.isInValidBounds、ChunkPos.isValid、ChunkPyramid、ChunkStep 和 BlockPos，按区块安全边界检查入口，不能把 Horizon 的出生范围当作有效写入范围。已按 26.3 源码算过：FULL 的累积依赖长度是 12，边距是 (32 + 12 + 1) × 2 = 90，区块坐标绝对值上限是 2097151 − 90 = 2097061，含端点，与 place.rs 的 MAX_CHUNK 一致。按 LevelChunk.setBlockState 区分移除时被替换（失败）和 onPlace 后又换态（成功，外层不再发起形状更新）。拆掉方块时总会发出 BlockBroken，照 openspec/specs/mod-events/spec.md「方块被破坏事件」：移除回调在原位放了别的方块，旧方块也已经被移除。destroy_block 的返回值仍照 26.3 Level.destroyBlock，这种情况返回 false。

反复重入的方块会用光这一批编辑的预算，同一批里后面的直接形状更新也跟着不做。预算原来就是整批共用，这里不另设。

逐格热路径避免新分配和锁。形状深度与既有回调防递归及总预算分开。用 sim 集成场景直接读状态与调用序列，不需 GPU、客户端、存档或网络改动。
