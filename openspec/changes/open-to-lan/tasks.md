# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」。cargo 命令都经 `demo\plan\cargo-slot.ps1` 排队。

场景测试由子代理写：服务端和广播在 `crates/server/tests/scenario/open_to_lan.rs`，命令在 `crates/game/tests/scenario/open_to_lan.rs`，页面和列表在 client 的 `scenario_open_to_lan.rs`。

## 1. 服务端和游戏

- [ ] 1.1 `game` 的 `LanHost`、来客权限、强制模式；`publish`、`unpublish`，从 `UNDONE` 去掉。验证：`cargo test -p sim -p game --lib`。
- [ ] 1.2 `server` 的第二个监听、关闭、同名和满员；广播的编解码和收发。验证：`cargo test -p server --lib`。
- [ ] 1.3 场景测试「开放和关闭」「publish 和 unpublish 命令」「局域网广播」。验证：`cargo test -p server -p game --test scenario -- open_to_lan`。

## 2. 客户端

- [ ] 2.1 单人世界接上；世界选项页「多人游戏」一节。
- [ ] 2.2 列表里的局域网几行。
- [ ] 2.3 场景测试「世界选项页的多人游戏一节」「局域网里的世界」；视图 `multiplayer:lan`（选项页和列表各一张）、`commands:publish`，看截图。验证：`cargo test -p client --bin client -- open_to_lan multiplayer gui::menu`。

## 3. 收尾

- [ ] 3.1 变异检查（用 Edit 改，一次一处）；`review.md`、`debt.md`、`bench.md`。
- [ ] 3.2 合 origin/main；推分支跑 CI；本机跑涉及的 crate 和 `tools/ci/test.ps1 -Local`。两半在同一个提交通过。
- [ ] 3.3 拿 `merge.lock`，归档，合回 main，推，删分支，放锁；收尾说明，留言板。
