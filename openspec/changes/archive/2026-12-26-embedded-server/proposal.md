# embedded-server：立服务端对象，时间和天气走内存通道

## Why

`game-tick` 之后，权威的一刻是 `Game::tick` 一个函数，但画面还直接读 `Game`。要联机，画面只能读"收到的东西"。这一步立服务端对象和客户端的副本，中间走 `crates/net` 的内存通道和 `crates/protocol` 的登录、配置、游戏三个阶段，先接最简单的一类（时间、天气），把样子定下来，后面几批（方块和区块、生物和掉落物、背包和容器、声音粒子、命令）和联机乙、丙照着接。

这是 `第六波范围.md`「联机甲」第 2 步的第一批。

## What Changes

- `crates/server` 里加 `Server` 管连接和玩家，一刻里收上行包、比出变化、发下行包。专用服务器（`dedicated.rs`）这次不动，由联机丙改成调它。
- 进世界时建一个只收内存连接的服务端，本地玩家连上去，当场走完登录和配置。
- `client` 加 `replica`：由收到的包更新的副本。渲染、环境声、光影包读的时间和天气改从副本取。
- 时间照 26.3：`set_time` 带时钟的时刻和走速，客户端自己往前走，对不上才重发，另每 20 刻发一次。天气照 26.3：雨、雷的强度变了发 `game_event`。
- 玩家看不到变化。

## Capabilities

### New Capabilities

- `embedded-server`：服务端对象、单人的内存连接、副本、时间和天气的同步。

## Impact

- `crates/server`：依赖加 `game`（都是工作区里的，没有新的外部依赖）。
- `crates/client`：依赖加 `server`、`protocol`；新目录 `src/replica/`；`camera.rs` 的 `frame`；`main.rs`、`ambient.rs`、`weather.rs` 读时间天气的地方。
- 存档、线上格式不变。
