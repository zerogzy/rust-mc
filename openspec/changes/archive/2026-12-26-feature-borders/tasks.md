# 任务

场景测试由子代理照规格和接口写，每个只写一个文件；不派审查子代理，做完主代理自查一次写进 `review.md`（`docs/冲刺.md`「临时例外」）。所有 cargo 命令经 `rust-mc-wt\demo\plan\cargo-slot.ps1` 排队，一次只排一条。跑分先拿 `e2e.lock`（第一行「跑分」），带 `RMC_SLOT_ALL=1`。

## 1. 改之前的数字

- [x] 1.1 `bench_worldgen` 加 `threads`（design.md D6）；提交。
- [x] 1.2 在旧代码上跑 `threads` 和 `features`，记进 `bench.md`。

## 2. 清单里的树成组（levelgen）

- [x] 2.1 `WorldGenLevel::begin_plant`、`end_plant`，`Region` 记编号，`Change.plant`、`Region::plants()`；`Tree`、`FallenTree`、`HugeMushroom` 里调。改掉断言了 `Change` 旧形状的测试（`region.rs` 里一处）。
- [x] 2.2 `cargo test -p levelgen`（和原版逐格对照的测试照旧要过：放置结果不变）。提交。

## 3. 叠的时候整棵去掉（world）

- [x] 3.1 `vanilla/decor.rs`：`Lists`、跟着树的雪和藤蔓、`cover`、`column_writes`（design.md D2～D5）。
- [x] 3.2 派子代理写 `crates/world/src/vanilla/scenario_feature_borders.rs`（手造清单的四个场景）。
- [x] 3.3 派子代理改 `crates/world/tests/scenario_vanilla_features.rs`：手算对照跟着新叠法；加「整片里没有长在前面邻居树冠底下的树」「一个线程和全部线程」。
- [x] 3.4 单项测试：`cargo test -p world --lib --test scenario_vanilla_features`。
- [x] 3.5 变异检查：去掉"只看前面的邻居"、去掉 8 格的限制、去掉雪跟着走、去掉藤蔓跟着走、不去掉树，各自有测试失败。
- [x] 3.6 `cargo test -p world`。提交。

## 4. 数和量

- [x] 4.1 `count_overlap` 改成数改完以后的结果：一共多少棵、去掉多少、留下的里树干底上方有前面邻居的（应该是 0）、有后面邻居的、挡它的树自己也被去掉的、被截掉的原木格。跑一遍，写进 `bench.md`。
- [x] 4.2 改之后跑 `threads` 和 `features`，和 1.2 对照；单线程一列慢了超过 5% 就查。
- [x] 4.3 加线程不涨的地方查出卡在哪，能顺手改的改（单独提交），改不了的记 `debt.md`。

## 5. 收尾

- [x] 5.1 展示走查 `demo\run.ps1` 和 terrain 组视图，看森林、丛林的截图。
- [x] 5.2 自查，写 `review.md`、`debt.md`、`summary.md`。
- [x] 5.3 合 origin/main，推分支跑 CI，本机 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过；归档、合回。
