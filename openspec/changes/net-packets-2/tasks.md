# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」。cargo 命令都经 `demo\plan\cargo-slot.ps1` 排队。

场景测试：`crates/protocol/tests/scenario_protocol_packets_more.rs`（需求「其余的游戏包」）；`scenario_protocol_packets.rs` 里照例子跑的几条自动管到新的包。

## 1. 包

- [x] 1.1 `types.rs` 加 `wire_struct!`；`scoreboard.rs`、`commands.rs`、`recipes.rs`、`misc.rs`。验证：`cargo test -p protocol --lib --test scenario_protocol_packets -j 6`。
- [x] 1.2 子代理写 `scenario_protocol_packets_more.rs`。验证：`cargo test -p protocol -j 6` 全过。

## 2. 收尾

- [x] 2.1 `protocol_bench packets` 跑一次记 `bench.md`；自查记 `review.md`，欠的记 `debt.md`。
- [ ] 2.2 合 origin/main；推分支跑 CI；本机 `cargo test -p protocol -p server -j 6`。两半在同一个提交通过。
- [ ] 2.3 拿 `merge.lock`，归档，合回 main，推，删分支，放锁；`demo\net-packets-2收尾说明.md`，留言板。
