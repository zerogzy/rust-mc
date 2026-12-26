# Design

## Context

- 世界的数据一半是 `world::chunks::ChunkStore`（生成、改动、要存的区域），光照是 `world::lights::Lights`；两样都不带图形。`Game::tick_all(w, hosts)` 推进一刻，`Server::send_chunks(store, at)` 发区块（chunk-sync D1）。
- 打开和保存世界在 `client/src/session.rs`、`save.rs`、`save/players.rs`，碰到客户端的只有：`Controller`（用的是里面的 `game`）、`NewWorld`（菜单的结构）、`Options`、`WorldEdit`（包着 `Streamer` 和 `LodStreamer`）、`crate::paths`。
- `dedicated.rs` 的 `State` 自己管在线的人（`Online`），命令引擎跑在一个空世界上（`Engine`、`Seen`），`WITHOUT_WORLD` 以外的命令不执行。

## Goals / Non-Goals

**Goals:** 一个进程的专用服务器有真的世界；单人和专用服务器走同一份打开、保存代码；单人逐刻不变。

**Non-Goals:** 见 proposal.md「不在这里」。服务端移到自己的线程归联机甲的 `server-thread`。

## Decisions

### D1 搬到哪、怎么切开

搬进 `crates/server/src/world/`：`save.rs`、`save/players.rs` 原样搬；`session.rs` 切成两半。

- `server::world`：建地形、`Level`、命令引擎、生物、掉落物，读写存档，进出玩家。拿 `&mut Game` 和 `&mut ChunkStore`，不认识 `Controller`、`Streamer`。
- 留在 `client/src/session.rs`：`Streamer`、`LodStreamer`、镜头、`Options`、跑分和 `--start` 的摆放，调上面那一半。

没有放进 `game`：`game` 不依赖 `protocol`，存档要用 `protocol::Uuid`；它也不该管文件。

`crate::paths::jar()` 换成参数：官方 jar 的位置由调用方给。

移动文件单独一个提交，不改内容，只改引用的路径。

### D2 服务端的世界视图

`server::world::StoreEdit { store, lights }` 实现 `sim::Blocks` 和 `game::access::EditWorld`，和客户端的 `WorldEdit` 对应，区别只在没有远景：`ceiling` 用地形的高度加改动。专用服务器自己算光照（`sim` 刷怪、作物要读），不发给客户端。

### D3 模组

`DedicatedServer::start` 多收一个 `World` 设置：事件总线、官方 jar、线程池。库不依赖 `modlist`；`server` 程序在 `main.rs` 里建好总线传进来，和客户端启动时同一套（`modlist::start_with`）。`modlist` 只依赖 `sim`、`modapi`，不带图形。两端模组不一样时照旧由名字表那一步断开（chunk-sync D4）。

### D4 一刻的次序

`DedicatedServer::tick`：收包和登录 → 进来的人 `world::join`、离开的人 `world::leave` → 执行命令 → `Game::tick_all` → `ChunkStore::update_all`（每个人一个中心）→ `Server::send`、`send_chunks` → 自动存档。没有人时照 `pause-when-empty-seconds` 停刻，区块不加载，命令和控制台照常。

`Online` 里和连接有关的（延迟、最后一次动作、皮肤）留着，按连接找到 `Game` 里的编号；位置、模式、物品都在 `Game` 里，不存两份。`Server` 和 `DedicatedServer` 各有一份连接表，合成一份：专用服务器用 `Server` 的 `players`。

### D5 `server.properties` 里和世界有关的

`level-name`（目录名）、`level-seed`、`level-type`、`generator-settings`、`gamemode`、`force-gamemode`、`difficulty`、`view-distance`、`simulation-distance`、`spawn-protection`、`pause-when-empty-seconds`。种子的算法照 `WorldOptions.parseSeed`：是数字就用它，不是就用字符串的哈希，空的随机。已经有存档时种子和类型以存档为准，照原版。

### D6 命令

引擎换成 `game.cmd.engine`，`dedicated/commands.rs` 的 `Seen` 改成包着 `Game` 的宿主，再加上 `ServerHost`；删掉 `Engine` 里的空世界和 `WITHOUT_WORLD`。`op`、`deop` 时写 `Someone::op`，`Game::command_level` 就认得。

单人给来客实现 `ServerHost`：`is_published`、`is_owner`、`disconnect` 是真的，名单类的命令单人本来就没有注册。

### D7 来客有了身份

局域网来客和专用服务器的玩家走同一条路（`world::join`）。`Server::requests` 里来客的命令改成在他自己的身份下执行：`Game::as_player(编号, …)`，权限照「来客命令权限」。合进来时先拦住来客命令的那几行（open-to-lan 的 `debt.md`）删掉，守着它的场景改成：没给权限时不执行，给了权限时算他自己的。

## Risks

- 别的线也在改 `save.rs` → 搬动排在第 (2)、(3) 趟合回之后，搬之前在留言板说时间；`git mv` 之后别人合 main 时 git 认得出改名。
- 专用服务器没有房主，`session::open`、`save` 假定 0 号位是房主 → `world.json` 不写 `singleplayer_uuid`，`Game` 的 0 号位 `present = false`（multi-player 已经支持）。
- 主线程上同时推进世界、收发包，人多时一刻超过 50 毫秒 → 量 1、10 个人时一刻多久，写进 `bench.md`。
