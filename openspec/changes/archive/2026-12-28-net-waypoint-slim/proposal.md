# 提案：net-waypoint-slim

## Why

100 个人挤在一起走时，每人每秒收 480 个 `waypoint` 包，内容 22.1 KB，加上估的帧头约 4 KB，占这个场面总量的三分之一（`crowd_bench`，QUIC 合计 71.5 KB/s，WebSocket 67.4 KB/s）。多久发一次、发给谁是照原版的：别人每走进一个新的方块就告诉他。但是一个包 46 字节，每次都重写 UUID 和图标，真正变的只有挪了哪一格。

我们的协议是自己的（用户定的，不兼容原版协议），换个短的写法，玩家看到的完全不变。用户要求在不拿手感换的前提下一直压带宽。

## What Changes

- 开始跟踪一个路标时多带一个小编号；之后它在哪变了，只写编号和挪了多少，挪到相邻的方块一共 2 字节。
- 同一刻里所有变了的路标并成一个包 `rmc:waypoint_moves`。
- 什么时候发、发给谁、客户端手里最后是什么，都不变。
- 协议版本加一。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `net-view`：加一条需求「路标的移动写得短」。

## Impact

`crates/protocol/src/game/scoreboard.rs`、`crates/server/src/sync/waypoint.rs`、`crates/client/src/replica/waypoint.rs`；`crowd_bench` 把定位栏单独列一类。模组接口里没有路标的包，不受影响。
