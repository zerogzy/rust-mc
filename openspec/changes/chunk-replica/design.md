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

现在 `set_blocks` 返回时网格已经重建好。改成：`App` 在一帧里推进完玩法以后、收网格以前，调一次 `send_chunks` 加 `deliver`。开发用的试玩代码在帧外改方块，下一帧送到，也在画出来之前。

准星和放置判断在同一帧里读到的可能是改之前的副本；判断是否能放由服务端那一份定，画面最多差这一帧里的几毫秒。

## D3 `ClientLevel`

`client/src/client_level.rs`：`chunks`（`replica::chunk::Chunks`）、`mesh`、`lights: Option<Lights>`、`terrain: Option<Arc<Terrain>>`（单人才有）。

- `WorldView` 改成包着它。查询：`block`、`column`、`column_loaded`、`light_at`、`climate`、`height`、`meshed`、`settled`、`hide`、`remesh`。
- `lights` 是 None 时（单人）用服务端递来的 `Lit`：`Server` 那边的 `Lights::out` 每帧由 `App` 转手，同一个 `Arc`。

## D4 没有搬的

远景 `top_changes`、小地图 `touched`、实船 `changed`：前两个仍从 `ChunkStore` 取（它们要的是种子地形上的改动表）；实船改成读副本的 `Change::Blocks`。
