# Tasks

每组一个功能，先场景测试再实现和单元测试，单项通过一起提交再下一组。文件移动单独提交。审查写本目录 review.md。标需用户的任务先经用户同意或由用户完成。

## 1. 真实声音场景

本组只搬既有测试，Horizon 没有本项目的模组 jar 测试可移植。

- [x] 1.1 不写新场景测试，使用现有 waddles / 叫声 / 四个声音都解得出来。核对 audio、waddles 两个测试入口和本地清单，记录原文件对象。验证：旧场景有四个事件、文件内容、采样和缺 jar 失败断言，迁移前新位置没有测试。
- [x] 1.2 接入开发依赖后单独迁移 jar_waddles_sounds.rs 并同步编译入口和本机半套路径，再另改注释。验证：移动提交 R100，cargo test --locked -p waddles --test integration 全过，包括 four_sounds_decode。
- [x] 1.3 主代理对照场景注释、测试删除行、登记归属。验证：去除注释前后代码逐字节相同，没有场景漏跑或断言削弱，发现问题已改完。

- [x] 1.4 首轮全量 CI 发现 game 间接依赖声音。改为模组内独立测试包，保留原有 no_graphics 回归检查。验证：cargo test --locked -p game -p waddles -p waddles_audio_tests --test integration --test jar_waddles_sounds 五项全过，除注释和仓库路径深度外代码一致。Horizon 无适用的本项目测试包可移植。

## 2. 收尾

本组只验证测试迁移，Horizon 无适用移植，无游戏端到端或性能变化。

- [x] 2.1 对提案提交到 HEAD 做统一功能与稳定性能审查。验证：review.md 有逐条处理，末轮无采纳的实现修改。
- [x] 2.2 合入最新 main 后运行 CI 和经 cargo-slot.ps1 的 test.ps1 -Local。验证：同一头两个 CI 作业和本地半套通过，已知偶发单列。
- [x] 2.3 报告规划并交接合车归档。验证：严格校验通过，交接文件含头提交、CI 编号、两半结果、冲突、协议和存档说明，已发送 merge_ready。
