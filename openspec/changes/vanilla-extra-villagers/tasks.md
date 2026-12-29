# 任务

每组做一个功能：先定接口（函数体 `todo!()`），派子代理只看规格和接口写场景测试，再写实现和单元测试，单项测试过了一起提交。审查记录写在 `review.md`。没有要用户动手的任务。

## 1. 兴趣点

- [x] 1.0 先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项（这一组动存档和写方块的热路径）。验证：`review.md` 里列出和这一组有关的几条。
- [x] 1.1 接口：`PoiType`、`Registrar::poi_type`、`PoiManager`；测试模组 `rmc_test_a` 加两种兴趣点。验证：`cargo check -p sim --all-targets` 退出码 0。
- [x] 1.2 场景测试（子代理）：`crates/sim/tests/scenario/mod_poi.rs`，「登记兴趣点类型」到「离村庄多远」；存档的四个放 `crates/client/src/scenario_mod_poi.rs`（`server` 不依赖测试模组）。验证：文件里每个场景一个测试，注释写着「能力 / 需求 / 场景名」。
- [x] 1.3 实现 D1～D5。验证：`cargo test -p sim --test scenario -- mod_poi::` 全过。
- [x] 1.4 存档 D10 的 `poi`。验证：「随世界存档」四个场景通过，现有的旧存档测试照过。
- [x] 1.5 提交前自查。验证：每个场景有测试，`git diff` 里没有删掉的断言。
- [ ] 1.6 这一组提交后量 `bench_hooks` 的挖方块、爆炸。验证：`bench.md` 有和 main 比的数字；判法照 `docs/bench-noise.md`。
- [x] 1.7 源码对照（只读子代理）：`village/poi/` 五个类。验证：意见和处理写进 `review.md`。

## 2. Brain

- [x] 2.1 接口：`MemoryModuleType`、`Sensor`、`Behavior`、`BrainProvider`、`EntityClass::brain`；测试模组加一只带 `Brain` 的生物。验证：`cargo check -p sim --all-targets` 退出码 0。
- [x] 2.2 场景测试（子代理）：`crates/sim/tests/scenario/mod_entity_brain.rs`；存档的放 `crates/client/src/scenario_mod_entity_brain.rs`（`server` 不依赖测试模组），读官方 jar 的「作息表」进 `tools/ci/test.ps1` 的清单。验证：每个场景一个测试。
- [x] 2.3 实现 D6、D7 和 D10 的 `Brain`。验证：`cargo test -p sim --test scenario -- mod_entity_brain::` 全过。
- [x] 2.4 提交前自查。验证：同 1.5。
- [x] 2.5 源码对照（只读子代理）：`Brain`、`Behavior`、`GateBehavior`、`ShufflingList`、`Sensor`、`MoveToTargetSink`、`LookAtTargetSink`。验证：写进 `review.md`。

## 3. 会开门的寻路

- [x] 3.1 场景测试（子代理）：`crates/sim/tests/scenario/mod_entity_ai_doors.rs`，八个场景。验证：每个场景一个测试。
- [x] 3.2 实现 D8 和 `InteractWithDoor`。验证：八个场景通过；`cargo test -p sim` 全过。
- [x] 3.3 提交前自查；源码对照 `WalkNodeEvaluator` 的门、`InteractWithDoor`。验证：写进 `review.md`。

## 4. 对着生物的菜单

- [x] 4.1 先 grep 出断言了 `Menu` 和 `write_menu` 旧形状的测试，列进 `review.md`，和实现一起改。验证：清单在 `review.md` 里。
- [x] 4.2 接口：`Menu::Entity`、`Used::Open`、`EntityMenu`；测试模组加一只带菜单的生物。验证：`cargo check --workspace --all-targets` 退出码 0。
- [x] 4.3 场景测试（子代理）：都放 `crates/client` 的 `scenario_entity_menu.rs`（`game` 不依赖测试模组）。验证：每个场景一个测试。
- [x] 4.4 实现 D9。验证：七个场景通过；`cargo test -p game`、`-p server`、`-p client` 全过。
- [x] 4.5 提交前自查。验证：同 1.5。

## 5. 收尾

- [ ] 5.1 场景对照表写进 `review.md`；统一审查（功能、稳定性能各一个只读子代理）。验证：最后一轮没有要改实现的采纳意见。
- [x] 5.2 变异检查：占位、门、菜单的距离各去掉一处。验证：守着它的测试失败，写进 `review.md`。
- [ ] 5.3 用 merge 合最新的 main，全量测试（CI 两个 job、本机那一半）。验证：全过。
- [ ] 5.4 端到端：这个变更玩家看不到新东西，不拍图；画面和试玩放在下一个变更（村民）。跑 `bench_hooks` 和 main 比。验证：`bench.md` 里在线内。
- [ ] 5.5 归档，`git merge --no-ff` 合回 main，推送，删分支，留言板报。验证：main 的 CI release 编译通过。
