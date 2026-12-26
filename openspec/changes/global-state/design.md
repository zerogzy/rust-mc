# 设计

## Context

清单第 6.1 节列了九处，写清单以后代码搬过几次，现在是：

| 全局量 | 谁写 | 谁读 | 这次 |
|---|---|---|---|
| `client/hooks.rs HOOKS` | 启动时一次 | 两端 | 留着（D5） |
| `world/mesh.rs SKINS`、`SKIN_N` | `sim` 的穿墙接线器 | 网格任务（后台线程） | D2 |
| `sim/tech/conveyor.rs HANDLED` | `sim` | `sim` | D1 |
| `sim/backpack.rs LOOKS` | `sim`、`game` | 画面；掉落物会不会消失 | D1、D3 |
| `sim/backpack.rs COLORS` | 两端 | 两端 | 留给 `net-id-tables` |
| `gui PACKS`、`NOW`、`BITE`、`PULL` | 客户端，从 `Game` 抄 | 画面 | D3 |
| `home/cc.rs LOOKS` | 客户端，从 `Ticked` 抄 | 画面 | D3 |
| `world/visual.rs FRAME` | 客户端 | 画面 | D3 |
| `game/pack_work.rs LAST`（线程内） | `game` | `game` | D1 |

## Goals / Non-Goals

**Goals:** 模拟一侧不写画面读的全局量；一个世界、一个玩家的状态不和别的共用。

**Non-Goals:** 把数据改成走包；换线程；第 6.2 节的编号表、第 6.3 节只管画面的缓存。

## Decisions

### D1 归世界、归玩家的

- `HANDLED` 改成 `Level` 的字段，照旧按刻清。
- 背包外观改成 `Level::pack_looks`，下标和 `Level::backpacks` 一样。`backpack::look(tag)` 改成 `Level::pack_look(tag)`。
- `LAST` 放进 `pack_work::Work`。`Work` 已经是每人一份，在 `Someone` 里跟着换。

### D2 穿墙接线器的外观

`Level::covers` 记着哪一格画成什么，变了的排进 `Level::cover_changes`。调用方每次收区块变化之前取走，交给 `Mesher::cover`。`Mesher` 自己留一份；派网格任务时只把这一列附近的几格带给任务，没有时不分配。

次序要紧：外观要在同一批方块变化之前交到，不然这一格会先按接线器的方块出一次网格。外观单独变时，那一格的区段重做。

没选"网格任务读方块实体"：`world` 不认识方块实体。没选"换成被穿过的方块"：准星、碰撞和拆的时候都要认出它是接线器。

### D3 画物品要看的

新文件 `client/src/item_view.rs`：

```rust
pub struct ItemView {
    pub packs: Vec<Vec<Slot>>,
    pub backpacks: Vec<Look>,
    pub pocket: Vec<(u32, u8)>,
    pub bite: u32,
    pub pull: u8,
    pub now: u64,
    pub frames: Frames,
}
```

放在 `Replica::items`。每刻走完由一个函数从 `Game` 和 `Ticked` 抄过来（和现在抄全局量的地方一样），以后 `net-inventory` 改成由包更新，画的一侧不用再动。袋子只增不改，照旧只抄新的。

`blockitem::paint`、`gui::oily`、`gui::kg_rec`、`Visuals::item` 这些多一个参数。`Gui` 里另留一份，因为画界面时借不到副本；抄的时候一起更新。

没选 `thread_local!`：换了渲染线程以后还是要改。

### D4 守住

一条测试扫 `crates/{world,sim,game,server,client}/src` 里不是测试的代码，找类型里带 `Mutex`、`RwLock`、`Atomic`、`Cell`、`Swap` 的 `static` 和 `thread_local!`。不在名单里的就失败。名单每一条写明为什么不要紧：启动后不变的、缓存、只增的编号表、只有画面一侧用的。

### D5 `HOOKS`

`Hooks` 装好以后只读，世界拿的是它的 `Arc`（`Level::hooks`）。模组自己的状态在处理器里，要能在两个线程上调，这由 `Send + Sync` 保证。消息队列（`payload_queue`）是客户端往服务端送，带锁，换线程以后还能用。

## Risks / Trade-offs

- 画物品的调用点有六十多处，多传一个参数。编译器会逐个指出来，不会漏。
- 和 `entity-sync` 都改 `camera.rs`、`main.rs`、`things.rs`。它先合回，轮到时由这边解。
