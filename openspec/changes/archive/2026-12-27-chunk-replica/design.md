# 设计

## D1 内存连接怎么发

`ConnectionHandle::is_memory_connection()` 为真的玩家，`Chunks::send` 走另一条分支：

- 新包 `rust_mc:level_changes`，正文是 `ChunkBody::local(Arc<Vec<Change>>)`：把 `ChunkStore::out` 原样递过去。次序、`rev`、每列的 `Arc` 都和服务端的一样，网格整批一起重建，光照的 `rev` 也对得上。不排队、不等确认。它编不成字节，网络上收到就当服务器出错。
- 名字表不发：同一个进程，编号本来就一样。
- 视野 = `ChunkStore` 有的全部列（含强制加载的），`Unload` 才撤，和现在的行为一样。
- 第一次发的时候递现在有的全部列，不管之前的变化有没有人取走过。
- 气候不带：单人的副本要用时问本机的地形，和 `ChunkStore` 现在的做法一样，不在加载时一列列先算。

一个进程里只有这一个取 `ChunkStore::out` 的人。

## D2 改方块当帧看得见

现在 `set_blocks` 返回时网格已经重建好。改成 `App::deliver_chunks`：`Server::send_chunks`、收进副本、副本出的变化交给光照和网格。一帧里调两次：

- 玩法推进完马上调：放下告示牌当帧就打开它的界面，界面要读得到这一格。
- `pump_world` 里数据那一半收完生成好的列以后调。

都在画出来之前，所以改方块仍然当帧出网格。开发用的试玩代码在帧中间改方块，也赶得上后一次。

## D3 `Streamer` 不直接转手

`Streamer` 加一个开关 `wired`：打开以后它不取 `store.out`，等调用方用 `receive` 交回来；`update` 拆成 `update_data`、`update_view` 两半。游戏里打开，直接用 `Streamer` 的测试不打开，行为照旧。

网格那一半（`Mesher`）本来就留着自己的一份列，只靠递给它的变化更新，`WorldView` 改读它。不另做一个"客户端的世界"：联机时把 `Mesher`、`Lights` 和副本直接接起来就行，`Lights` 从 `Mesher` 读列。

光照仍然是 `Streamer` 里那一份，服务端刷怪和客户端画面共用。

## D4 没有搬的

仍然直接读服务端那一份的：远景（`top_changes`）、小地图（`touched`、改动表）、实船的地形镜像（`changed`）、下雨和环境声要的挡雨高度和气候。前两样要的是种子地形上的改动表，联机时怎么办在"加速"里做；后两样记进 `debt.md`。
