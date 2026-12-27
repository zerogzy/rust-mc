# 提案：mod-payloads

## Why

联机时开枪到不了服务端：枪的开火、装弹、扔手雷、换模式没有上行包（地形 2026-12-27 06:58 报的缺口）。模组接口里的 `play_to_server` 也只在单进程里送，没有编码，联机时一样到不了，而且没有服务端发给客户端的方向。规划会话 07:38 定：做成引擎的通用办法，不只给枪。

## What Changes

- 模组接口的消息登记照 NeoForge `PayloadRegistrar` 补全：`play_to_server`、`play_to_client`、`play_bidirectional`，带版本，可以标成 `optional`；登记时给编解码。**BREAKING**（模组接口）：原来不带编解码的 `Registrar::play_to_server` 换成 `Registrar::payloads(版本).play_to_server(路径, 编解码, 处理器)`。
- 联机时用原版的 `custom_payload` 包送，两个方向都行；协商、版本不对断开用协议层现成的。单进程里照旧不编码、不走网络。
- 服务端把收到的消息和挖、放、换格子排在同一条队里，按到的先后办。
- 枪的动作是第一个用它的：`pointblank:gun_act`，开火带着画面上显示的时刻。

## Capabilities

### Modified Capabilities

- `mod-payloads`：登记带编解码、版本，多两个方向，联机时走包。

## Impact

`crates/sim/src/hooks/payload.rs`、`crates/protocol/src/payload.rs`、`crates/server/src/{payloads,level_server,lan}.rs`、`crates/client/src/{replica,guns,multiplayer}`。协议版本加一（合车人定）。

不做：`jvmbridge` 里的 `PayloadRegistrar` 空壳（记 debt）；配置阶段的消息；弹药的本地预测。
