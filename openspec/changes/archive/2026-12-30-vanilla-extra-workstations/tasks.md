# 任务

每组是一个功能：先写场景测试，再写实现和单元测试，单项测试通过后一起提交。审查记录写在 `review.md`。

## 1. 框架

- [x] 1.1 接口：`BellRing` 事件、`vanilla_tab_accept` 两个页名、`Rules::fuel_in`。验证：`cargo check` 通过。
- [x] 1.2 派子代理按 `specs/vanilla-extra-workstations` 写场景测试：`mods/vanilla_extra/tests/scenario/workstations.rs`、要官方 jar 的 `workstations_jar.rs`（加进 `tools/ci/test.ps1`），「不装就没有」放 `crates/sim`，「贴图读得到」放 `crates/client/src/scenario_vanilla_extra.rs`，「截图」留到 3.2。验证：编得过，因为没有实现而失败。
- [x] 1.3 模组补的原版方块：掉落表读官方 jar，标签重建。验证：「掉自己」「要镐的」「用对工具挖得快」通过，`cargo test -p sim --lib`、`-p world --lib` 通过。

## 2. 方块

- [x] 2.1 烟熏炉、高炉：注册、燃料减半、配方、冒烟和声音。验证：需求「烟熏炉和高炉」的场景通过。
- [x] 2.2 其余七种：注册、放置、形状、右键、讲台的信号。验证：需求「九种工作方块」「放置和形状」「讲台的状态」「没有界面的工作方块」「挖掉和合成」的场景通过。
- [x] 2.3 钟：`isProperHit`、`BellRing`。验证：需求「敲钟」的场景通过，现有断言了钟的测试照旧通过。
- [x] 2.4 提交前自查：每个场景有测试、注释写明场景名，没有改弱已有断言。验证：`git diff` 里测试文件没有删掉的断言。
- [x] 2.5 源码对照：派只读子代理对照 design.md 列的 26.3 类。验证：`review.md` 里有意见和处理。

## 3. 收尾

- [x] 3.1 截图脚本 `workstations.json`。验证：离屏跑得出截图，退出码 0。
- [x] 3.2 看截图：先写下原版该是什么样，白天夜里、远近、炉子连拍 8 张，逐条对。验证：`review.md` 里有清单和结果。
- [x] 3.3 统一审查：功能审查、稳定性能审查各派一个子代理，先写场景对照表。验证：没有采纳的、要改实现的意见。
- [x] 3.4 合最新的 main，全量测试（CI 两个 job、本机那一半）。验证：全部通过，已知时好时坏的按规划会话 12-29 21:40 的名单。
- [x] 3.5 归档，合回 main，在留言板写出 main 的提交号。验证：`git log main` 有合并提交。
