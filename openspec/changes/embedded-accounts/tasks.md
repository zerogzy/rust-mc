# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」。cargo 命令都经 `demo\plan\cargo-slot.ps1` 排队。场景测试由子代理写。

## 1. 实现

- [x] 1.1 `server/src/dedicated/accounts.rs`：启动、提醒、控制台命令、关闭；特性 `embedded-accounts`，客户端关掉。验证：`cargo test -p server --lib`，`cargo tree -p client -i account_server` 里没有正常依赖。
- [x] 1.2 场景测试「带着账号服务器」：`crates/server/tests/scenario/embedded_accounts.rs`。验证：`cargo test -p server --test scenario -- embedded_accounts`。

## 2. 收尾

- [x] 2.1 变异检查（用 Edit 改，一次一处）；`review.md`、`debt.md`；性能没有热路径，不单独跑分。
- [x] 2.2 成批合回（`docs/冲刺.md` 续期第 11 条）：在分支上归档，写收尾说明，留言板报头。
- [ ] 2.3 两半全量由这一串的顶层跑一次，也由它合回。
