# 欠着的

- 还直接读服务端那一份（`ChunkStore`）的画面代码：远景的地表变化（`top_changes`）、小地图（`touched`、改动表）、实船的地形镜像（`changed`、`Streamer::column`）、下雨和环境声的挡雨高度与气候（`Streamer::roof`、`climate`）。联机的客户端没有 `ChunkStore`，接上之前要改：前两样在"加速"那个变更里做，后几样可以从 `Mesher` 的列和副本的 `climate()` 取。
- 光照仍是 `Streamer` 里那一份，从 `ChunkStore` 读列。联机的客户端要让 `Lights` 从 `Mesher` 或副本读，接口（`Columns`）已经有，`App` 里还没有这条接法。
- `App` 建不进单元测试（要窗口），`deliver_chunks` 在一帧里的两处调用靠展示清单截图验证，测试里是照同样次序自己走一帧。
