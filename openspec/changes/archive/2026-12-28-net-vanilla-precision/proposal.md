# 提案：net-vanilla-precision

## Why

`net-compact` 让移动只发差，但坐标的差按 f64 的位写，一个常常要六七个字节，头朝哪还单独占一个包。原版把位置取整到 1/4096 格、朝向取整到 1/256 圈，一个坐标两个字节、一个角一个字节。

取整以后客户端的副本和服务端就不再完全相等。用户 2026-12-27 同意把"完全相等"放宽成"在原版线上精度以内相等"。

## What Changes

- 网络上，生物、玩家和其他由服务端报位置的实体，移动的差按原版的精度写：位置 1/4096 格，身体、俯仰、头的朝向 1/256 圈。误差不累积。
- 头朝哪并进移动的包，不再另发一个状态包。
- 单人走内存连接，不取整，照旧一位不差。
- 协议版本加一。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `interest-management`：位置的差按原版精度写；走着的牛改成在精度以内相等。
- `embedded-server`：丢包也不偏的那条，网络上在精度以内。
- `player-sync`：别的玩家的位置和朝向，网络上在精度以内。

## Impact

`crates/protocol/src/game/motion.rs`、`crates/server/src/sync/entity.rs`、`crates/client/src/replica/{mod,entity}.rs`。
