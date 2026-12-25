## Context

`Streamer`（`crates/world/src/stream.rs`，832 行）每列一个 `ColState`，里面既有数据（`data`、`base`、缓存的屋顶、气候、会长的区段）又有网格和光照的状态；一个 `update(中心, 速度)` 里补生成、补光照、补网格；`set_blocks` 当场改数据、派光照任务、重建网格，网格扣着等光照回来一起交。用它的地方：`client` 的 `main.rs`（136 处）、`session.rs`、`save.rs`、`ships.rs`、`map/`、`weather.rs` 和一批试玩、场景文件；`game`、`sim` 不直接碰它，经 `EditWorld`、`Blocks` 这些接口。

约束：这个变更要快（联机甲等着）；行为不变；之后的 ④ 要把数据那一半交给服务端对象、网格那一半留在客户端。

## Goals / Non-Goals

**Goals**

- 三块各自能单独建、单独用，互相不拿对方的引用。
- 调用方改得尽量少：`Streamer` 的方法名和签名照旧。
- 改方块仍然当场出网格、和光照一起交。

**Non-Goals**

- 不立服务端对象，不走 `crates/net` 的通道（④ 做）。
- 不做多个中心（`multi-player`、`interest-management` 做）。
- 不改光照窗口的大小，不把光照范围扩到整个加载范围。

## Decisions

### D1 三块，不是两块

范围文件写的是"区块数据"和"网格光照"两半，又要求专用服务器不靠客户端也能算出光照。光照要是长在网格那一半里，专用服务器就得带一个不出网格的网格器。所以光照单独一块 `Lights`，它只要一个"按列给数据"的来源（`Columns`），数据那一半和网格那一半都实现这个接口：现在由 `Streamer` 让它读数据那一半；④ 以后内嵌服务端和专用服务器都是服务端带着它，结果随区块一起发给客户端（原版 `LEVEL_CHUNK_WITH_LIGHT`、`LIGHT_UPDATE` 的分工：服务端算、发给客户端）。远程客户端要不要自己再算，④ 定；这里两种都不挡。

### D2 队列里递什么

```rust
pub enum Change {
    /// 一列的数据到了。
    Load((i32, i32), Arc<Column>),
    /// 改了方块。rev 是第几次改动；cols 是内容变了的列的新数据（含挖开后放了矿的邻居）；blocks 是真的变了的格子。
    Blocks { rev: u64, cols: Vec<((i32, i32), Arc<Column>)>, blocks: Vec<([i32; 3], BlockId)> },
    /// 这一列卸了。
    Unload((i32, i32)),
}
pub struct Lit { pub col: (i32, i32), pub rev: u64, pub light: Arc<ColumnLight> }
```

对应原版的 `LEVEL_CHUNK_WITH_LIGHT`、`BLOCK_UPDATE`／`SECTION_BLOCKS_UPDATE`、`FORGET_LEVEL_CHUNK`、`LIGHT_UPDATE`。同进程时 `cols` 里的 `Arc` 直接换掉网格那一半手里的；以后走线路时没有 `cols`，客户端照 `blocks` 自己改（`Mesher::apply` 两种都认：`cols` 里没有的列照 `blocks` 改）。

"要重算光照的列""要重建的区段"不放进队列：两边各自从 `blocks` 算（改到的列和周围 8 列；改到的区段和贴着的邻居），算法和原来一样。

### D3 改动序号分开

原来一个 `epoch` 管三件事：`set_blocks`、`remesh()`、`hide()` 都加它，在途的光照、网格任务比列的 `dirty` 旧就作废。拆开后：

- 数据那一半有 `rev`，每次真的改了方块加一，随 `Change::Blocks` 出去。
- `Lights` 每列记 `dirty`＝最近一次影响它的 `rev`，在途任务比它旧就重算；结果带着算的时候的 `rev`。
- `Mesher` 自己有 `epoch`：收到 `Blocks`、`remesh()`、`hide()` 各加一，管网格任务作废。扣着的网格记的是 `rev`，等相关列收到的光照 `rev` 不比它小（或 100 毫秒）才放。

光照结果 `rev > 0` 的进 `urgent`，否则进 `events`，和原来 `epoch > 0` 一样。

### D4 一帧里的先后

`Streamer::update`：数据那一半收生成结果、补生成 → 队列递给 `Lights` 和 `Mesher` → `Lights` 收结果、补光照 → 结果递给 `Mesher` → `Mesher` 收网格、放扣着的、补网格。和原来一帧里"先收结果，再按距离补任务"的先后一致：这一帧到的列，这一帧就能派光照和网格。

`Streamer::set_blocks`：数据那一半改 → `Lights` 标脏并派任务 → `Mesher` 当场重建。光照任务先派出去，和原来一样在重建网格的同时算。

和原来不一样的两处（都只是任务什么时候派，不影响结果）：

- 原来生成和网格的名额都满了就整个循环停，光照也跟着不派；现在光照只看自己的名额。
- 原来光照按"先铺前方"的次序派；现在按离中心的远近。窗口只有 16×16 列。

### D5 网格那一半什么时候丢一列

只在收到 `Unload` 时丢，自己不按距离卸：以后服务端说了算（`FORGET_LEVEL_CHUNK`）。数据那一半只对有数据的列发 `Unload`。

### D6 多出来的复制

网格那一半一直留着每列的 `Arc<Column>`，所以数据那一半 `Arc::make_mut` 时每次改动的第一格都要复制列的外壳（128 个 `Option<Arc>`）和被改的区段（最多 8 KB）；一次 `set_blocks` 里同一列后面的格子不再复制。原来只有邻域还被在途任务拿着时才复制。量一次改一格的耗时写进 `bench.md`。

### D7 `Streamer` 留作薄壳

`pub struct Streamer { pub store: ChunkStore, pub lights: Lights, pub mesh: Mesher }`，原有方法转给对应的那一块。原来的公开字段去掉，调用方写 `streamer.store.dirty_regions`、`streamer.mesh.events`。④ 把 `store`、`lights` 搬进服务端对象时，这个壳就是内嵌模式下"两端接在一起"的那一段，改成走通道。

各方法归谁（联机甲搬 `session.rs`、`save.rs` 时照这张表）：

| 归 `ChunkStore` | 归 `Lights` | 归 `Mesher` |
|---|---|---|
| `terrain` `height` `edits` `load_edits` `far_tops` `set_block(s)` `set_forced` `block` `column` `column_loaded` `edit_top` `roof` `nests` `biomes` `is_biome` `climate` `growing`；字段 `dirty_regions` `generated` `top_changes` `touched` `changed` `out` | `light_at` `lights`；字段 `out` | `remesh` `hide` `settled` `meshed`；字段 `events` `urgent`（也有自己的 `block` `column` `light_at`，读的是自己那一份） |

`update`、`set_view` 三块各有一个，壳一起调。

## Risks / Trade-offs

- 光照窗口跟的是相机所在的列。④ 以后服务端按玩家位置算、客户端按相机取，边上可能差一列 → 那时把服务端的窗口放大一圈或按加载范围算，记进 `debt.md`。
- `Lights` 现在只有一个中心 → 多个玩家时每人一个窗口或合并，`multi-player` 做。
- 多一次列外壳的复制 → D6，量过再说。

## Migration Plan

不改存档。回退就是回退这一个合并。

## Open Questions

（无）
