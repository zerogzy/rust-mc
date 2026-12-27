## Why

联机时 `/tick` 只改了服务器上的一个数：客户端不知道，照每秒 20 刻走；专用服务器自己的循环也没照刻速，`tick rate 100`、`tick rate 5`、`tick sprint` 都看不出作用，冲刺结束的那句话也没人说。

## What Changes

- 专用服务器照刻速走：低于 20 时一刻拉长；高于 20 或冲刺时在两刻之间补跑只有世界的刻，和单人同一段代码。冲刺结束的话写进日志、告诉在线的管理员。自动存盘的间隔照刻速算（还是约 5 分钟）。
- 服务端发 `ticking_state`、`ticking_step`，进来时就发一遍；客户端照着放慢、停住世界的刻数和天气。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `commands-world-rules`：加一条联机时的刻速。

## Impact

- `game/src/step.rs`、`server/src/dedicated.rs`、`dedicated/level.rs`、`sync/level.rs`、`client/src/tick_rate.rs`、`replica/`。包早就登记了，协议版本不变。
