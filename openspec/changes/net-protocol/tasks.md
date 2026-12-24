# Tasks

先写接口，由子代理照规格写场景测试，主代理写实现和单元测试，单项测试通过后一起提交，接着做下一组。照 `docs/冲刺.md`「2026-12-25 当天的做法」和第五波的规矩：不派审查子代理，自查一次记进 `review.md`；不接进游戏，没有端到端和截图；性能收尾前记一次，写进 `bench.md`，不设线。本机只编自己的 crate，带 `-j 6`；`e2e.lock` 第一行是 `跑分` 时不编译。每组开始前 `git fetch origin`，main 有新合并就合进来。

砍线（来不及时先砍后面的）：群发里的 `tracking` 系列、功能开关检查、可跳过的包。砍了记进 `debt.md`。

测试文件都在 `crates/protocol/tests/`，每个需求的去处：

- `scenario_protocol_codec`：`基本类型的编码`、`包表`、`成包`。
- `scenario_protocol_phases`：`连接的阶段`、`阶段切换不乱序`、`通道分配`、`内存通道不编码`、`发送出错`。
- `scenario_protocol_session`：`登录`、`回到配置阶段`、`保活和延迟`、`断开`。
- `scenario_protocol_config`：`内置注册表的编号对照`、`数据驱动的注册表`、`标签、功能开关和同步配置`、`配置任务`。
- `scenario_protocol_payloads`：`注册模组消息`、`协商模组消息通道`、`收发模组消息`、`选择发给哪些玩家`。

## 1. 骨架和接口

- [x] 1.1 `crates/protocol` 骨架，全部公开类型和函数签名（design.md D1、D8）；`Identifier::get`。验证：`cargo check -p protocol --all-targets -j 6` 通过，`cargo test -p world --lib id -j 6` 通过。
- [x] 1.2 派五个子代理各写一个场景测试文件，只看规格、design.md 和接口。验证：能编译。

## 2. 编码、包表、连接

先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项。

- [x] 2.1 `buf`、`codec`、`uuid`、`component`（D1、D5）。验证：单元测试通过，含逐字节截断。
- [x] 2.2 `info`、`connection`：包表、成包、通道、栅栏、排队、编码出错（D3、D4、D5）。验证：单元测试通过，`scenario_protocol_codec` 全过。

## 3. 登录、配置、模组消息

- [x] 3.1 `registry`、`payload`、`negotiation`、`task`（D6、D7、D8）。验证：单元测试通过，协商的每条规则都有。
- [x] 3.2 `server`、`client`、`distributor`（D2、D6、D9、D10）。验证：五个场景测试文件全过。
- [x] 3.3 自查、提交。验证：`cargo test -p protocol -j 6` 全过；场景都有测试，没有削弱断言。

## 4. 基准程序

- [x] 4.1 `protocol_bench`（D11）。没有规格场景，不写场景测试。验证：三个子命令都能跑，输错参数以非 0 退出。
- [ ] 4.2 `bench.md`：常见包编码解码速度；注册表同步的字节和时间；从连上到进游戏的时间，内存、QUIC、WebSocket 各一份。跑之前写 `e2e.lock`，跑完删。验证：每格都有数字。

## 5. 收尾

- [ ] 5.1 `计划.md`「架构」第 6 节加一句（单独提交），`README.md` 加一行。验证：只改这两处。
- [x] 5.2 `联机拆分清单.md` 核对抽查后留在 `rust-mc-wt\demo\`。验证：抽 5 处对照代码无误。
- [ ] 5.3 自查一次：场景对照表写在 `review.md` 开头；通读 `git diff origin/main...HEAD`，找会崩、卡死、丢数据的。这几类返工，其余记 `debt.md`。验证：对照表条数和规格一样，每条有结论。
- [ ] 5.4 `git merge origin/main`，推分支跑 CI，本机跑 `cargo test -p protocol -p net -j 6`，这时不拿 `merge.lock`。推之前看 `git log --stat origin/main..HEAD`。验证：两半在同一个提交上全过。
- [ ] 5.5 拿 `merge.lock`，再合一次 main（代码有变就放锁重跑 5.4），归档，照 `docs/冲刺.md` 合回 main 并推送，删分支、锁、worktree。2026-12-25 22:00 到 2026-12-26 06:36 之间不合。验证：`git log --first-parent -1 origin/main` 是这次合并。
- [ ] 5.6 收尾说明：性能数字、下一步拆游戏要注意什么、要用户定的事。验证：三样都有。
