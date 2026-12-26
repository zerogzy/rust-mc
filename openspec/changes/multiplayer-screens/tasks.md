# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」。cargo 命令都经 `demo\plan\cargo-slot.ps1` 排队。场景测试由子代理写；场景文件放进合成的测试程序（`tests/scenario/`）。

## 1. 列表、状态、连接（不带界面）

- [x] 1.1 `client/src/multiplayer/list.rs`：`servers.json`。
- [x] 1.2 `client/src/multiplayer/pinger.rs`：状态查询，最多 5 个同时。`protocol::status` 加图标，专用服务器读 `server-icon.png`。
- [x] 1.3 `client/src/multiplayer/connect.rs`：地址、依次尝试、指纹、登录、取消、`RemoteSession`。
- [x] 1.4 场景测试：需求「服务器列表」「服务器状态」「连接服务器」。验证：`cargo test -p client` 里对应的几条过。

## 2. 界面

- [x] 2.1 列表页、直接连接页、编辑页、删除确认页。
- [x] 2.2 连接页、断开页、已连上页；标题画面的按钮。
- [ ] 2.3 视图 `--ui-test multiplayer:<list|direct|edit|connecting|refused|joined>`，本机起服务器，看截图。

## 3. 对局域网开放

- [ ] 3.1 `server/src/level_server.rs` 另开、关掉网络监听；`server/src/lan.rs` 广播。
- [ ] 3.2 `client/src/multiplayer/lan.rs` 发现；世界选项页的几行。
- [ ] 3.3 场景测试：需求「对局域网开放」。视图 `multiplayer:lan`。

## 4. 收尾

- [ ] 4.1 变异检查，自查记 `review.md`，欠的记 `debt.md`，性能记 `bench.md`。
- [ ] 4.2 合 origin/main；推分支跑 CI；本机跑涉及的 crate 测试加 `tools/ci/test.ps1 -Local`。两半在同一个提交通过。
- [ ] 4.3 拿 `merge.lock`，归档，合回 main，推，删分支，放锁；`demo\multiplayer-screens收尾说明.md`，留言板。
