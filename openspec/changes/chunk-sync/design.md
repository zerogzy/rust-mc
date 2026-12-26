# 设计

## D1 服务端的入口

`Server::send_chunks(&mut self, store: &mut ChunkStore, at: &dyn Fn(&ServerPlayer) -> Option<View>)`，每刻走完、`Server::send` 之后调一次。`at` 给出一个玩家在哪一列、视距多少；None = 不发给他。`Game` 现在只有一个玩家，几个玩家各在哪由调用方答，`multi-player` 做完以后改成从 `Game` 读。

它取走 `store.out`。单人的 `Streamer` 也取这个队列，两者不同时用：这个变更里单人不调 `send_chunks`。

视距 = 调用方给的和客户端报的（`ClientInformation`）取小的，由调用方算好放进 `View`。

## D2 编好的列

`Server` 里一份 `Chunks`，所有玩家共用：列 → 编好的 `ChunkBody`，加上"开始编以后又改过的格子"。

- 有玩家等着、数据到了、还没编的列，由近到远交给任务池编；同时在编的有上限（线程数的 4 倍）。逻辑线程和网络线程都不编码。
- 编好以后列又改了：不作废，把改过的格子记在旁边。发这一列时，先发编好的整列，再把记着的格子当普通改动发给他。客户端按编号知道它们比整列新。这样一直在变的列（流水、红石）也发得出去。
- 记着的格子超过 512 格，下次要发时重编。
- 列从数据那一半卸掉时丢掉。

## D3 每个玩家

`Seen` 加一类 `chunk`：视野、`wire::Sender`。一刻里依次：

1. 第一次：发名字表（D4）。
2. 视野变了：发 `set_chunk_cache_center`、`set_chunk_cache_radius`；新看见的排上，不再看见的撤掉，发过的发 `forget_level_chunk`。
3. 这一刻的方块改动：只发给已经有那一列的（`Sender::sent`），每条记一次数。
4. 该补空批次就补（`Sender::mark_due`）。
5. 下一批整列：`chunk_batch_start { seq }`、各列、`chunk_batch_finished`；然后是 D2 里记着的格子。

列从数据那一半卸了、人还看得见（刚好在边上）：撤掉，重新排上。

上行的 `chunk_batch_received` 在 `Server::receive` 里交给 `Sender::acknowledged`。它报的数不可信，`Sender` 自己限在 0.01 到 64。没发过那么多批却来确认，多出来的不起作用。

数据那一半的加载范围（`ChunkStore` 现在只有一个中心）由调用方管；没加载的列一直等着。

## D4 名字表

新包 `rust_mc:level_names { min_y, height, names }`，走 `Chunk` 通道，`names` 是 `Names::encode` 再 lz4，标成已经压过。和整列同一条通道，所以一定比第一列先到。

不放在配置阶段：那里的钩子不能报错，而且换世界时群系会变，要重发。

客户端收到以后建换算表；高度不合法、缺方块、属性对不上都断开，原因里写明。先收到整列、没收到名字表也是协议错误。

## D5 客户端

`client/src/replica/chunk.rs` 的 `Chunks`：名字换算表、`Inbox`、`BatchPace`、手里的列和各列的气候，`out: Vec<Change>`。

- `Change` 和数据那一半出的是同一种，网格（`Mesher::apply`）和光照（`Lights::apply`，它从 `Chunks` 读列）不改就能用。`Blocks` 带上改完的列，网格不用自己再拷一份改。
- 收到的列换掉手里已有的那份时发 `Load`，网格那一半本来就认"没卸就又来了一份"。
- 还原在收包的线程上做：一列 40～70 微秒，客户端报的快慢（一刻最多 7 毫秒）就是照这个量的。
- 一批收完，确认由 `Replica` 交给连接发出去（`Replica` 自己不拿连接）。
- 出错时记下原因，由拿着连接的那一层断开。

## D6 群系改了

`Terrain::biome_version` 变了：和上次比，内容换过的列丢掉编好的，已经有它的玩家重新排上（不先撤，免得闪一下）。列还没重发时的方块改动不发，重发时带上。
