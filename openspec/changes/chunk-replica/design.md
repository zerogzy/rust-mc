# 设计

## D1 内存连接怎么发

`ConnectionHandle::is_memory_connection()` 为真的玩家，`Chunks::send` 走另一条分支：

- 名字表不发：同一个进程，编号本来就一样。客户端从 `level_chunk` 里的值就能用。
- `Load` 到的列只要在视野里当场发，正文是 `ChunkBody::local(Arc<LocalColumn { column, climate }>, encode)`，不排队、不等确认。
- `Blocks` 原样发一条只走内存的包，带 `rev`、改到的列的新 `Arc` 和格子表。不拆成 `section_blocks_update`：网格要整批一起重建，光照要同一个 `rev` 才对得上。
- 视野 = `ChunkStore` 有的全部列（含强制加载的），`Unload` 才撤，和现在的行为一样。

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
