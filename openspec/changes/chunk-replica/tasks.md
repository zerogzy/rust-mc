照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」「临时例外」做；cargo 命令都经排队脚本。叠在 `chunk-sync` 上。

## 1. 内存连接

- [x] 1.1 只走内存的 `rust_mc:level_changes`；`Chunks::send` 的内存分支（D1）。验证：`cargo test -p protocol -p server`。
- [x] 1.2 `replica/chunk.rs` 认它。验证：`cargo test -p client scenario_chunk`。

## 2. 画面读副本

- [x] 2.1 `Streamer` 的 `wired`、`receive`、`update_data`、`update_view`（D3）。验证：`cargo test -p world`。
- [x] 2.2 `main.rs` 接上（D2），`WorldView` 读网格手里的那份。验证：`cargo test -p client`。

## 3. 测试

- [ ] 3.1 派子代理照规格写场景测试。
- [ ] 3.2 变异检查，写进 `review.md`。

## 4. 收尾

- [ ] 4.1 自查，写 `review.md`、`debt.md`。
- [ ] 4.2 合 `origin/main`，展示清单 16 个视图；跑分一轮，加载时间和帧时间写进 `bench.md`。
- [ ] 4.3 推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 4.4 拿 `merge.lock`，归档，合回 main，推送，删分支；写收尾说明，留言板写一行。
