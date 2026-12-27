## Why

单人的世界在客户端主线程的每帧里走：一刻算得慢画面就掉帧，窗口最小化世界就停，对局域网开放时来客也跟着停。用户 2026-12-26 定了服务端单独一条线程（`docs/总纲/计划.md`「架构」第 1 节）。前提都有了：连别人的服务器已经能玩，模拟和画面之间不再靠全局量传东西（`global-state`）。

## What Changes

- 新的 `server::integrated::IntegratedServer`：在自己的线程上拿着一个世界（`Game`、区块、光照、存档），按刻速走刻。本地玩家经内存连接进来，和连别人的服务器走同一条路。
- 两刻之间来了包当场办、当场发回，照原版 `MinecraftServer.waitUntilNextTick`：点箱子、打命令不用等下一刻。
- 暂停改成让服务端停刻，停之前存一次档；有来客时不停。退出时先断开来客、存完档，线程结束了才算关好。
- 服务端线程 panic 时客户端回标题画面、写明原因，不跟着退出。
- 单人比联机多的几样由同一进程直接递：地形生成器、算好的光照、远景的地表变化。
- 启动参数 `--server-thread` 打开这条路，**默认还是原来的**。换默认、删旧路、改写"单人同一帧送到"那几条现行规格，是下一个变更 `server-thread-default`，要先问用户。

不做：一刻分区并行（`parallel-tick`）、渲染线程（`render-thread`）、协议的改动。

## Capabilities

### New Capabilities

- `integrated-server`：单人的服务端在自己的线程上怎样启动、走刻、暂停、存盘、关闭，和客户端怎样来往。

### Modified Capabilities

无。

## Impact

- `server`：新的 `integrated.rs`；`dedicated/level.rs` 里开世界、走刻、存盘的部分抽出来两边共用。
- `client`：`session.rs`、`main.rs` 的进世界、退世界、暂停和区块交接，`camera.rs`、`replica/`。
- 存档格式、协议版本不变。
