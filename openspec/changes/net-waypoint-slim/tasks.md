每组先写场景测试再写实现，测试过了一起提交；审查记录写进 `review.md`。冲刺期间照 `docs/冲刺.md`：自己审查一次，变异检查一处，单项测试和全量测试都在 GitHub CI 上跑（先推 `change/net-waypoint-slim-ci`），读本机文件的测试和总验收由合车的人在整车上跑一次。

## 1. 短的写法

- [x] 1.1 `protocol/src/game/scoreboard.rs`：`slot`、`WaypointStep`、`ClientboundWaypointMoves` 和例子（D1、D2）；协议版本。验证：`cargo test -p protocol`（往返、截短、改坏字节由 `samples` 带上）。
- [x] 1.2 场景测试：「和发整个路标时一样」「走一格有多长」「编号腾出来再用」「对不上的不理」放 `client/src/replica/waypoint.rs`，两端都在那里够得着。
- [x] 1.3 `server/src/sync/waypoint.rs`、`client/src/replica/waypoint.rs` 接上（D3、D4）。`server/tests/scenario/net_view.rs` 的「不变就不发」断言了旧的包，换成新包的一个移动，照旧要求恰好一个。验证：1.2 的四条，`net_view`、`scenario_net_view`、`scenario_player_experience`。
- [x] 1.4 `crowd_bench` 把定位栏单独列一类。
- [x] 1.5 变异检查一处：客户端按编号找改成按列表里的位置找，「编号腾出来再用」或「和发整个路标时一样」要败。推 `change/net-waypoint-slim-mut-ci`。结果：CI `52191549921` 两条都败。
- [x] 1.6 自查，写 `review.md`。

## 2. 量和收尾

- [x] 2.1 `crowd_bench quic|ws noseed 100 30 crowd` 各一次，用 CI 编的 exe，数字写进 design.md D6。
- [x] 2.2 合最新的 main，CI 两半过；归档，报头。
