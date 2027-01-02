# Tasks

每组一个功能，先写场景测试，再写实现和单元测试，单项通过后一起提交，再做下一组。审查记录写在本目录 review.md。标「需用户」的任务先经用户同意或由用户完成。

## 1. 换块的三阶段形状更新

- [ ] 1.1 先读稳定性能审查必查项，搜旧接口断言，主代理定义回调、深度入口与测试模组记录。验证：默认实现兼容现有实现者，列出测试辅助调用点。
- [ ] 1.2 子代理只看规格、设计、接口和测试辅助，在 crates/sim/tests/scenario/block_behavior.rs 用 watcher、toggle 和测试世界写三个集成场景。验证：cargo test -p sim --test scenario -- block_behavior:: 可编译，新场景因缺实现失败。
- [ ] 1.3 移植 hooks.rs、update.rs 和 redstone.rs，补单测。验证：cargo test -p sim --lib、cargo test -p modtest --lib 和本能力全部场景通过。
- [ ] 1.4 主代理自查场景注释、断言删除行、热路径、确定性和稳定性，检查依赖调用。验证：cargo test -p sim -p modtest --no-fail-fast 和 cargo check --workspace --all-targets 通过，红石、活塞、漏斗及科技机器网络回归无新增失败，按组提交。
- [ ] 1.5 只读子代理按组差异逐方法逐分支对照设计列出的源码。验证：review.md 有处理结果，采纳意见单独提交。

## 2. 收尾

- [ ] 2.1 写场景对照表，独立只读审查提案至 HEAD 的全部差异，按规则逐条处理和复审。验证：没有采纳的实现修改待审，记录含轮次与提交。
- [ ] 2.2 合入最新 main 后全量测试。验证：同一提交 CI release 和 test 通过，本机经 cargo-slot 运行 pwsh tools/ci/test.ps1 -Local 通过，核对耗时。无须窗口或 GPU 的场景，不另跑截图。
- [ ] 2.3 报告结果，交合车会话归档合并。验证：交接文件含提交、测试、审查位置和协议结论，发出 merge_ready。
