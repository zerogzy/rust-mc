# Tasks

照 `docs/冲刺.md`「续期」的放宽做：场景测试由子代理写，功能由主代理写；不派审查子代理，做完自查一次；收尾不跑端到端和跑分。cargo 走排队脚本。

## 1. 引擎

- [x] 1.1 `Text::TranslatableWith`、`Source::console`、`Ty::Profiles`、`Host::server` 和 `ServerHost`、`online.rs`、`success_admins`
- [x] 1.2 `cmd/admin.rs` 的 15 条；从 `UNDONE` 删掉
- [x] 1.3 场景测试 `crates/sim/tests/scenario/commands_admin.rs`（需求「在哪里注册」「kick」的单人场景）
- [x] 1.4 `cargo test -p sim` 通过，提交

## 2. 协议

- [x] 2.1 `ClientboundTransfer` 和往返例子；`cargo test -p protocol` 通过，提交（合 main 时换成 `net-packets-2` 里的同一个包）

## 3. 专用服务器

- [x] 3.1 `name_cache.rs`，单元测试；`lists.rs` 的 `save` 返回成没成
- [x] 3.2 `commands.rs`、`words.rs`，`dedicated.rs` 接上控制台和 `chat_command`
- [x] 3.3 场景测试 `crates/server/tests/scenario/commands_admin.rs`（其余需求）
- [x] 3.4 `cargo test -p server` 通过，提交

## 4. 收尾

- [x] 4.1 自查：场景对照表、通读差异、和原版源码逐条核对、变异检查；写 `review.md`、`debt.md`
- [x] 4.2 合最新 main；CI 和本机 `tools/ci/test.ps1 -Local` 在同一个提交上通过（`7322b155`，CI 51951231909，本机 394 条）
- [x] 4.3 归档、合回 main、删分支、放锁；收尾说明和留言板
