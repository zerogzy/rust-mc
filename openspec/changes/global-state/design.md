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
| `gui PACKS`、`NOW`、`BITE`、`PULL` | 客户端，从 `Game` 抄 | 画面 | 留着（D3） |
| `home/cc.rs LOOKS` | 客户端，从 `Ticked` 抄 | 画面 | 留着（D3） |
| `world/visual.rs FRAME` | 客户端 | 画面 | 留着（D3） |
| `game/pack_work.rs LAST`（线程内） | `game` | `game` | D1 |

## Goals / Non-Goals

**Goals:** 模拟一侧不写画面读的全局量；一个世界、一个玩家的状态不和别的共用。

**Non-Goals:** 把数据改成走包；换线程；第 6.2 节的编号表、第 6.3 节只管画面的缓存。

## Decisions

### D1 归世界、归玩家的

- `HANDLED` 改成 `Level` 的字段，照旧按刻清。
- 背包外观改成 `Level::pack_looks`，下标和 `Level::backpacks` 一样。`backpack::look(tag)` 改成 `Level::pack_look(tag)`，画面的见 D3。
- `LAST` 放进 `Interact::last_mined`。只有挖方块那里用它，`Interact` 已经是每人一份，在 `Someone` 里跟着换。

### D2 穿墙接线器的外观

哪一格换成画什么，记进 `Level::cover_changes`（同一格只留最后一次）。调用方每次收区块变化之前取走，交给 `Mesher::cover`。整张表只有 `Mesher` 有，世界里不留：画成什么能从方块实体算出来，读档时 `Level::adopt` 会重新报一遍。

派网格任务时，照正在动的方块（`hidden`）的做法，在交给任务的那份列数据里把这一格换掉，网格函数不用知道有这回事。只看这一列和往外一格，没有时不复制列。

次序要紧：外观要在同一批方块变化之前交到，不然这一格会先按接线器的方块出一次网格。外观总是和方块一起变，重做由方块变化引起；`cover` 只作废在途的整列任务。

没选"网格任务读方块实体"：`world` 不认识方块实体。没选"换成被穿过的方块"：准星、碰撞和拆的时候都要认出它是接线器。

### D3 画物品要看的

要紧的只有背包外观：原来模拟一侧写、画面直接读，联机的客户端又往同一张表里写服务器的编号。拆成三份：

- 世界的是 `Level::pack_looks`，发给别人的包从它写。
- 收到的是 `replica.items.looks`，照服务器的编号放，和 `packs` 一起。
- 画的时候读 `gui::pack_look`。每帧由客户端更新：单人抄世界的，联机抄收到的，和 `gui::PACKS` 在同一处。

`PACKS`、`NOW`、`BITE`、`PULL`、口袋电脑的 `LOOKS`、`FRAME` 已经只有客户端写、只有画面读，模拟一侧碰不到，搬了线程也不会读到走了一半的状态，所以留着，写进 D4 的名单。

原来打算把它们合成一个 `ItemView` 传给画物品的六十多处。那要等画面也分线程、或者一个进程里有两个客户端时才有用，现在不做。

### D4 守住

一条测试扫 `crates/{world,sim,game,server,client}/src` 里不是测试的代码，找类型里带 `Mutex`、`RwLock`、`Atomic`、`Cell`、`Swap` 的 `static` 和 `thread_local!`。不在名单里的就失败。名单每一条写明为什么不要紧：启动后不变的、缓存、只增的编号表、只有画面一侧用的。

### D5 `HOOKS`

`Hooks` 装好以后只读，世界拿的是它的 `Arc`（`Level::hooks`）。模组自己的状态在处理器里，要能在两个线程上调，这由 `Send + Sync` 保证。消息队列（`payload_queue`）是客户端往服务端送，带锁，换线程以后还能用。

## Risks / Trade-offs

- 背包外观每帧比一次整张表。背包几十个，一个几十字节，可以忽略。
