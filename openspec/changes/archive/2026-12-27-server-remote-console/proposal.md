# 远程控制台、查询协议、看门狗

## Why

公开的服务器要能远程管、要能被服务器列表网站查到、卡死了要能自己退出让脚本重开。`max-tick-time` 读了没有用上，另外两样没有做（联机剩下的 第 24、30 条）。列表里的说明、图标、人数两端早就有了，这次不动。

## What Changes

- 远程控制台（RCON）：`enable-rcon`、`rcon.port`、`rcon.password`、`broadcast-rcon-to-ops`，命令以 `Rcon` 的名义执行。
- 查询协议（GS4）：`enable-query`、`query.port`。
- 看门狗：一刻超过 `max-tick-time` 就写报告、以退出码 1 结束程序。
- 命令引擎：控制台来源多一种 `Rcon`。

和原版不同的：

- `query.port` 不写时是 25566，原版是 25565。原版的游戏端口是 TCP，查询是 UDP，能共用；这里 25565 的 UDP 给了 QUIC。**等用户定。**
- 远程控制台按长度切包，拆开的、连着的都认（原版断开）；最多 32 个连接，10 秒内没报对密码的断开。
- 两样都在服务器的每一刻里收发，不另起线程；卡住时查询也不答。
- 看门狗的报告没有各线程的调用栈，写的是卡在哪一段、控制台最后一条命令。

协议版本不变。

## Capabilities

### Modified Capabilities

- `dedicated-server`：加三个需求。

## Impact

`crates/server`、`crates/sim/src/commands`、`crates/game/src/command.rs`。没有新依赖。
