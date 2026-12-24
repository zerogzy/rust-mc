# 任务

不派审查子代理，任务做完主代理自查一次（`docs/冲刺.md`）。做不完时从后往前砍：第 6 组的 iceberg、沙漠井，第 5 组的 spike；砍掉的类型列进 `debt.md`。第 1～4 组不砍。

单项测试：`cargo test -j 6 -p levelgen --lib --test <测试程序>`；每组提交前 `cargo test -j 6 -p levelgen`。只编这个 crate。每组开始前 `git fetch origin`，main 有新合并就先合进来。

## 1. 对照数据和框架

- [ ] 1.1 `tools/地物导出`：导出方块表和全部对照数据（D7）。验证：同一输入导出两次，文件相同。
- [ ] 1.2 方块表、`WorldGenLevel`、`Region`、随机数。验证：单元测试通过。
- [ ] 1.3 提供器、谓词、放置修饰器、地物总次序、读数据、整套装饰的入口。验证：零件的单元测试通过。
- [ ] 1.4 场景测试由子代理照规格和接口写：`tests/jar_levelgen_placement.rs`、`tests/jar_levelgen_features.rs`（读官方 jar，找不到必须失败，加进 `tools/ci/test.ps1` 本机清单）和 `tests/scenario_levelgen_placement.rs`、`tests/scenario_levelgen_features.rs`（不读 jar）。验证：能编译，没实现的失败；放置的场景通过。

## 2. 树

- [ ] 2.1 `tree`：树干、树叶、树根、装饰、树叶的距离；`fallen_tree`。验证：场景"树"通过。

## 3. 花草一类的小块

- [ ] 3.1 选择器、`simple_block`、`block_column`、`bamboo`、`vines`、`vegetation_patch`、大蘑菇、`block_blob`。验证：场景"花草和其他小块"里这些配置通过。

## 4. 水里的

- [ ] 4.1 `disk`、`coral_tree`、`coral_claw`、海草、海带。验证：场景"水里的"通过。

## 5. 雪和冰

- [ ] 5.1 `freeze_top_layer`、`spike`、`blue_ice`、`iceberg`。验证：场景"雪和冰"通过。

## 6. 其余和整套

- [ ] 6.1 `template`（沙漠井）。验证：场景"花草和其他小块"全部通过。
- [ ] 6.2 整套装饰、依次装饰、换线程数。验证：`jar_levelgen_features`、`scenario_levelgen_features` 全部通过。
- [ ] 6.3 基准 `src/bin/bench_features.rs`，按群系量装饰耗时；明显的浪费顺手去掉。验证：数字写进 `bench.md`。

## 7. 收尾

- [ ] 7.1 自查，写 `review.md`、`debt.md`。
- [ ] 7.2 合 `origin/main`，推分支跑 CI，本机跑新加的读官方 jar 的测试，两半在同一提交上通过。
- [ ] 7.3 拿 `merge.lock`，归档，合回 main（2026-12-25 22:00 到 12-26 06:36 之间不合），删分支和 worktree，写收尾说明。
