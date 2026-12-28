# 总验收加长时间在线的两轮（net-acceptance-long）

## Why

总验收现在每轮只有两个人、几分钟，都站在出生点附近。人多一点、待得久、走远再回来时，画面和服务器会不会慢慢对不上，内存会不会一直涨，没有真客户端验过。

## What Changes

- 总验收加 `long`（QUIC）、`long-ws`（WebSocket）两轮：一个专用服务器、三个客户端，一起待二十分钟以上，一直说话、放和挖方块、开箱子、有动物生成和走动，定时拿每个人画面里的东西和服务器的比。
- 中途一个人走出视距 300 格以外，别人趁他不在改一格，他走回来；另一个人退出再进来。
- 记服务器进程的内存，开头、中间、结尾各报一次，后半段一直涨就算没过。
- 这两轮很长，不写轮次时不跑，要点名。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `net-acceptance`：加两轮。

## Impact

`server/src/bin/net_acceptance.rs`；`client/src/accept_play.rs` 的 `state` 多几项（画面里的动物和掉落物、手里有几列区块、背包）。玩家看得到的行为不变。
