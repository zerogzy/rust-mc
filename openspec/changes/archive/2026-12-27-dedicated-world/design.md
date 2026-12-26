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

`server::world::StoreEdit { store, lights }` 实现 `sim::Blocks` 和 `game::access::EditWorld`，和客户端的 `WorldEdit` 对应，区别只在没有远景，`ceiling` 用默认的"不知道"。仓库按圆加载，玩家的视野是圆角的方，所以仓库的视距比 `view-distance` 多 1，角上的列才有。专用服务器自己算光照（`sim` 刷怪、作物要读），不发给客户端。

### D3 模组

`DedicatedServer::start` 多收一个 `World` 设置：事件总线、官方 jar、线程池。库不依赖 `modlist`；`server` 程序在 `main.rs` 里建好总线传进来，和客户端启动时同一套（`modlist::start_with`）。`modlist` 只依赖 `sim`、`modapi`，不带图形。两端模组不一样时照旧由名字表那一步断开（chunk-sync D4）。

### D4 一刻的次序

`DedicatedServer::tick`：收包和登录 → 进来的人 `world::join`、离开的人 `world::leave` → 执行命令 → `Game::tick_all` → `ChunkStore::update_all`（每个人一个中心）→ `Server::send`、`send_chunks` → 自动存档。没有人时照 `pause-when-empty-seconds` 停刻，区块不加载，命令和控制台照常。

位置、模式、物品都在 `Game` 里，不存两份。`Server::players` 加一项"在 `Game` 里的编号"，发什么、替谁执行都按它。`State::online` 留着（连接、名字、编号、最后一次动作）：登录检查、状态、名单命令要看谁在线，那时 `Server` 正被借着。两份都只由进出的事件改。

还没落脚的人（脚下的列没加载、重生点没找好）那一刻跳过，别人和世界照走：`Game::waits`，专用服务器打开。单人照旧由客户端等，等到了才走刻。

### D5 `server.properties` 里和世界有关的

`level-name`（目录名）、`level-seed`、`level-type`、`generator-settings`、`gamemode`、`force-gamemode`、`difficulty`、`view-distance`、`simulation-distance`、`pause-when-empty-seconds`。`spawn-protection` 要等玩家的挖放发得上来（`remote-world`）。难度和新玩家的默认模式每次开服照配置，同原版。种子的算法照 `WorldOptions.parseSeed`：是数字就用它，不是就用字符串的哈希，空的随机。已经有存档时种子和类型以存档为准，照原版。

### D6 命令

引擎换成 `game.cmd.engine`，用 `Game` 自己的宿主，名单和连接作为 `ServerHost` 参数传进去；删掉 `Engine` 的空世界和 `WITHOUT_WORLD`。聊天、命令、补全由 `Server::requests_on` 办，单人和专用服务器同一份：换上发命令的那个人再执行。命令执行时 `Game` 和名单各借着一半，所以改权限（`Someone::op`）、存世界留到这一批命令执行完马上做。

`Host::message` 只给执行的那个人，加一个 `Host::broadcast` 给在线的每个人（`say`、`random roll`、进度），也进日志。控制台没有聊天栏，给它的话并进反馈。

由服务器写成字的（控制台、日志、`say`）要语言表：`server` 程序读官方的 `en_us`、`zh_cn` 传进来，没有官方文件时显示语言键。

### D7 局域网来客

来客这次还不进 `Game`，命令照旧拦着：他们现在只看得到「已连上」页，进了世界也没有画面。放到 `remote-world` 里和画面一起做。

## Risks

- 别的线也在改 `save.rs` → 搬动排在第 (2)、(3) 趟合回之后，搬之前在留言板说时间；`git mv` 之后别人合 main 时 git 认得出改名。
- 专用服务器没有房主，`session::open`、`save` 假定 0 号位是房主 → `world.json` 不写 `singleplayer_uuid`，`Game` 的 0 号位 `present = false`（multi-player 已经支持）。
- 主线程上同时推进世界、收发包，人多时一刻超过 50 毫秒 → 量 1、10 个人时一刻多久，写进 `bench.md`。
