## Why

`chunk-sync` 以后，连上服务器的客户端手里有一份只由包更新的区块，但画面不读它：单人的画面直接读服务端的 `ChunkStore`。联机的客户端没有 `ChunkStore`，`server-thread`（逻辑挪到单独的线程）以后单人的也不能直接读。画面要改成只读副本，单人和联机走同一条路。

## What Changes

- 内存连接上，服务端发的整列带着 `Arc<Column>`，不编码、不限速、不分批：同一帧送到。
- 网格、准星、相机碰撞、方块实体的模型只读副本递过来的那一份；玩法（`Game` 的动作和走刻）照旧读写服务端那一份。
- 单人的光照仍然只算一遍：服务端要用光照刷怪，算好的那份和客户端共用。联机的客户端自己算。

## 不做的

- 远景、小地图、群系上色仍然问本机的地形（联机时没有种子怎么办，在"加速"那个变更里做）；实船、下雨的挡雨高度和气候仍然读服务端那一份。
- 连服务器的界面。
- 玩家自己放、挖方块的预测（联机甲的 `prediction`）。

## Capabilities

### New Capabilities

- `chunk-replica`：画面只读副本里的区块，单人和联机一样；单人的加载速度和改方块的快慢不变。

### Modified Capabilities

（无）

## Impact

- `crates/client`：`main.rs` 的每帧推进、`WorldView`。
- `crates/server`：`sync/chunk.rs` 对内存连接的分支。
- `crates/world`：`Streamer` 可以不直接转手。
- 玩家看不出变化。
