照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」「临时例外」做；cargo 命令都经排队脚本。

## 1. 留底

- [x] 1.1 `crates/world/tests/streamer_trace.rs`：同一串操作走完，把改动、要存的区域、方块、光照、网格各算一个哈希打出来。在拆之前的代码上跑一遍，结果记进 `review.md`。验证：超平坦、原版地形各 12 行。

## 2. 拆 `world`

- [x] 2.1 `chunks.rs`（`ChunkStore`、`Change`、`Columns`）、`lights.rs`（`Lights`、`Lit`）、`mesher.rs`（`Mesher`）；`stream.rs` 留 `Streamer` 薄壳、`Event` 和原来导出的常量、函数。验证：`cargo test -p world`，1.1 的哈希逐行不变。
- [x] 2.2 派子代理写场景测试 `crates/world/tests/scenario_chunk_store.rs`（规格的 13 个场景）。验证：全部通过。

## 3. `client` 的调用点

- [x] 3.1 取字段的地方改成从对应的那一半取；`save.rs` 的 `submit`、`poll` 只收 `ChunkStore`。验证：`cargo check --workspace --all-targets`，`cargo test -p client`。

## 4. 收尾

- [x] 4.1 变异检查：`Mesher` 收到 `Unload` 不发事件、`Lights` 改方块后不重算、`ChunkStore` 改回原样仍留改动，各自有场景测试失败。写进 `review.md`。
- [x] 4.2 `docs/总纲/计划.md` 里说到区块流式加载的地方照实改；自查，写 `review.md`、`debt.md`。
- [x] 4.3 改一格的耗时（D6）写进 `bench.md`；拆之前的没有量。
- [x] 4.4 展示清单 16 个视图跑一遍，退出码 0、看截图。存档逐字节：没做端到端比区域文件，改用哈希和写盘的场景测试，依据在 `review.md`。
- [x] 4.5 合 `origin/main`，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [x] 4.6 拿 `merge.lock`，归档，合回 main，推送，删分支；写收尾说明 `rust-mc-wt\demo\streamer-split收尾说明.md`，留言板写一行。
- [x] 4.7 合回以后和 main 的基线客户端补跑一轮：超平坦 `--bench 10`、原版地形 `--fly 60`，写进 `bench.md`。验证：没有慢到 1.5 倍。
