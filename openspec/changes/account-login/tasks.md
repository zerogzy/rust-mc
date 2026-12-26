# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」。cargo 命令都经 `cargo-slot.ps1` 排队。

场景测试：`crates/account/tests/scenario_account_auth.rs`（`account-auth`）、`crates/net/tests/scenario_net_session.rs`（`net-transport` 的两条）、`crates/protocol/tests/scenario_protocol_login_auth.rs`（`net-protocol` 的两条）、`crates/server/tests/scenario_dedicated_server_accounts.rs`（`dedicated-server` 的一条）。现有测试里直接写 `GameProfile { .. }` 的补上 `properties`，断言不动。

## 1. 传输层

- [x] 1.1 `ConnInfo::session`、握手里的公钥、WebSocket 加密（D1）。验证：`cargo test -p net -j 6`。

## 2. 账号接口

- [x] 2.1 `crates/account`：`Api`、材质（D4）。
- [x] 2.2 测试用的账号服务器 `fake`（D6）。验证：`cargo test -p account -j 6`。

## 3. 登录流程

- [x] 3.1 `GameProfile::properties`（D3）、两个登录包、服务端和客户端的流程（D2）。验证：`cargo test -p protocol -j 6`。
- [x] 3.2 专用服务器（D5）。验证：`cargo test -p server -j 6`。

## 4. 场景测试

- [x] 4.1 子代理照规格写四个场景测试文件。验证：四个都过。

## 5. 收尾

- [x] 5.1 `bench.md`：WebSocket 吞吐加密前后。验证登录多两次 HTTP 往返，快慢全看账号服务器，不量。跑前拿 `e2e.lock`。
- [x] 5.2 自查记 `review.md`，含变异检查（去掉会话密钥、去掉挑战检查、账号服务器出错时放行，各要有测试抓到）；`debt.md`；`README.md` 加 `account`；`docs/总纲/计划.md` 要不要改看一眼（单独提交）。
- [ ] 5.3 合 origin/main；推分支跑 CI；本机 `cargo test -p account -p net -p protocol -p server -j 6`。两半在同一个提交通过。
- [ ] 5.4 拿 `merge.lock`，归档，合回 main，推，删分支，放锁；写 `demo\account-login收尾说明.md`，留言板一行。
