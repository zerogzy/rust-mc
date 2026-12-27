# 总验收走坏线路、用 Java 模组的方块（acceptance-rough）

## Why

总验收全在本机回环上跑，延迟和丢包下能不能玩没有真客户端验过；`mods` 两轮只证明装得上、进得去，没有用过一个 Java 模组的方块。

## What Changes

- 总验收加 `quic-bad`、`ws-bad` 两轮：客户端和服务器中间隔一个中继，单程 50 毫秒、抖动 10 毫秒、丢 2%，各项和 `quic`、`ws` 一样。
- `mods`、`mods-ws` 加一项：一个人放 Java 模组的活板门，另一个人打开它。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `net-acceptance`：加两轮、一项。

## Impact

`server/src/bin/net_acceptance.rs`、`client/src/accept_play.rs`（状态里多一个 `open`）。中继用 `net::netsim` 现成的。
