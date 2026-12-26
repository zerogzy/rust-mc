# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」。cargo 命令都经 `demo\plan\cargo-slot.ps1` 排队。场景测试由子代理写。

## 1. 实现

- [ ] 1.1 `server/src/dedicated/accounts.rs`：启动、提醒、控制台命令、关闭；特性 `embedded-accounts`，客户端关掉。验证：`cargo test -p server --lib`，`cargo tree -p client -i account_server` 里没有正常依赖。
- [ ] 1.2 场景测试「带着账号服务器」：`crates/server/tests/scenario/embedded_accounts.rs`。验证：`cargo test -p server --test scenario -- embedded_accounts`。

## 2. 收尾

- [ ] 2.1 变异检查（用 Edit 改，一次一处）；`review.md`、`debt.md`；性能没有热路径，不单独跑分。
- [ ] 2.2 合 origin/main；推分支跑 CI；本机跑涉及的 crate 和 `tools/ci/test.ps1 -Local`。两半在同一个提交通过。
- [ ] 2.3 拿 `merge.lock`，归档，合回 main，推，删分支，放锁；收尾说明，留言板。
