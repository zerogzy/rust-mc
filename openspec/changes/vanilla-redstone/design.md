## Context

见 proposal.md。原版 26.3 的更新分两种：邻居更新（`neighborChanged`，`setBlock` 带 `UPDATE_NEIGHBORS` 才发）和形状更新（`updateShape`，没带 `UPDATE_KNOWN_SHAPE` 就发）。引擎里流体、沙子、树叶、珊瑚这些原版靠形状更新起反应的方块，走的是邻居更新那条路。

## Goals / Non-Goals

**Goals：** 原版的红石机器搬过来行为一样；同一刻内的先后照原版。

**Non-Goals：** 实验红石（`Orientation`）；沉浸工程、通用机械的信号源逐个对照。

## Decisions

### D1 更新队列（`updates.rs`）

照抄 `CollectingNeighborUpdater`：一个栈，处理一格时新排的先做，不合并，一串最多 1,000,000 个。`Level::mark` 就是 `neighborChanged`，`Edits::flush` 从栈里取。原来的整批预算（`Edits::budget`）只留给形状更新：不合并以后邻居更新的数目多得多，用同一个预算会把正常的机器截断。

不带 `UPDATE_NEIGHBORS` 的改动给邻居排“软”的一轮：红石元件跳过，流体、沙子这些照旧看，这样不用把它们全改到形状更新那条路上。

### D2 通知范围

`Edits::changed` 里分三步：拿走旧方块（`affectNeighborsAfterRemoval`）和放上新方块（`onPlace`）、六个邻居、同一方块换状态后自己补的 `updateNeighbours`。逐个对照了线、火把、中继器、比较器、侦测器、拉杆、按钮、压力板、绊线钩、铁轨、避雷针、潜声传感器、陷阱箱；其余信号源保留“透过实心方块传一格”。

### D3 红石线

照 `DefaultRedstoneWireEvaluator`：一格一格算，变了就通知自己和六个邻居各自的六面。原版用 `HashSet` 去重，遍历次序由坐标的哈希决定，`hash_order` 照搬；测试里的次序是用 JDK 算出来的。
没用整网计算加事后通知：结果（最后的强度）一样，但中间状态和次序不一样，依赖它们的机器会坏。

### D4 活塞

`check_piston` 只排方块事件（同样的事件不重复排），`run_block_events` 在计划刻、随机刻之后做，照 `triggerEvent`。推到一半就要缩回的，参数是 2：不拉方块。移动中的方块按开始的先后逐个落定，前一格通知完再轮到后一格（原来是全部落定再通知）。

`Moving` 加的 `born`、`ticked` 不进存档：读档后按位置排，最多影响读档那一刻的先后。

### D5 红石火把

`Level::toggles` 记最近 60 刻灭过的火把，不进存档（原版也不存）。

### D6 晚一刻掉（`crumble.rs`）

`update_shape` 里站不住就排计划刻、形状不变，计划刻到了再看一次。只管原版和老模块的方块；模组方块调 `super.updateShape` 走的 `vanilla_shape` 不能排计划刻，照旧当场掉，记在 debt.md。

## Risks / Trade-offs

- [大片线网一起变时更新很多] → 和原版一样多；上限照原版，超了记一行日志。
- [次序改变影响老模块的机器] → 全量测试里老模块的测试照跑，断言不动。
