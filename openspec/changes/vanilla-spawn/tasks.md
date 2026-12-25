# 任务

场景测试由子代理照规格和接口写，每个只写一个文件；不派审查子代理，做完主代理自查一次写进 `review.md`（`docs/冲刺.md`「临时例外」）。编译带 `-j 4`，一次一条 cargo，提交内存到 90% 先等。

## 1. 出生区块和世界出生点

- [x] 1.1 写接口：`levelgen` 和 `world` 的 `origin`、`game::spawn`、`Game` 的字段、存档的字段。
- [x] 1.2 导出对照数据：`tools/地物导出/Spawn.java`，种子包括出生区块在海边的。验证：重跑一遍结果相同。
- [x] 1.3 派子代理写 `crates/game/tests/scenario_vanilla_spawn.rs`（要官方 jar 的加 `jar_` 前缀、进 `tools/ci/test.ps1` 的本机清单）。存档和指南针的场景写在 `crates/client/src/scenario_vanilla_spawn.rs`。
- [x] 1.4 实现，单项测试：`cargo test -p levelgen`、`-p game`、`-p world`、`-p client` 里相关的。
- [x] 1.5 变异检查：去掉液体的判断、候选不错开、重生仍回原点，各自有测试失败。

## 2. 视图和收尾

- [x] 2.1 `terrain-play:vanilla` 从真正的出生点开始走，断言脚下是实心方块、头不在水里；带几个 `--seed` 各跑一次、看截图。
- [x] 2.2 量进世界多出来的时间，写 `bench.md`。
- [x] 2.3 `fluids:show`：先证实原因，再把流体下面换成石头，单独一个提交；修前修后各连跑 20 遍数次数。
- [x] 2.4 自查，写 `review.md`、`debt.md`、`summary.md`；`docs/总纲/计划.md` 加一条。
- [x] 2.5 展示走查 `demo\run.ps1`；合 origin/main 后跑全量两半，归档、合回。
