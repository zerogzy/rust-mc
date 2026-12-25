# Tasks

照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」「临时例外」做：场景测试由子代理写（一个子代理一个测试文件），功能由主代理写；不派审查子代理，任务做完后主代理自查一次；收尾不跑端到端和客户端跑分，`bench_hooks` 和 main 对照一次。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`。cargo 命令都走排队脚本。

## 1. 聊天和信息

- [ ] 1.1 `tree.rs`：`usage`、只在专用服务器注册的标记；`Host` 加 `players`、`send_to`、`player_limit`、`dedicated`、`more_usage`（都有默认实现）
- [ ] 1.2 `cmd/chat.rs`：`help`、`list`、`me`、`msg`/`tell`/`w`、`version`；消息参数不到 2 级时不解析选择器、256 字上限；从 `UNDONE` 删掉
- [ ] 1.3 `cmd/profile.rs`：`fetchprofile`；`Uuid` 参数
- [ ] 1.4 场景测试 `crates/sim/tests/scenario_chat_commands.rs`（需求「help 命令」前四个场景、「list」「me」「msg、tell、w」「version」「fetchprofile」）
- [ ] 1.5 `cargo test -p sim` 通过，提交

## 2. 调试

- [ ] 2.1 `cmd/debug.rs`：`debug start/stop`、`jfr`、`perf`；`exec.rs` 的跟踪点和 `debug function`；`Host::debug_dir`
- [ ] 2.2 场景测试 `crates/sim/tests/scenario_debug_commands.rs`（需求「debug」「perf」「jfr」）
- [ ] 2.3 `cargo test -p sim` 通过，提交

## 3. 数据包名单

- [ ] 3.1 `modjar::pack`：包的 id、说明；`packs.rs`：名单、自动启用、次序；`Commands` 存取名单
- [ ] 3.2 `cmd/datapack.rs`；加引号的字符串参数；从 `UNDONE` 删掉
- [ ] 3.3 `session.rs`：结构和命令引擎用同一份启用的包
- [ ] 3.4 场景测试 `crates/sim/tests/scenario_datapacks.rs`（需求「数据包的启用和停用」除结构以外、「datapack 命令」）
- [ ] 3.5 `cargo test -p sim`、`cargo test -p modjar` 通过，提交

## 4. 数值提供器

- [ ] 4.1 `numbers.rs`、`conditions.rs`；`Library` 从包和官方 jar 读
- [ ] 4.2 `cmd/compute.rs`；从 `UNDONE` 删掉
- [ ] 4.3 场景测试 `crates/sim/tests/scenario_compute.rs`（需求「compute 命令」「数值提供器」；读官方 jar 的那条加进 `tools/ci` 的本机清单）
- [ ] 4.4 `cargo test -p sim` 通过，提交

## 5. FTB 指令和聊天栏

- [ ] 5.1 模组分发器的 `usage`；`essentials.rs`：照 jar 的指令树；`commands.rs`：看权限、解析报错、`/help` 走引擎、补全
- [ ] 5.2 `/open`、`/give_me_kit`、`/kit` 照 jar 对齐（三个新子命令、时长、放不下掉地上、颜色）
- [ ] 5.3 场景测试 `crates/client/src/scenario_ftb_commands.rs`（需求「FTB 指令的权限和名字」「套件指令照 jar」、「help 命令」后两个场景、「停用的包里的结构」）
- [ ] 5.4 `cargo test -p client --lib` 里 `scenario_ftb_commands`、`scenario_mod_commands`、`scenario_vanilla_commands` 通过，提交

## 6. 视图

- [ ] 6.1 试玩视图 `commands:chat`（`client/src/command_play.rs`，走真实输入打命令）：`/help`、`/list`、`/me`、`/msg @s`、`/version`、`/datapack list`、`/compute`、`/open crafting`、不允许作弊时 `/heal`；跑一次看截图（拿 `e2e.lock`，第一行 `截图`）
- [ ] 6.2 提交

## 7. 收尾

- [ ] 7.1 自查一次：场景对照表、通读 `git diff origin/main...HEAD`、数值抽查原版源码、变异检查；写 `review.md`
- [ ] 7.2 `bench_hooks` 和 main 对照一次，写 `bench.md`；没做的写 `debt.md`
- [ ] 7.3 `git fetch origin`、`git merge origin/main`；推分支让 CI 跑，本机 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过
- [ ] 7.4 拿 `merge.lock`：归档、`git merge --no-ff` 合回 main、推送、删分支、放锁
- [ ] 7.5 收尾说明 `rust-mc-wt\demo\commands-chat收尾说明.md`，留言板追加一行（含"接口："和给命令乙的 `commands-core` 要改的话）
