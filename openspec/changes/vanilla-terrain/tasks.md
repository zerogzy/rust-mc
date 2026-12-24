# 任务

不派审查子代理，任务做完主代理自查一次（`docs/冲刺.md`「临时例外」）。场景测试由子代理照规格和接口写，主代理写实现和单元测试。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`。每组提交前跑改动的 crate 的 `cargo test -j 8 -p <crate>`。

做不完时从后往前砍：7.3 出生点、6.3 飞行里的提速、5.4 模组地物按群系。砍掉的记 `debt.md`。第 1 到 4 组不砍。

## 1. 基线

- [ ] 1.1 main 的 release 客户端和 `bench_hooks` 留一份，记下现有两种世界的数字。验证：`bench.md` 有改前的数字。
- [ ] 1.2 记下真实地球代码在平地上的逐方块哈希。验证：测试在改动前通过。

## 2. 世界高度

- [ ] 2.1 `LevelHeight`、`DimensionType`，列、改动的键、区块流、光照、网格按它。验证：`cargo test -p world`。
- [ ] 2.2 `View`、`EditWorld` 加 `height()`，`sim`、`client`、`jvmbridge` 里写死的 0 和 `WORLD_HEIGHT` 逐个换。验证：`cargo test -p sim`、`-p client`。
- [ ] 2.3 场景测试 `scenario_world_height`（`world`、`sim`、`client`）。验证：全部通过。

## 3. 生成器接口

- [ ] 3.1 `ChunkGenerator`、`WorldPreset`、`LevelStem`、注册表；`Terrain` 改成结构，真实地球和超平坦变成实现。验证：1.2 的哈希不变。
- [ ] 3.2 `Registrar` 和 `modapi` 的登记入口。验证：单元测试。
- [ ] 3.3 存档的字段，新建世界界面选预设。验证：单元测试，`-p client`。
- [ ] 3.4 场景测试 `scenario_world_generator`（`sim`、`client`），测试模组 `rmc_test_gen` 放 `modtest`。验证：全部通过。

## 4. 原版地形

- [ ] 4.1 `levelgen` 加基岩规则的取值入口。验证：和整列生成的底部一致。
- [ ] 4.2 方块对照表、`NoiseBasedChunkGenerator`、预设 `minecraft:normal`。验证：逐方块一致的场景。
- [ ] 4.3 场景测试 `scenario_vanilla_terrain`，读官方 jar 的加进 `tools/ci/test.ps1` 本机清单。验证：找不到 jar 时失败。
- [ ] 4.4 视图 `terrain:vanilla`，平原、沙漠、山地、海边各截一张。验证：看截图。

## 5. 群系进游戏

- [ ] 5.1 群系数据和标签，查群系，`if biome`。验证：对应场景。
- [ ] 5.2 草、树叶、水的颜色，颜色图的格距，地图的颜色。验证：对应场景，看截图。
- [ ] 5.3 雨雪、生物的气候带。验证：对应场景。
- [ ] 5.4 模组地物按群系和真实高度。验证：对应场景，`mod-worldgen` 的场景仍通过。

## 6. 远景和性能

- [ ] 6.1 `levelgen` 成批取地面，原版世界的远景。验证：对应场景，看截图。
- [ ] 6.2 量：一个区块的耗时，进世界到能动的时间，飞行有没有空洞，远景填满的时间。验证：写进 `bench.md`。
- [ ] 6.3 按剖析去掉明显的浪费。验证：改前改后的数字。

## 7. 试玩和收尾

- [ ] 7.1 试玩视图 `terrain-play:vanilla`：走一段、在负高度挖和放、存了再读。验证：看截图，退出码 0。
- [ ] 7.2 改后的 `bench_hooks`、`--bench` 和 1.1 比。验证：不慢到 1.5 倍，写进 `bench.md`。
- [ ] 7.3 原版的出生点搜索。验证：单元测试。
- [ ] 7.4 自查，写 `review.md`、`debt.md`；跑展示清单 16 个视图。验证：逐张看过。
- [ ] 7.5 合 `origin/main`，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 7.6 拿 `merge.lock`，归档，合回 main（2026-12-25 22:00 到 2026-12-26 06:36 之间不合），删分支，写收尾说明。
