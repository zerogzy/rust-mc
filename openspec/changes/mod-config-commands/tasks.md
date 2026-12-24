# Tasks

每组是一个功能。组内先写接口定义（函数体 `todo!()`），派子代理写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。标“需用户”的任务，要先经用户同意或由用户完成。

本变更在三天冲刺第二波里做，例外和几个会话同时做的规矩见 `docs/冲刺.md`（和本文件对不上时以它为准）：不排源码对照、逐组跑分、测波动；不派审查子代理，任务做完主代理自查一次；测试子代理一个只写一个测试文件，可以同时派几个；全量测试和端到端过了不等用户确认，直接归档合回 main。在 worktree `C:\Users\12953\Desktop\rust-mc-wt\config` 里做。每组开始前 `git fetch origin`，main 有新合并就先 `git merge origin/main`。

砍线：最晚 2026-12-25 02:00 合回 main。2026-12-25 00:00 还没开始的组不再开始，记进 `debt.md`，直接去第 8 组。从后往前砍：第 7 组先砍 `place` 和 `debug`、再整组砍，然后砍第 4 组；第 2、3、5、6 组不砍。

场景测试由子代理写：只看本变更的 `specs/`、`design.md` 和接口定义，不看实现；可以读公共测试辅助和各场景测试文件开头的辅助函数。规格里每个场景对应一个测试，注释按「能力 / 需求 / 场景名」写。写文件的测试只写 `rmc-test-` 前缀的临时目录，测完自己删。

单项测试点名测试程序，cargo 用 PowerShell 跑：sim 用 `cargo test -p sim --lib --test scenario_mod_config`；模组用 `cargo test -p <模组> --lib --test scenario_mod_config`；client 的场景测试是 `#[cfg(test)]` 模块，用 `cargo test -p client --bins scenario_mod_commands`。一组提交前跑改过的每个 crate 的全部测试，不相干的包同时跑。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，作为分支上的第一个提交。验证：`openspec validate mod-config-commands --strict` 通过。

## 2. 配置接口（能力 `mod-config`）

- [x] 2.1 接口定义：`sim/src/hooks/config.rs`（D1、D2）、`modapi` 重新导出、`modtest::ConfigDir`；函数体 `todo!()`。验证：`cargo build --workspace` 有 `Finished`。
- [x] 2.2 派子代理写 `crates/sim/tests/scenario_mod_config.rs`：前 7 条需求（声明配置项～自己格式的配置文件）的 21 个场景。验证：每个场景一个测试；能编译；现在失败。
- [x] 2.3 实现和单元测试：声明和校验、toml 读写（`config/toml.rs`）、改正、备份、`load_configs`。单元测试覆盖 Java 双精度数写法、字符串转义、注释归属、多级分类。验证：场景测试全过；`cargo test -p sim` 没有新的失败。
- [x] 2.4 客户端接入：`paths::config()`、`hooks::load` 里加载、`--config`、`.gitignore`；「客户端的配置目录」的 2 个场景由同一个子代理写成 client 里的测试。验证：`cargo test -p client --bins scenario_mod_config` 通过。
- [x] 2.5 自查并提交。验证：`git status` 干净。

## 3. AppleSkin、Waddles、Mouse Tweaks 读配置

- [x] 3.1 接口定义：三个模组的配置结构，`EntityClass::should_drop_loot_by`。验证：`cargo build --workspace` 有 `Finished`。
- [x] 3.2 派三个子代理，各写一个模组的 `tests/scenario_mod_config.rs`（AppleSkin 5 个、Waddles 2 个、Mouse Tweaks 4 个场景）。验证：同 2.2。
- [x] 3.3 实现和单元测试（D4）。验证：三个模组和 sim 的全部测试通过，现有场景测试没有改断言。
- [x] 3.4 自查并提交，一个模组一个提交。验证：`git status` 干净。

## 4. Carry On 读配置

