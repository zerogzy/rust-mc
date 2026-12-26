# 看得见别的玩家

## Why

权威一侧已经能同时有几个玩家（`multi-player`），生物和掉落物也由包更新了（`entity-sync`），但没有人把别的玩家发出去：副本收到玩家那一类编号直接跳过。两个客户端连进同一个服务器，互相看不见。

## What Changes

- 服务端把每个玩家的位置、朝向、姿势、标志位、受伤和死亡、手里和身上的东西、是不是坐着、挥手，发给别的玩家。
- 客户端为每个别的玩家建一份副本，步幅、身体转向、披风、鞘翅由客户端照位置自己算（照原版 `RemotePlayer`），用现在第三人称画自己的那一套画出来，用他自己的皮肤。
- 头顶显示名字，距离和潜行的规则照原版。
- 单人里没有别的玩家，画面和性能不变。

不做：自己的血量、模式这些发给本人（`player-state`）；自己移动的上报和拉回（`prediction-move`）；按距离裁剪和隔几刻发一次（`interest-management`）；准星选中、打别的玩家（`prediction-blocks`）。

## Capabilities

### New Capabilities

- `player-sync`：别的玩家怎么发、副本怎么走、怎么画、名字什么时候显示。

### Modified Capabilities

无。

## Impact

- `crates/sim`：新 `player/shown.rs`；`player.rs` 抽出动作那一段给两边用。
- `crates/server`：新 `sync/player.rs`。
- `crates/client`：新 `replica/player.rs`、`people.rs`（画人和名字）；`main.rs` 每帧调一次。
- `crates/game`：数每人挥了几次手，`Game::people` 列出在场的人。
- 协议加几项状态编号，`PROTOCOL_VERSION` 加一。
