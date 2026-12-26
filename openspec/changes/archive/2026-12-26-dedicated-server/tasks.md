# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」。所有 cargo 命令经 `pwsh -NoProfile -File C:\Users\12953\Desktop\rust-mc-wt\demo\plan\cargo-slot.ps1` 排队，子代理也是。

场景测试：`crates/server/tests/scenario_dedicated_server.rs`（`dedicated-server` 的七条需求）、`crates/protocol/tests/scenario_protocol_status.rs`（`net-protocol` 的「状态查询」）。

## 1. 骨架

- [x] 1.1 `crates/server` 变成库加程序，design.md D1 的全部公开签名（函数体 `todo!()`）；`protocol::status` 的类型和签名。验证：`cargo check -p server -p protocol --all-targets -j 6` 通过。
- [x] 1.2 派子代理写两个场景测试文件。验证：能编译。

## 2. 实现

- [x] 2.1 `protocol`：状态查询的四种包、`ServerHooks::status`、`status::query`（D7）。验证：`cargo test -p protocol --lib --test scenario_protocol_status -j 6`。
- [x] 2.2 `properties`（D2，子代理）。验证：单元测试。
- [x] 2.3 `lists`（D3，子代理）。验证：单元测试。
- [x] 2.4 `players`（D4）。验证：单元测试。
- [x] 2.5 `dedicated`、`console`、`main.rs`（D5、D6、D8、D9）。验证：`cargo test -p server -j 6` 全过。

## 3. 收尾

- [x] 3.1 `bench.md`：从连上到进游戏的时间（QUIC、WebSocket，直连和 100 毫秒 5% 丢包各一份），服务器空转一刻多少微秒、50 个空连接时一刻多少。跑前拿 `e2e.lock`，带 `RMC_SLOT_ALL=1`。
- [x] 3.2 自查记 `review.md`，`debt.md`；`README.md` 的 `server` 一行；`docs/总纲/计划.md` 要不要改看一眼（单独提交）。
- [x] 3.3 合 origin/main；推分支跑 CI；本机 `cargo test -p server -p protocol -j 6`。两半在同一个提交通过。
- [x] 3.4 拿 `merge.lock`，归档（写新规格的 Purpose），合回 main，推，删分支，放锁；写 `demo\dedicated-server收尾说明.md`，留言板一行（含给命令两条线的话：名单怎么改）；客户端跑分对照（`client` 不依赖 `server`、`protocol` 时说明不跑）。
