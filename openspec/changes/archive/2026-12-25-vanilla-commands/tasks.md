# Tasks

第四波的变更，照 `docs/冲刺.md`「临时例外」「2026-12-25 当天的做法」和 `第四波范围.md` 的规矩做：不派审查子代理；场景测试由子代理写，一个子代理只写一个文件；收尾不跑端到端和跑分。在 worktree `rust-mc-wt\commands` 里做，每组开始前 `git fetch origin`，main 有新合并就先合进来。本机编译带 `-j 4`。

砍线：来不及时从后往前砍——第 5 组的视图，`title` 的画面，`effect`、`playsound`、`particle`。第 2、3 组和试点不砍。

场景测试按「能力 / 需求 / 场景名」写注释，规格里每个场景一个测试。测试目录用 `rmc-test-` 前缀，测完自己删。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，作为分支上的第一个提交。验证：`openspec validate vanilla-commands --strict` 通过。

## 2. 命令引擎（能力 `commands-core`，除聊天栏和存档）

- [x] 2.1 接口定义：`sim/src/commands/`（D1、D2）、`modtest::commandhost`。验证：`cargo check -p modtest` 通过。
- [x] 2.2 派子代理写场景测试：`scenario_commands_core.rs`（命令树、`execute` 三条、选择器）、`scenario_commands_data.rs`（存储、记分板、标签、引擎没有的内容）、`scenario_commands_world.rs`（改世界、改玩家、输出）。验证：每个场景一个测试，能编译。
- [x] 2.3 导出 `vanilla_ids.txt`（D5）。验证：单元测试检查引擎的原版生物都在清单里。
- [x] 2.4 实现 NBT 文字和路径、命令树、参数、选择器、执行队列、各命令，和单元测试。验证：三个场景测试程序全过。

## 3. 函数文件（能力 `commands-functions`，除游戏里每刻跑）

- [x] 3.1 接口定义：`modjar::pack`、`commands::function`（D3、D6）。验证：同 2.1。
- [x] 3.2 派子代理写 `scenario_commands_functions.rs`。验证：同 2.2。
- [x] 3.3 实现读包、解析、标签、宏、`return`、`schedule`、每刻、缺口清单。验证：场景测试全过。
- [x] 3.4 试点测试 `jar_factory_mechanics.rs`，加进 `tools/ci/test.ps1` 的本机清单；清单输出写进本目录的 `gaps.md`。验证：196 个全过；找不到 jar 时测试失败。
- [x] 3.5 自查，`cargo test -p sim -p modjar` 没有新的失败，第 2、3 组提交。验证：`git status` 干净。

## 4. 客户端接入

- [x] 4.1 接口定义：`client/src/vanilla_commands.rs`（宿主、存档、标题）。验证：`cargo check -p client` 通过。
- [x] 4.2 派子代理写 client 的 `scenario_vanilla_commands`：「聊天栏执行原版命令」「命令数据随存档保存」「游戏里每刻跑」的 6 个场景。验证：同 2.2。
- [x] 4.3 实现：聊天栏、补全、每刻、时间、存档、标题的画面。验证：场景测试全过；`cargo test -p client` 没有新的失败，现有指令测试没有改断言。
- [x] 4.4 自查并提交。验证：`git status` 干净。

## 5. 测试数据包和视图

- [x] 5.1 自己写的测试数据包放 `crates/client/testdata/datapacks/rmc_demo/`：每刻跑的函数、`execute if score`、宏、`schedule`、标题。加视图 `commands:show`，在临时世界里装上它、跑一段、截图。验证：跑一次，看截图，标题、方块、分数的文字和预期一致。
- [x] 5.2 提交。验证：`git status` 干净。

## 6. 收尾

- [x] 6.1 主代理自查一次（规格每个场景有测试、测试没有削弱；通读 `git diff main...HEAD`；抽查对照原版的数值），写 `review.md`；没做的写 `debt.md`（含没跑的端到端和跑分）。验证：查出的三类问题都改了，单项测试通过。
- [x] 6.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`。验证：两半在同一个提交上通过。（提交 `d7e96d1`：CI 运行 51654418255 通过；本机 `-Local` 220 过、0 失败。）
- [x] 6.3 拿 `merge.lock`，归档，合回 main，推送，删分支。2026-12-25 22:00 到 2026-12-26 06:36 之间不合。验证：main 上的 CI 通过。
