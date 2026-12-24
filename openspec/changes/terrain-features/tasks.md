# 任务

每组是一个功能，组内先写场景测试，再写实现和单元测试，单项测试通过后一起提交，接着做下一组。不派审查子代理，任务做完主代理自查一次，写进 `review.md`（`docs/冲刺.md`「临时例外」）。场景测试由子代理照规格和接口写，每个子代理只写一个文件。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`。编译带 `-j 8`，编译和跑测试前看 `e2e.lock` 是不是 `跑分`。

做不完时从后往前砍：3.4 地图、2.5 蜂巢、2.4 的模组地物先后。砍掉的记 `debt.md`。

## 1. levelgen：给接进游戏用的入口

不写场景测试：没有玩家看得到的行为，`jar_levelgen_features` 已经和原版逐方块对着。

- [ ] 1.1 `FeatureChunk` 只存一段，写到外面时放大；从 `generate_band_with` 的结果建。验证：单元测试，和整列建的在同样的读写下结果一样。
- [ ] 1.2 `Region` 记下每处改动属于哪个步骤。验证：单元测试；`cargo test -p levelgen` 全部通过（含本机的 `jar_levelgen_*`）。

## 2. 生成一列时放地物

先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项（确定性、存档、热路径）。

- [ ] 2.1 写接口：`"features"` 设置、`vanilla::merge`、`ChunkGenerator::cover`、名单里的那一项。
- [ ] 2.2 派子代理写场景测试 `crates/world/tests/scenario_vanilla_features.rs`，盖住规格前六条需求（「存了再开」放 `crates/client/src/scenario_vanilla_features.rs`，蜂巢也在 world 这份）。加进 `tools/ci/test.ps1` 的本机清单。验证：能编译，因为没有实现而失败。
- [ ] 2.3 缓存、清单、叠起来、名单。`vanilla-terrain` 的场景测试改用 `"features": false`。验证：对应场景，`cargo test -p world`。
- [ ] 2.4 模组地物读真正的方块，按步骤排。验证：对应场景，`mod-worldgen` 和 `sim` 的 `scenario_vanilla_biomes` 仍通过。
- [ ] 2.5 蜂巢。验证：对应场景。
- [ ] 2.6 变异检查：去掉步骤排序、去掉一条叠的规则、去掉名单的判断，各自有测试失败。验证：写进 `review.md`。

## 3. 远景和地图

- [ ] 3.1 派子代理写「远景里的树和雪」的场景测试，加在 `scenario_vanilla_features` 的第二个文件 `scenario_vanilla_features_far.rs`。
- [ ] 3.2 细的两级按装饰完的列取。验证：对应场景。
- [ ] 3.3 量每个群系的树冠，写成表，粗的几级按表铺；雪和冰按气温。验证：对应场景。
- [ ] 3.4 地图用同一份。验证：编译，地图的单元测试。

## 4. 视图和数字

- [ ] 4.1 视图 `terrain:<forest|jungle|snow|reef>`，五个视图带方块数检查。验证：各跑一次，看截图，退出码 0。
- [ ] 4.2 `terrain-play:vanilla` 在有树的世界里仍能走完。验证：退出码 0，看截图。
- [ ] 4.3 `bench_worldgen` 按群系分开量有没有地物时一列的耗时、每个区块的地形和清单各算几次、缓存占的内存；客户端进世界、远景填满、飞行。验证：写进 `bench.md`。

## 5. 收尾

- [ ] 5.1 自查，写 `review.md`（场景对照表、查出来的）、`debt.md`；真实踩到的坑记 `docs/lessons.md`。
- [ ] 5.2 跑 `rust-mc-wt\demo\run.ps1` 的 16 个视图，逐张看，和以前一样。验证：退出码 0。
- [ ] 5.3 合 `origin/main`，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 5.4 写收尾说明 `summary.md`；拿 `merge.lock`，归档，合回 main（2026-12-25 22:00 到 2026-12-26 06:36 之间不合），推送，删分支。
