# Tasks

照 `docs/冲刺.md`「续期」的放宽做：场景测试由子代理写，功能由主代理写；不派审查子代理，做完自查一次；收尾不跑端到端和跑分。cargo 走排队脚本。

## 1. 引擎

- [x] 1.1 `EntityId::Player(u32)`、`people`、`Host::{ids, body, ride_of, turn}`、`Ctx::on`（D1、D2）；`Game` 的实现
- [x] 1.2 选择器选每个人，删 `selector/online.rs`（D3）
- [x] 1.3 对玩家的命令逐人做；执行者换人，反馈给发命令的人（D4、D5）
- [x] 1.4 标签、配方、进度跟着人，进玩家存档（D6）
- [x] 1.5 `data modify … compute`（D7）；`help_skips_undone_commands` 断言的是 `compute` 没做，改成 `help_lists_every_part`

## 2. 测试

- [x] 2.1 场景测试：`crates/game/tests/scenario/commands_online.rs`（几个玩家的）、`crates/sim/tests/scenario/commands_data.rs`（`compute`）、`crates/server/tests/scenario/commands_admin.rs`（`kick`）、`dedicated_world.rs`（存盘）
- [x] 2.2 `cargo test -p sim -p game -p server -p client` 通过，`cargo build --workspace` 通过

## 3. 收尾

- [x] 3.1 自查：场景对照表、和原版源码核对、变异检查 1 处；写 `review.md`、`debt.md`
- [x] 3.2 归档、推送、收尾说明、合并说明、留言板报头，坐下一车