- [x] 4.1 接口定义：`haul::Rules`、`legacy_haul_rules`、模组的配置结构（D5）。验证：`cargo build --workspace` 有 `Finished`。
- [x] 4.2 派子代理写场景测试：「Carry On 的配置文件」2 个和画法 2 个放 `mods/carryon/tests/scenario_mod_config.rs`，搬运的 7 个放 client 的 `scenario_carryon_config`。验证：同 2.2。
- [x] 4.3 实现和单元测试。验证：`cargo test -p sim -p carryon -p client` 没有新的失败，现有搬运测试没有改断言。
- [x] 4.4 自查并提交。验证：`git status` 干净。

## 5. 指令接口（能力 `mod-commands`）

- [x] 5.1 接口定义：`sim/src/hooks/command.rs`（D6、D7）、`modapi` 重新导出。验证：`cargo build --workspace` 有 `Finished`。
- [x] 5.2 派子代理写 `crates/sim/tests/scenario_mod_commands.rs`：前 6 条需求（注册指令～补全）的 18 个场景。验证：同 2.2。
- [x] 5.3 实现和单元测试：读取器、节点合并、解析、错误、选择器、补全。验证：场景测试全过；`cargo test -p sim` 没有新的失败。
- [x] 5.4 自查并提交。验证：`git status` 干净。

## 6. 聊天栏接入

- [x] 6.1 接口定义：client 里分发和补全的函数，能不建窗口就测。验证：`cargo build --workspace` 有 `Finished`。
- [x] 6.2 派子代理写 client 的 `scenario_mod_commands`：「聊天栏接入」的 7 个场景。验证：同 2.2。
- [x] 6.3 实现（D8）。验证：场景测试全过；`cargo test -p client` 没有新的失败。
- [x] 6.4 自查并提交。验证：`git status` 干净。

## 7. `/carryon`

- [x] 7.1 接口定义：`Cmd::LegacyCarryClear`、`Cmd::LegacyCarryPlace`、`CommandContext::legacy_carry`；模组里注册指令树。验证：`cargo build --workspace` 有 `Finished`。
- [x] 7.2 派子代理写 client 的 `scenario_carryon_command`：「Carry On 的指令」的 7 个场景。验证：同 2.2。
- [x] 7.3 实现（D9），含 `drop_carry` 没有空位时掉成物品。验证：场景测试全过；`cargo test -p sim -p carryon -p client` 没有新的失败。
- [x] 7.4 自查并提交。验证：`git status` 干净。

## 8. 收尾

- [ ] 8.1 主代理自查：场景对照表（每个场景对应哪个测试）、通读 `git diff main...HEAD` 找会崩、会坏存档、看得出来的问题，抽查配置项和注释与 jar 字节码一致，写 `review.md`；没做的写 `debt.md`。验证：对照表没有空格；采纳的问题都改完、单项测试通过。
- [ ] 8.2 端到端测试视图 `--ui-test config-commands`（D10）。验证：release 客户端 `--offscreen --preset 上次 --config <临时目录>` 跑完退出码 0，截图逐张看过，结果写进 `review.md`。
- [ ] 8.3 合最新的 main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，同一个提交。新的读本机文件的测试先加进清单。验证：两半都全绿。
- [ ] 8.4 端到端：`cargo build --release --workspace`；8.2 的视图和展示清单 16 个视图（`demo\run.ps1`）。验证：都跑完，截图逐张看过。
- [ ] 8.5 和 main 对照跑一次性能：`bench_hooks` 四项、客户端 `--bench`，写 `bench.md`。验证：没有哪项慢到 1.5 倍；有就先处理。
- [ ] 8.6 归档变更，照 `docs/冲刺.md` 拿 `merge.lock` 合回 main、推送、删分支和 worktree。验证：origin/main 含合并提交，`openspec validate --specs --strict` 通过，锁文件已删。
- [ ] 8.7 写收尾说明：做了什么、测试和性能结果、没做的、要用户定的事（单人玩家的权限等级）。验证：说明发给用户。
