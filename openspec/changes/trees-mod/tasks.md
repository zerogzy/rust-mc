# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate trees-mod --strict` 通过。

## 2. 底层照原版

- [x] 2.1 `TreeGrower` 照抄，`place_feature` 抽出来；测试 `sim` 的 `scenario -- vanilla_saplings::`（要 jar 的加进 `tools/ci/test.ps1`）。
- [x] 2.2 树叶照原版画、花草不摆、落叶粒子照原版；测试 `world` 的 `scenario_foliage_look`（没有壳的外观单独一个程序）、`scenario_shaderpack_mesh`（有壳的）、`client` 的落叶测试。

## 3. 模组

- [x] 3.1 `TreeRules`、`FoliageLook` 两个接口。
- [x] 3.2 `mods/trees`：分段长、整棵倒；`trees_grow_and_topple` 挪进模组；`real_earth` 依赖它；`modlist`、README、计划.md。

## 4. 收尾

- [ ] 4.1 自查，写 `review.md`、`debt.md`；截图：不装时的树林、装上时的树林；合 origin/main，两半全量在同一个提交上通过；归档、合回。
