# net-acceptance

## Why

联机引擎由几个会话分头做，最后要一起过一次验收：一个专用服务器进程、两个客户端进程，QUIC 和 WebSocket 各一遍。先把验收写成能自动跑的，每块合回时就能看出自己那一项通没通，不用等到最后才发现接不上。

## What Changes

- 新程序 `net_acceptance`（`crates/server/src/bin/`）：起真的 `server`、`client` 进程，逐项核对，没人看着也能跑，结果写在输出和退出码里。
- 客户端多一个试玩视图 `--ui-test accept:<名字>`：听标准输入的指令，走玩家的输入那条路，回现在的样子。
- 还没做到的项列在程序的 `PENDING` 里，标着由哪个变更补上。

## Capabilities

### New Capabilities

- `net-acceptance`: 联机总验收有哪些项、怎么算过。

### Modified Capabilities

无。

## Impact

- `crates/server/src/bin/net_acceptance.rs`、`crates/client/src/accept_play.rs`；`Multiplayer` 多一个没登录时用的名字，正常玩时不填。
- 不改玩家看得到的行为。
- 它要显卡，不进 CI；归端到端那一档，由主代理在本机跑。
