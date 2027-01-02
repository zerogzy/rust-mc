# Tasks

每组一个功能，先写场景测试，再写实现和单元测试，单项通过后一起提交，再做下一组。审查记录写在本目录 review.md。标「需用户」的任务先经用户同意或由用户完成。

## 1. 换块的三阶段形状更新

- [x] 1.1 先读稳定性能审查必查项，搜旧接口断言，主代理定义回调、深度入口与测试模组记录。验证：默认实现兼容现有实现者，列出测试辅助调用点。
- [x] 1.2 子代理只看规格、设计、接口和测试辅助，在 crates/sim/tests/scenario/block_behavior.rs 用 watcher、toggle 和测试世界写三个集成场景。验证：cargo test -p sim --test scenario -- block_behavior:: 可编译，新场景因缺实现失败。
- [x] 1.3 移植 hooks.rs、update.rs 和 redstone.rs，补单测。验证：cargo test -p sim --lib、cargo test -p modtest --lib 和本能力全部场景通过。
- [x] 1.4 主代理自查场景注释、断言删除行、热路径、确定性和稳定性，检查依赖调用。验证：cargo test -p sim -p modtest --no-fail-fast 和 cargo check --workspace --all-targets 通过，红石、活塞、漏斗及科技机器网络回归无新增失败，按组提交。
- [x] 1.5 只读子代理按组差异逐方法逐分支对照设计列出的源码。验证：review.md 有处理结果，采纳意见单独提交。

## 2. 收尾

- [x] 2.1 写场景对照表，独立只读审查提案至 HEAD 的全部差异，按规则逐条处理和复审。验证：没有采纳的实现修改待审，记录含轮次与提交。
- [x] 2.2 第 1 轮审查返工，红石线（设计决策 4）。先在 block_behavior.rs 写场景「放下即带电的红石线」，同层和阶梯各一组，再改 changed 的返回值，在放置时的 wire_strength 里补三阶段。另在 sim 单元测试（不装模组）里写同样两组，并断言亮着放下的侦测器不向旁边的栅栏发形状更新。验证：新场景改前失败、改后通过，cargo test -p sim --test scenario -- block_behavior:: vanilla_redstone:: 和 cargo test -p sim --lib 通过。
- [x] 2.3 第 1 轮审查返工，重入上限和栈（设计决策 5）。测试模组加一个方块，间接回调里翻转自己，可选经 set 或 edits().set 写。两种写法都在 8 MB 线程里跑。place.rs 的 indirect_write_limits 断言的是旧设计的拒写，改成断言满 512 层时写入成功、不发形状更新，预算为 0 时不再调嵌套的间接回调。新建 crates/server/build.rs，给单人的服务端线程写 stack_size。验证：两种写法都能结束，三阶段最深 512 层，回调次数不超过预算，栈用量打印出来且不超过 2 MB。一排照西邻换态的测试方块，最西一格以深度 512 换态后，东边第 512 格跟着变、第 513 格不变（上限没有提前截断）。编好的 server.exe 用 dumpbin /headers 看到栈保留 0x800000。
- [x] 2.4 第 1 轮审查返工，其余。destroy_block 返回写入是否成功，补测试：移除回调把这一格换成别的方块时返回 false、仍发 BlockBroken。docs/待办.md 记下 JavaBlock 不转发 updateIndirectNeighbourShapes。验证：cargo test -p sim -p modtest --no-fail-fast 和 cargo check --workspace --all-targets 通过，2.2、2.3、2.4 的 sim 改动合在一个提交里（d5733d5b7），server 和 modapi、待办的改动各自提交（e540b9c90、239214a82），再按 2.1 复审。
- [ ] 2.5 合入最新 main 后全量测试。验证：同一提交 CI release 和 test 通过，本机经 cargo-slot 运行 pwsh tools/ci/test.ps1 -Local 通过，核对耗时。无须窗口或 GPU 的场景，不另跑截图。
- [ ] 2.6 报告结果，交合车会话归档合并。验证：交接文件含提交、测试、审查位置和协议结论，发出 merge_ready。
