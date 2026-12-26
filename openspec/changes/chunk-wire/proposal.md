## Why

用户 2026-12-26 定了发区块的走法：服务器整列下发打底（`计划.md`「6. 联机」）。这件事分两半：一列怎么变成字节再变回来、按什么次序和快慢发，是独立的逻辑；接进 `server::Server` 和客户端的副本，要等联机甲的 `embedded-server`。这个变更做前一半，后一半是接着的 `chunk-sync`。

量过的数（留言板 12-26 09:07）：一列不带光照平均 8.3 KB，lz4 压到 1.8 KB；编码约 100 微秒、压缩 5 微秒；群系现算要 715 微秒，所以要跟着列存下来。

## What Changes

- 一列带着自己的群系（生成时本来就算好了，留下来）；查群系、气候改从列里读。
- 新模块 `world::wire`：一列编成字节、从字节还原。格式照原版 `LevelChunkSection.write` 的分法（每段方块和群系各一个调色板），编号写两端对好的"线上编号"。
- 方块状态和群系的名字表：连上时服务器给一份，客户端换算成自己的编号；两端一样时不用换算。
- 还没放出来的矿和地物，编码之前全部定下来，客户端收到的就是最终的样子。
- 一列的包只编码、压缩一次，发给所有人；登记成"已经压过"，传输层不再压。内存连接直接递 `Arc<Column>`，不编码。
- 按视距发的三样逻辑，照原版：哪些列看得见（`ChunkTrackingView`）、成批和限速（`PlayerChunkSender`）、客户端估算每刻吃几列（`ChunkBatchSizeCalculator`）。
- 一刻里的方块改动按区段攒成包（一格用 `block_update`，多格用 `section_blocks_update`，和整列分开走，不排在大区块后面）。

这个变更还不接进游戏，玩家看不到变化。

## Capabilities

### New Capabilities

- `chunk-wire`：一列区块怎么上线路、怎么还原，按什么次序和快慢发给一个玩家。

### Modified Capabilities

（无）

## Impact

- `crates/world`：`Column` 加 `biomes`；新模块 `wire/`；`chunks.rs` 的 `climate`、`is_biome` 从列里读。依赖加 `lz4_flex`（`net` 已经在用同一版）。
- `crates/protocol`：`game/chunk.rs` 的区块包改成可以带着现成的对象，加名字表的包。
- 不改存档格式：群系不存盘，读档时重新生成。
