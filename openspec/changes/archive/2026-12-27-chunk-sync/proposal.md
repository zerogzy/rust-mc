## Why

`chunk-wire` 写好了一列怎么编码、按什么快慢发，还没有人用。要让连上服务器的客户端看得见世界，服务端得按每个玩家的位置发列、撤列、发方块改动，客户端得有一份只由包更新的区块。

## What Changes

- `server::Server` 每刻把区块数据那一半（`ChunkStore`）的变化发给网络上的玩家：由近到远成批发整列，走远了撤掉，方块改动按段发；在任务池里编码，一列只编一次，存着给所有人用。
- 进游戏后先发方块和群系的名字表，加上世界的高度。对不上时客户端断开，写明缺哪些方块。
- 客户端的副本多一类 `chunk`：收包、还原、应用改动、回确认，出来的变化和单人的一样，直接喂给现有的网格和光照。光照自己算。
- `/fillbiome` 改过群系的列重发给已经有它的玩家。

## 不做的

- 单人的主循环照旧直接用同进程的 `Streamer`，画面不变；改成读副本是接着的变更（`chunk-replica`），那时内存连接上递 `Arc<Column>`。
- 方块实体的数据；专用服务器进程接上真的世界（收口时和联机甲、丙一起做）。

## Capabilities

### New Capabilities

- `chunk-sync`：服务端按玩家位置把区块和方块改动发给网络上的玩家，客户端只由包得出同样的世界。

### Modified Capabilities

（无）

## Impact

- `crates/server`：`sync/chunk.rs`；`Server` 多一个入口。
- `crates/client`：`replica/chunk.rs`；`Replica` 多一个字段。
- `crates/protocol`：加一个包 `rust_mc:level_names`。
- `crates/world`：`wire::Sender` 能把一列重新排上。
