# 提案

## Why

专用服务器的 `spawn-protection`、`allow-flight`、`rate-limit` 三项读进来就没有人用，改了不起作用。聊天和命令也没有刷屏限制，一个地址能占满全部名额（联机剩下的第 24、25 条）。

## What Changes

- 三项配置照原版 26.3 起作用：出生点附近只有管理员能动；没有许可浮在空中太久的踢出；每秒发包太多的踢出。`max-tick-time` 由第 30 条那个变更做。
- 加原版的 `chat-spam-threshold-seconds`、`command-spam-threshold-seconds`，默认 10 秒，刷屏的踢出。创造模式一直往外丢东西的，超过的不理。
- 加 `rmc-max-connections-per-ip`：一个地址最多几条连接，默认 0 = 不限。原版没有这一项。
- 单人和局域网不变：照原版，这几项只有专用服务器有。例外是丢东西那条，原版单人也有：创造模式一口气往外丢 74 次以后，每秒只能再丢一次。

## Capabilities

### New Capabilities
- `server-limits`: 专用服务器对玩家的限制：出生点保护、浮空、发包速率、刷屏、每个地址的连接数。

### Modified Capabilities
- `dedicated-server`: 「坏网络上的聊天不丢不乱」一口气发 20 句，照原版会当成刷屏踢掉，场景加上前提：刷屏限制关着。要求收全、不乱的部分不变。

## Impact

`crates/server`（配置、主循环、收聊天和命令）、`crates/game`（动手之前的检查、走路）、`crates/net`（握手时的名额）。协议不变，存档不变。默认配置下玩家能感觉到的：有管理员的服务器上，出生点 16 格以内别人不能动方块；浮空 4 秒会被踢；一直刷屏会被踢。都和原版一样。
