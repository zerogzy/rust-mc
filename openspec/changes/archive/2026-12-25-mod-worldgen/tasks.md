# Tasks

每组是一个功能：先由子代理写场景测试，主代理写实现和单元测试，单项测试通过后一起提交，接着做下一组。照 `docs/冲刺.md`「临时例外」：不派审查子代理，自查记在本目录的 `review.md`；性能只在收尾记一次。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`。测试目标：sim `scenario_mod_worldgen`（登记、json、修饰器、矿石、地物修改器、确定性）、sim `scenario_mod_worldgen_spawns`（生成项修改器）、client `scenario_mod_worldgen_save`（已生成的区块）；"不装模组时不变"在 world 的单元测试；画面两条在端到端。

来不及时的砍线，从先砍到后砍：第 6 组的 `pillar` 视图；`remove_features` 删自带的矿；`biased_to_bottom` 等少见的分布。不砍第 5 组（旧区块不动）和确定性。砍了的记 `debt.md`。

## 1. 准备

- [x] 1.1 建 worktree，复制不进 git 的运行文件，首次整仓编译。验证：`git status` 干净，输出有 `Finished`。
- [x] 1.2 在没改过的 `ore.rs` 上算出基准哈希，写成单元测试常量（规格「不装模组时不变」）。验证：`cargo test -p world --lib ore::` 通过。

## 2. 接口定义

- [x] 2.1 `Band` 挪到 `world::climate`，sim 原路径重新导出。验证：`cargo check --workspace --all-targets` 通过。
- [x] 2.2 `world::worldgen`、`world::generated`、`Terrain::stub`、`Registrar::feature_type`、`modapi` 导出、`modtest::testgen` 的定义，函数体先写 `todo!()`（design.md D1、D6、D8）。验证：同上。
- [x] 2.3 同时派三个子代理，各写一个场景测试文件（见开头）。验证：规格每个场景有一个测试或在开头写明的去处，能编译。

## 3. 地物、放置、矿石

- [x] 3.1 json 解析（D1）和单元测试：每种 `IntProvider`、`HeightProvider`、`RuleTest`、锚点各一例，写错的各报一次错。验证：`cargo test -p world --lib worldgen` 通过。
- [x] 3.2 放置、矿石、自定义地物、`column` 和 `unearth` 接线（D2～D5）。验证：`scenario_mod_worldgen` 里登记、json、修饰器、矿石、确定性的场景全过；1.2 的哈希不变。
- [x] 3.3 变异检查（确定性）：把每格的随机数改成按顺序取、把记着的地底方块（`keep`）去掉，各做一次。验证：各有测试失败，改回后通过。
- [x] 3.4 自查、提交。验证：`cargo test -p world`、`-p sim`、`-p modtest` 全过。

## 4. NeoForge 自带的群系修改器

- [x] 4.1 四种类型、标签、先加后删、自带矿的开关、空名单（D7）。验证：两个 sim 场景文件全过，原有的 `scenario_entity_spawns`、`scenario_waddles_spawn` 全过。
- [x] 4.2 Waddles 照 jar 核对：反编译 `PenguinSpawn$PenguinBiomeModifier`，逐条对 `mods/waddles/src/spawn.rs`。验证：结论写进 `review.md`；`jar_waddles` 通过。
- [x] 4.3 自查、提交。验证：`cargo test -p sim`、`-p waddles` 全过。

## 5. 已生成的区块

先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项（存档格式）。

- [x] 5.1 `Generated` 的记录、存取，`Streamer`、`save.rs`、`session.rs` 接线（D6）。验证：`scenario_mod_worldgen_save` 全过，`Generated` 有写进去读回来一样的单元测试。
- [x] 5.2 变异检查（存档）：读旧存档时不把改过的列算进去、写的时候不写新列，各做一次。验证：各有测试失败，改回后通过。
- [x] 5.3 自查、提交。验证：`cargo test -p world`、`-p client` 全过。

## 6. 截图和跑分

- [x] 6.1 client 的 `testmods` 特性和 `--ui-test worldgen:<ore|pillar>`；步骤出错时退出码 1。验证：带特性和不带特性都能编译；不带特性时这个视图报错退出。
- [x] 6.2 `bench_worldgen`（D8）。验证：三种情况各打印每列微秒数。

## 7. 收尾

- [x] 7.1 场景对照表写在 `review.md` 开头。验证：条数和规格一样，没有空着的。
- [x] 7.2 自查一次：测试没被削弱；通读 `git diff origin/main...HEAD` 找会崩、卡死、坏存档、展示时看得出来的问题。这三类返工，其余记 `debt.md`。验证：每条有结论。
- [x] 7.3 写 `debt.md`（Non-Goals 13 条、实施时记下的、欠着的性能验收）；`docs/总纲/计划.md`「进度」加一行；`modapi` 文档；踩坑单独提交。验证：13 条都在。
- [x] 7.4 拿 `merge.lock`，`git merge origin/main`，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`。推之前看 `git log --stat origin/main..HEAD`。验证：两半在同一个提交上全过。
- [ ] 7.5 端到端：`cargo build --release --workspace`，跑 `worldgen:ore`、`worldgen:pillar`（带 `testmods` 编的）和展示清单 16 个视图（`demo\run.ps1`），逐张看截图。验证：退出码都是 0，画面符合规格，没有个人信息。 （两个 worldgen 视图跑过、看过；16 个展示视图没跑，用户 2026-12-25 定了由规划会话在 main 上统一跑，见 debt.md）
- [x] 7.6 性能记一次：`bench_worldgen`、`bench_hooks` 四项（钉 P 核）、客户端 `--offscreen --bench 10 --preset 上次`，和 main 的记录比，写进 `bench.md`。验证：每项有数字，1.5 倍以上的处理掉。
- [x] 7.7 归档，照 `docs/冲刺.md` 合回 main 并推送，删分支、锁、worktree。验证：`git log --first-parent -1 origin/main` 是这次合并。
- [x] 7.8 收尾说明：做了什么、砍了什么、`debt.md` 要点、要用户定的事。验证：四样都有。
