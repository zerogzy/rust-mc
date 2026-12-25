## Why

联机拆分的第 ③ 步（`rust-mc-wt\demo\联机拆分清单.md` 3.1 D、3.2 ③）。`world::stream::Streamer` 现在一个结构体里装着方块数据、存档要的改动、网格、光照和唯一的中心：服务端要的数据和客户端要的网格拆不开，专用服务器没有网格也就没有光照（作物、刷怪读的光照来自相机周围的光照窗口）。后面"服务端发区块、客户端自己建网格"要先有这条缝。

联机甲要搬 `session.rs`、`save.rs`，等这个变更合回。

## What Changes

- `Streamer` 拆成三块，各在自己的文件里：
  - `ChunkStore`（`chunks.rs`，服务端那一半）：地形、各列的数据和没改过的样子、改动、挖开的范围、要存的区域、生成过的列、强制加载、生成任务，以及给远景、地图、物理的三条队列。
  - `Lights`（`lights.rs`）：光照窗口里各列的光照。从"能按列给数据的东西"读方块，不依赖网格；谁有数据谁就能带一份。
  - `Mesher`（`mesher.rs`，客户端那一半）：自己的一份列数据（和数据那一半共用同一个 `Arc`）、网格任务、`hidden`、给渲染端的两条队列、收到的光照。
- 三块之间只走队列：数据那一半出 `Change`（列到了、改了方块、列卸了），光照出 `Lit`（哪一列、按第几次改动算的、结果）。队列里递的是 `Arc`，同进程不拷贝。
- `Streamer` 留着，变成把三块串起来的薄壳，原来的方法照旧，调用方大多不用改；原来直接取的字段（`events`、`urgent`、`dirty_regions`、`generated`、`top_changes`、`touched`、`changed`）改成从对应的那一半取。
- `save.rs` 的 `submit`、`poll` 只收数据那一半。
- 光照（「联机的假设」第 5 条）：只在 `Lights` 里算一遍，网格那一半拿到的是同一份结果；专用服务器建 `ChunkStore` 加 `Lights` 就有 `sim` 要读的光照。

行为不变：同一串操作留下的改动、要存的区域、方块、光照、网格和拆之前一样（`crates/world/tests/streamer_trace.rs` 前后对照），存档逐字节不变。

## Capabilities

### New Capabilities

- `chunk-store`：区块数据、光照、网格三块各自能做什么、之间递什么。

### Modified Capabilities

（无）

## Impact

- `crates/world`：`stream.rs` 拆出 `chunks.rs`、`lights.rs`、`mesher.rs`。
- `crates/client`：`main.rs`、`session.rs`、`save.rs`、`ships.rs`、`map/tiles.rs` 里取字段的那几行。
- 不改存档格式，不改玩家能感觉到的行为。
- 性能：改方块时数据那一半要多复制一次列的外壳（128 个指针）和被改的那个区段（网格那一半留着上一版）；量过写进 `bench.md`。
