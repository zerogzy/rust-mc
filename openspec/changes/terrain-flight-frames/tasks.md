# 任务

场景测试由子代理照规格和接口写，每个只写一个文件；不派审查子代理，做完主代理自查一次写进 `review.md`（`docs/冲刺.md`「临时例外」）。所有 cargo 命令经 `rust-mc-wt\demo\plan\cargo-slot.ps1` 排队，一次一条；跑分先拿 `e2e.lock`（第一行 `跑分`）再带 `RMC_SLOT_ALL=1` 经排队脚本跑，一次独占不超过 15 分钟，独占里只跑编好的 exe。

## 1. 量清楚

- [x] 1.1 诊断版（不提交）：`profile::zone!` 临时换成计时，飞满 10 秒按整帧耗时分四组打印各段；有地物、没有地物各跑几遍。
- [x] 1.2 定位到 `glass.collect`，数出半透明面是哪些方块出的；核对 `shaderpack-distant` `debt.md` 第 1 条。
- [x] 1.3 量材质包的花草留在半透明层带来多少毫秒（诊断版里临时当镂空），新旧重排规则各配一遍，写进 `bench.md`。

## 2. 重排的时机照原版

- [x] 2.1 `glass.rs`：`Section` 加"上次排序时在哪一侧"，照 design.md D1 改。
- [x] 2.2 派子代理写 `crates/client/src/scenario_translucent_sorting.rs`。
- [x] 2.3 单项测试：`cargo test -p client --bin client scenario_translucent_sorting`。
- [x] 2.4 变异检查：去掉"近处"、去掉"同一行"、去掉"哪一侧变了"、换格时全排，各自有测试失败。
- [x] 2.5 还原全部临时诊断；`cargo test -p client`。

## 3. 收尾

- [x] 3.1 飞行对照一轮：本变更和 main 的基线客户端（`interaction`，`86ddc17`；规矩 8 改成用它，不再用 `f7933d5`），另加同一份代码只换回旧 `glass.rs` 的对照 exe，原版世界飞 60、飞 20；真实地球、超平坦各飞 60；看有没有空洞。写 `bench.md`。
- [x] 3.2 展示走查 `demo\run.ps1` 和 terrain 组视图，和 main 逐张比。
- [x] 3.3 自查，写 `review.md`、`debt.md`、`summary.md`（含相邻区块树的计数）。
- [x] 3.4 合 origin/main，推分支跑 CI，本机 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过；归档、合回。
