# player-state：本人的状态走包

## Why

联机时玩家自己的血量、饥饿、模式和能力、死亡、重生、击退都在服务器上算，客户端要收到才画得出来、动得起来。现在没有哪个包管这些，死亡界面和重生直接读写同进程的 `Game`。

## What Changes

- 服务端每刻比一遍每个玩家的状态，变了的发给本人：血量和饥饿、游戏模式、能力、黄心和氧气和冰冻和着火、效果、受伤时的红晃、击退、死亡、重生。
- 客户端死亡界面由包打开，点重生发包；聊天栏里的死亡消息由服务端说给所有人。
- 客户端能把收到的状态写进影子玩家，供联机用（接上由 `remote-world` 做）。
- 死亡消息里写玩家的名字，和原版一样；以前写的是“你”。
- 协议版本加一。

## Capabilities

### New Capabilities

- `player-state`：本人的状态怎样发、怎样收，死亡界面和重生怎样走包。

### Modified Capabilities

无。

## Impact

- `protocol`：三个自己的包 `rmc:player_body`、`rmc:player_effects`、`rmc:player_motion`。
- `sim`、`game`：击退的地方记数。
- `server`：`sync/own.rs`，上行多两种请求。
- `client`：`replica/own.rs`，死亡界面和重生。
- 经验等 `commands-experience` 进 main 后接。
