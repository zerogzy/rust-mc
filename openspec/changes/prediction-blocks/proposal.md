# 提案：prediction-blocks

## Why

用户 2026-12-27 04:02 定：联机 08:00 前做完。挖、放、右键现在只有本地直接调 `Game::act` 一条路，联机的客户端没有办法动方块；等服务端一个来回再变，手感也不对。

## What Changes

- 上行：开始挖、换面、放弃、挖完，松开右键，对着方块用、对着空气用、挥空、选取方块，服务端翻译成现有的动作来做，和别的动作排同一条队。
- 服务端照原版 `ServerPlayerGameMode` 核对挖掘：自己算进度，客户端说挖完时到 0.7 就认，没到就自己接着挖完；够不着的不理。
- 客户端照原版 `BlockStatePredictionHandler`：先改自己手里的方块，记下服务端说的是什么，等 `block_changed_ack` 确认，不一样就换回去。
- 新的包 `rmc:look`：右键方块之前先可靠地说一声朝向。移动包走不可靠通道，会丢会晚到，楼梯、活塞会放错方向。协议版本加一。
- 单人不变：还是当场做，不预测。

## Capabilities

### New Capabilities

- `block-prediction`：联机时挖、放方块的预测和核对。

### Modified Capabilities

无。

## Impact

`crates/protocol`、`crates/game/src/interact`、`crates/server/src/{play,chat,level_server}.rs`、`crates/server/src/sync/chunk.rs`、`crates/client/src/{interact,predict,replica/chunk}.rs`。打生物、右键生物的包用 `entity-sync` 的编号，那边进 main 以后在这个变更里接上。

和原版不一样的几处：

- 右键一次只发一个包（原版两只手各一个），两只手都由服务端在一次里处理，和引擎现在的做法一样；副手的包只确认，不再做一遍。
- 用掉的东西不改本地的物品栏，只在预测里记着，界面上少一个要等服务端说。
- 多一个 `rmc:look`。
