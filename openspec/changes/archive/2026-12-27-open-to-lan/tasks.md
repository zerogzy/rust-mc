# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」。cargo 命令都经 `demo\plan\cargo-slot.ps1` 排队。

场景测试由子代理写：服务端和广播在 `crates/server/tests/scenario/open_to_lan.rs`，命令在 `crates/game/tests/scenario/open_to_lan.rs`，页面和列表在 client 的 `scenario_open_to_lan.rs`。

## 1. 服务端和游戏

- [x] 1.1 `game` 的 `LanHost`、来客权限、强制模式；`publish`、`unpublish`，从 `UNDONE` 去掉。验证：`cargo test -p sim -p game --lib`。
- [x] 1.2 `server` 的第二个监听、关闭、同名和满员；广播的编解码和收发。验证：`cargo test -p server --lib`。
- [x] 1.3 场景测试「开放和关闭」「publish 和 unpublish 命令」「局域网广播」。验证：`cargo test -p server -p game --test scenario -- open_to_lan`。

## 2. 客户端

- [x] 2.1 单人世界接上；世界选项页「多人游戏」一节。
- [x] 2.2 列表里的局域网几行。
- [x] 2.3 场景测试「世界选项页的多人游戏一节」「局域网里的世界」；视图 `multiplayer:lan`（选项页和列表各一张）、`commands:publish`，看截图。验证：`cargo test -p client --bin client -- open_to_lan multiplayer gui::menu`。

## 3. 收尾

- [x] 3.1 变异检查（用 Edit 改，一次一处）；`review.md`、`debt.md`、`bench.md`。
- [x] 3.2 成批合回（`docs/冲刺.md` 续期第 11 条）：在分支上归档，写收尾说明；自己的头 `4c463f27` 上 CI 过了一遍。
- [ ] 3.3 把 `net-commands` 归档后的头合进来，单项测试过、`cargo build --workspace` 能过，把头报给顶层。两半全量由这一串的顶层（`far-switch`）跑一次，也由它合回。
