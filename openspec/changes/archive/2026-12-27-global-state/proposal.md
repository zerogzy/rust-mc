# 模拟写、画面读的全局量搬走（global-state）

## Why

服务端要搬到自己的线程（`server-thread`）。现在有一批 `static`、`thread_local!` 是模拟一侧写、画面一侧读，或者整个进程只有一份、两个世界和几个玩家共用。换线程以后，画面会读到走了一半的状态，几个玩家的东西会互相串。清单在 `联机拆分清单.md` 第 6.1 节。

## What Changes

- 只属于一个世界的搬进 `Level`：传送带这一刻处理过的掉落物、背包的外观、穿墙接线器中间那格画成什么。
- 只属于一个玩家的搬进玩家那一份：背包工具切换记着的上次挖的方块。
- 画背包读客户端自己的一份外观，由客户端从世界（单人）或收到的包（联机）更新，模拟一侧不再写它。
- 穿墙接线器的外观作为世界的变化递给网格那一半，网格自己留一份。
- 加一条扫源码的测试：再有会变的全局量，要写进名单、说明为什么不要紧。

不做：

- `HOOKS` 留着。它启动时装一次、以后不变（NeoForge 的事件总线也是两端共用一份）；会变的只有客户端发给服务端的消息队列，本来就带锁。
- 袋子里的东西、口袋电脑的样子、吃到第几口、面团拉到哪、游戏时间、指南针和时钟的帧，画面读的这几份已经只有客户端写，留着。
- 背包颜色表 `COLORS` 和第 6.2 节的编号表是一类，归 `net-id-tables`。
- 这些数据经包发给客户端：袋子里的东西归 `net-inventory`，方块实体归后面的 `block-entity-sync`。

## Capabilities

### New Capabilities

- `global-state`：哪些状态不许放在全局量里，和怎么守住。

### Modified Capabilities

（无）

## Impact

- `crates/sim`：`backpack.rs`、`tech/conveyor.rs`、`tech/feedthrough.rs`、`level.rs`。
- `crates/game`：`pack_work.rs`、`interact.rs`、`drops.rs`。
- `crates/world`：`mesh.rs`、`mesher.rs`、`stream.rs`。
- `crates/server`：`stack.rs`、`sync/item.rs`。
- `crates/client`：`main.rs`、`replica/items.rs`、`gui/mod.rs`、`blockitem.rs`。
- 玩家看到的不变，只有一处例外：两个世界或两个玩家不再互相串。存档不变。
