# 任务

场景测试由子代理照规格写。不读本机文件、或只读官方 jar 的测试在 CI 上跑；读模组 jar 的记进 `tools/ci/test.ps1`。审查记录写在 `review.md`，数字写在 `bench.md`。

## 1. 找结构不拼片

- [x] 1.1 记下改前的数字：`exploration_map` 换成找 `minecraft:monument`，和 `bench_structures` 一起跑。验证：`bench.md` 有改前的数。
- [x] 1.2 定接口（D1 的 `check`、每个区块里各集的次序），函数体 `todo!()`。验证：`cargo check -p structure -p world` 过。
- [x] 1.3 子代理写「找结构不拼片」前三个场景的测试。验证：编译得过，`todo!()` 处失败。
- [x] 1.4 实现，生成和查找共用前一段、抽选循环和跳过规则。验证：1.3 和已有的 `scenario_vanilla_structures*`、`scenario_commands_structure`、`scenario_exploration_maps` 全过。
- [x] 1.5 改后再量一次。验证：`bench.md` 有改前改后的数。

## 2. 沉船和宝藏

- [x] 2.1 导出器：起点、逐格方块、战利品种子、`findNearestMapStructure` 的结果（D6），沉船四种次序。验证：数据进 `tests/data/structures-vanilla/`，附 `说明.md`，跑两次输出相同。
- [x] 2.2 定接口：`StructureKind`、`CodedPiece`、`levelgen` 的放方块函数、`Task::Treasure`。验证：全工作区 `cargo check` 过，已有结构测试不用改。
- [x] 2.3 子代理写「沉船」「埋藏的宝藏」「放写死的结构」「还不支持的类型」「和原版找到的一样」的场景测试。验证：编译得过，按预期失败。
- [x] 2.4 实现沉船。验证：沉船的场景全过，村庄的 `jar_villages` 不变。
- [x] 2.5 实现宝藏和 `/place`。验证：2.3 的测试全过。
- [x] 2.6 只读子代理拿 `ShipwreckPieces`、`BuriedTreasurePieces`、`StructurePiece` 逐行对照。验证：意见和处理写进 `review.md`。

## 3. 方块和启用

- [x] 3.1 定四种方块的登记，子代理写灵魂火、灵魂灯笼、磨制玄武岩和岩浆块的场景测试。验证：编译得过，按预期失败。
- [x] 3.2 实现四种方块和引擎里的灵魂火、岩浆块。验证：3.1 的测试全过，`cargo test -p sim` 过。
- [x] 3.3 子代理写「启用的结构集」的场景测试；启用五个结构集。已有测试里拿宝藏当「没启用」的，前提改成只启用村庄的生成器，断言不变。验证：和原版导出的逐格对照全过，`cargo test -p vanilla_extra` 过。
- [x] 3.4 只读子代理对照四种方块的原版类。验证：意见和处理写进 `review.md`。
- [x] 3.5 按 D8 实现世界生成的幽匿斑块和脉络，接通城市和深暗之域。验证：城市逐格及全部 1024 段对照，深暗之域装饰和地形回归；若有旧空操作期望，只按原版导出更新并在提交和交接注明。

## 4. 性能和画面

- [x] 4.1 读 `docs/review-and-testing.md` 指的稳定性检查表，量起点、生成一片区块、飞行，改前改后。验证：`bench.md` 有数，变慢超过 5% 的查清原因。
- [x] 4.2 先写下原版每一处该看到什么，再截图：海里和搁浅的沉船、挖开的宝藏、营地、远古城市的中心和灵魂火，白天和夜里、远近各一；灵魂火连拍 8 帧。单机和独立服务端各走一遍。验证：清单和看过的结果写进 `review.md`。

## 5. 收尾

- [x] 5.1 统一审查：功能、稳定性各一个只读子代理。验证：采纳的意见都改了，`review.md` 有记录。
- [x] 5.2 `docs/待办.md` 第二十九节换成新的耗时，欠账并进去。验证：和 `bench.md`、`debt.md` 对得上。
- [x] 5.3 合进最新的 main，全量测试（CI 和 `tools/ci/test.ps1 -Local`）。验证：两半都绿。
- [x] 5.4 归档，写合并说明交给合车。验证：`openspec validate --specs --strict` 过。
