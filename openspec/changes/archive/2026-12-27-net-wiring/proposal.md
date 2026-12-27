## Why

`prediction-blocks`、`net-effects`、`net-id-tables`、`player-state`、`player-sync`、`net-inventory` 各做了一块，互相不依赖，但都要等 `remote-world` 的影子那一刻来调用。不接上，两个客户端进了同一个世界还是不能一起玩。

## What Changes

- 联机时手上的一刻走 `Predictor`：挖、放、打先在自己这边做，包当场发。
- 本人的血量、模式、效果写进影子；表现只照服务器发的放；物品的内容表照收到的显示；背包和容器的动作发上去。
- 准星指得着别的玩家，能打到人。以前没有人做。
- `net_acceptance` 去掉这些变更的 `PENDING`，读画面里别的玩家。

不做：轻松建造在联机时当平常的左右键；骑乘、睡觉的画面。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `remote-world`：加「和别人一起玩」。

## Impact

`client`：`camera.rs`、`interact.rs`、`replica/`、`main.rs`、`accept_play.rs`；`game`：`step.rs`、`interact.rs`；`server`：`sync/player.rs`、`net_acceptance`。单人不受影响：每一处都只在 `Controller::remote()` 时走。
