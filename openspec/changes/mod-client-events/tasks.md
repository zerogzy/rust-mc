# Tasks

1. 每组先写接口定义（函数体 `todo!()`），派子代理写场景测试，再写实现和单元测试，单项测试过了提交。失败的场景测试不单独提交。
2. 自查记录写在本变更目录的 `review.md`。
3. 标“需用户”的任务要先经用户同意；用户不在时停下那一项，接着做别的，在收尾说明里提出来。本变更没有这样的任务。

照 `docs/冲刺.md` 的临时例外：不派审查子代理，任务做完主代理自查一次；不逐组跑分；全量测试和端到端过了直接归档合回。最晚 2026-12-25 12:00 合回。

**砍线**：来不及时先砍第 5 组（世界线框），再砍第 4 组的冲突上下文，再砍第 3 组的层事件（锚点留着）。砍了的从规格里拿掉、记进 `debt.md`，收尾说明里写明。第 1、2、6 组不砍。2026-12-25 08:00 还没进第 7 组就开始砍。

每组开始前：`git fetch origin`，main 有新合并就 `git merge origin/main`；看 C 盘空闲（不到 60 GB 停下告诉用户）；看 `e2e.lock` 是不是 `跑分`（是就等）。cargo 用 PowerShell 跑。

场景测试的子代理只看 `specs/`、`design.md`、接口定义和公共测试辅助，不看实现；每个场景一个测试，函数上方注释写「能力 / 需求 / 场景名」；只写测试文件。

## 1. 客户端事件和模组界面（`mod-client-events` 前六条，`mod-screens` 前四条）

- [ ] 1.1 接口定义：`crates/modapi/src/client/event.rs`、`screen.rs`（D2、D5），`crates/client/src/screens.rs`、`gui/modui.rs` 的函数签名和测试用的小台子（菜单加模组界面加事件总线，不要窗口），`crates/modtest/src/ui.rs`。验证：`cargo check -p client --all-targets` 有 `Finished`。
- [ ] 1.2 派子代理写测试：总线的先后和取消、登记两次放 `crates/modapi/tests/scenario_mod_client_events.rs`；界面事件放 `crates/client/src/scenario_mod_client_events.rs`；模组界面放 `crates/client/src/scenario_mod_screens.rs`。验证：这十条需求的场景各有一个测试，能编译，现在是失败的。
- [ ] 1.3 实现和单元测试，接进 `main.rs`（输入前后、每帧开头、画界面前后、暂停）；菜单加“模组”页和按钮。验证：`cargo test -p modapi --lib --test scenario_mod_client_events`、`cargo test -p client --bins scenario_mod_` 里这些场景全过。
- [ ] 1.4 提交前自查（`git diff --stat` 行数对得上，没改已有测试的断言）并提交。验证：`cargo test -p modapi`、`-p modtest`、`-p client` 全过，`git status` 干净。

## 2. 客户端每刻和截图自测

- [ ] 2.1 接口定义：`ClientTickPre`、`ClientTickPost`；菜单页截图条件的纯函数（D9）。验证：`cargo check -p client --all-targets` 有 `Finished`。
- [ ] 2.2 派子代理写测试 `crates/client/src/scenario_mod_client_tick.rs`（每刻 3 个场景）；截图条件由主代理写单元测试，两个截图场景在端到端里验证。验证：能编译，现在是失败的。
- [ ] 2.3 实现、自查、提交。验证：`cargo test -p client`、`-p modapi` 全过，`git status` 干净。

## 3. HUD 的层

- [ ] 3.1 接口定义：`crates/modapi/src/client/gui_layer.rs`、`crates/client/src/gui/hudwalk.rs`（D6）。验证：`cargo check -p client --all-targets` 有 `Finished`。
- [ ] 3.2 派子代理写测试 `crates/client/src/scenario_mod_gui_layers.rs`（9 个场景）。验证：能编译，现在是失败的。
- [ ] 3.3 实现：完整顺序表、拆 `Gui::hud`、层事件、准星。“没有人订阅”的场景拿拆之前的画法逐顶点比。验证：3.2 的测试和已有的 `scenario_client_extensions`、`split_*` 全过。
- [ ] 3.4 自查、提交。验证：`cargo test -p client`、`-p modapi`、`-p appleskin` 全过，`git status` 干净。

