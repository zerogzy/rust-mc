# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」和续期第 11、12 条。cargo 命令都经 `demo\plan\cargo-slot.ps1` 排队。场景测试由子代理写。

## 1. 搬

- [ ] 1.1 `save.rs`、`save/players.rs` 原样搬进 `crates/server/src/world/`，只改引用的路径。验证：`cargo test -p client --bin client -- save session`，存档逐字节不变的测试过。
- [ ] 1.2 `session.rs` 切成两半（design.md D1），`StoreEdit`（D2）。验证：同上，加 `cargo test -p server --lib`。

## 2. 专用服务器

- [ ] 2.1 打开、新建、推进、停刻、存档；`server` 程序建模组总线。
- [ ] 2.2 进出、区块、权限；`Online` 和 `Server::players` 合成一份。
- [ ] 2.3 命令接真的宿主，删 `Engine` 的空世界和 `WITHOUT_WORLD`。
- [ ] 2.4 场景测试「带着世界」「玩家在世界里」。验证：`cargo test -p server --test scenario -- dedicated_world`。

## 3. 局域网来客

- [ ] 3.1 来客走 `world::join`，命令用自己的身份和权限；`kick` 能踢来客。
- [ ] 3.2 场景测试（`open_to_lan`）。验证：`cargo test -p server --test scenario -- open_to_lan`。

## 4. 收尾

- [ ] 4.1 变异检查挑 2～3 处；一刻多久（1、10 个人）；`review.md`、`debt.md`、`bench.md`。
- [ ] 4.2 在分支上归档，写收尾说明，留言板报头；两半全量由那一串的顶层跑。
