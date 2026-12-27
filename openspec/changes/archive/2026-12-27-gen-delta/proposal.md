## Why

进服、飞行时服务器把每一列整个发给客户端。`gen-handshake` 以后，客户端手里可以有和服务器一样的地形：没人动过的列不用发内容，动过的只要发改动。`计划.md`「6. 联机」的加速就是这个。

## What Changes

- 新包 `rust_mc:level_chunk_delta`（下行）：这一列和生成结果不同的格子，加整列的哈希。只发给地形已经建好的玩家；别人照旧收整列。
- 客户端在后台自己生成这一列，放上改动，核对哈希，对得上才放进世界。
- 新包 `rust_mc:level_chunk_wanted`（上行）：对不上，要整列。服务器改发整列。对不上几列以后，这名玩家以后都收整列。
- 命令改过群系的列、用别的地物名单生成的列、改动多到不划算的列，照旧发整列。

和 `计划.md` 不同的两处，先改文档再写代码：

- 哈希每列一个，不是每段一个，对不上退回整列。指纹已经核对过，对不上只会是程序有错，分到段省不下什么，每列还要多带一百多字节。
- 收过的段缓存到本地磁盘这一步不在这里做。

画面和玩法不变。协议版本加一。

## Capabilities

### New Capabilities

- `gen-delta`：区块只发改动，客户端自己生成其余的。

### Modified Capabilities

（无。`chunk-sync` 的要求照旧：客户端手里的列和服务端每一格相同。）

## Impact

- `crates/world`（`wire/delta.rs` 新、`chunks.rs`）、`crates/protocol`（`game/chunk.rs`）、`crates/server`（`sync/chunk.rs`、`level_server.rs`）、`crates/client`（`replica/chunk.rs`、`replica/generator.rs`、`replica/block_entity.rs`）。
- 不加第三方包，存档格式不变。