## 4. 按键

- [ ] 4.1 接口定义：`KeyModifier`、`KeyConflictContext`、`KeyMapping` 的新方法，`modkeys::on_input_with`，`Options.mod_key_modifiers`（D7）。验证：`cargo check -p client --all-targets` 有 `Finished`。
- [ ] 4.2 派子代理写测试 `crates/client/src/scenario_mod_key_modifiers.rs`（12 个场景）。验证：能编译，现在是失败的。
- [ ] 4.3 实现、自查、提交。验证：`cargo test -p client`、`-p modapi`、`-p carryon` 全过，`git status` 干净。

## 5. 世界线框

- [ ] 5.1 接口定义：`crates/modapi/src/client/level_stage.rs`、`crates/client/src/stagelines.rs`（D8）。验证：`cargo check -p client --all-targets` 有 `Finished`。
- [ ] 5.2 派子代理写测试 `crates/client/src/scenario_mod_level_stage.rs`（3 个场景）。验证：能编译，现在是失败的。
- [ ] 5.3 实现、自查、提交。验证：`cargo test -p client`、`-p modapi` 全过，`git status` 干净。

## 6. 试点 Mouse Tweaks 设置界面

- [ ] 6.1 `config.rs` 加 `debug`、`save`；`screen.rs` 照 `ConfigScreen` 的字节码移植并登记（D10）。验证：`cargo check -p client --all-targets` 有 `Finished`。
- [ ] 6.2 派子代理写测试 `crates/client/src/scenario_mousetweaks_config_screen.rs`（4 个场景），配置目录用 `rmc-test-` 临时目录。验证：4 个场景各有一个测试并且通过；已有的 `scenario_mousetweaks*` 照旧全过。
- [ ] 6.3 自查、提交。验证：`cargo test -p mousetweaks`、`-p client` 全过，`git status` 干净。

## 7. 收尾

- [ ] 7.1 试玩和截图视图（D9）：`ui-play:config`、`ui-play:world`、`ui-demo`。验证：三个命令能跑完、出截图、退出码 0。
- [ ] 7.2 自查一次，写 `review.md`：场景对照表（规格的每个场景对应哪个测试）；通读 `git diff origin/main...HEAD` 找会崩的、卡死的、展示看得出来的；抽查 `ConfigScreen` 的数值。查出这三类就返工，别的记 `debt.md`。验证：表里的场景数和规格一样，没有空着的。
- [ ] 7.3 写 `debt.md`：design.md 的 Non-Goals 10 条、D3 和 D7 的偏差、做的时候发现的。`docs/总纲/计划.md`「进度」的「模组接口」末尾加一行，单独提交；踩坑记录有就写。验证：都在。
- [ ] 7.4 拿 `merge.lock`，`git merge origin/main`，再跑全量测试两半：推分支等 CI（按完整哈希找运行），本机 `pwsh tools/ci/test.ps1 -Local`。推之前看 `git log --stat origin/main..HEAD`。验证：两半在同一个提交上都过。
- [ ] 7.5 端到端：`cargo build --release --workspace`，看 `client.exe` 的修改时间；跑 7.1 的三个视图、`--ui-test keys`、`--ui-test in:pause`，和展示清单的 16 个视图（`demo\run.ps1 -Root <本 worktree> -Who mod-client-events`），逐张看截图；和 main 对照跑一次 `bench_hooks` 四项和客户端 `--bench`，记进 `bench.md`。跑之前拿 `e2e.lock`。验证：截图符合规格，没有一项比 main 慢 1.5 倍以上。
- [ ] 7.6 归档（`/openspec-archive-change mod-client-events`），照 `docs/冲刺.md` 的步骤合回 main、推送、确认推上去了再删分支和 `merge.lock`。验证：`origin/main` 上有合并提交，两个新能力在 `openspec/specs/` 里。
- [ ] 7.7 收尾说明：做了什么；要用户定的事（旧规格的三处窄约束要不要去掉、并成一套）；怎么演示；欠的账。
