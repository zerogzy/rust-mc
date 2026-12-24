# Tasks

本变更在三天冲刺里做，规矩见 `docs/冲刺.md` 的「临时例外」「几个会话同时做时的规矩」「第二波」，和本文件对不上时以它为准。

三件事先说清：

1. **时限和砍线**：最晚 2026-12-25 12:00 合回 main。12-25 07:00 时第 4 组还没过场景测试的，照 design.md「砍线」的顺序砍；09:00 起不再加功能，只收尾。砍了什么记进 `debt.md`。
2. **分工**：每组做一个功能，先场景测试、再实现，单项测试过了一起提交。功能和单元测试由主代理写；场景测试由子代理写，一个子代理一个测试文件，只看 `specs/`、`design.md` 和接口定义，不看实现，只写测试文件。规格每个场景一个测试，注释写「能力 / 需求 / 场景名」。冲刺例外：不派审查子代理，主代理收尾自查一次，写 `review.md`。没有要停下等用户的任务；要用户定的事写进收尾说明。
3. **守住**：不削弱测试；只在本 worktree 写；测试世界和临时目录用 `rmc-test-` 前缀并自己删；只按 PID 结束自己启动的进程；编译和跑测试之前看 `e2e.lock`，第一行是 `跑分` 的等它消失。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`；看 C 盘空闲（低于 60 GB 停下告诉用户）和空闲内存（低于 4 GB 时少开并行任务）。

单项测试：sim 用 `cargo test -p sim --lib --test scenario_mod_entity_ai --test scenario_mod_damage_events`；client 用 `cargo test -p client --bins <模块名>`；一组提交前跑改过的每个 crate 的全部测试，改了公开接口再加 `cargo check --workspace --all-targets`。

## 1. 准备

- [x] 1.1 建 worktree 和分支，复制不进 git 的运行文件。验证：`git status --short` 是空的，`run/mods/` 有 7 个 jar。
- [x] 1.2 读规则、查现状、查原版和 NeoForge 源码、查两个试点 jar 的字节码，写提案。验证：`openspec validate mod-entity-ai --strict` 通过，作为分支上的第一个提交。
- [ ] 1.3 第一次整仓编译（先数 `rustc` 进程，超过 10 个等）。验证：`cargo build --workspace` 有 `Finished`。
- [x] 1.4 在没改代码时记下「原有生物不受影响」要对照的数：种子固定，牛、狼、鸡各一只走 400 刻的位置、朝向、血量，写成测试里的常量（`crates/sim/tests/scenario_mod_entity_ai.rs` 的第一个测试，主代理写，因为只有改之前的代码能产出它）。验证：这个测试在没改的代码上通过。

## 2. Goal 系统、属性、字段（sim）

- [ ] 2.1 先读稳定性能审查必查项（`docs/review-and-testing.md`）：这组动每刻的生物更新，Goal 里的随机数只用 `Mobs` 的那一路，遍历顺序固定。验证：自查记录写进 `review.md` 的对应一节。
- [ ] 2.2 接口定义，没写的函数体用 `todo!()`：`mob/ai/`（`GoalBehaviour`、`GoalCtx`、`EntityRef`、标志）、`mob/attributes.rs`、`mob/ext.rs`（字段、附件、修饰符的存取）、`types.rs` 的新 `Goal`、`EntityClass` 方法、`Holder::Entity`、两条修饰符命令；`modapi` 导出；测试模组 `modtest::testai`（`rmc_test_ai`）；`modtest::Game` 能设玩家打不打得着。验证：`cargo check --workspace --all-targets` 通过。
- [ ] 2.3 派子代理往 `crates/sim/tests/scenario_mod_entity_ai.rs` 加 sim 能断言的全部场景（存档、渲染状态、Waddles 的除外）。验证：能编译，每个场景一个测试，实现前失败。
- [ ] 2.4 实现：选择器、上下文、内置 Goal、属性、字段、附件、`tick_one` 的分路；`hooks/entity.rs` 的换算和警告。选择器和属性算法写单元测试。验证：`cargo test -p sim --lib --test scenario_mod_entity_ai --test scenario_entity_goals` 全过，`scenario_entity_goals.rs` 一行没改。
- [ ] 2.5 提交前自查：`git diff --stat` 没有整文件换行变化；没有改已有测试的断言；共享文件只加必须的几行。验证：`cargo test -p sim`、`cargo test -p modtest`、`cargo test -p waddles` 全过；提交。

## 3. 伤害事件（sim 和 client 的调用方）

- [ ] 3.1 接口定义：`hooks/damage.rs` 的三个事件、`LivingDeath` 的两个新字段、`Cause` 的两个新值、`DamageBus`、`Player::hurt_in`、`Mobs::hurt_from`。`LivingDamagePost.actor` 改成 `entity`；先 grep 用到它的测试（`scenario_interaction_events.rs`），同一组里改成取 `entity` 里的玩家，断言不动。验证：`cargo check --workspace --all-targets` 通过。
- [ ] 3.2 派子代理写 `crates/sim/tests/scenario_mod_damage_events.rs`：`mod-damage-events` 除 Carry On 以外的场景。验证：能编译，每个场景一个测试，实现前失败。
- [ ] 3.3 实现；游戏里 `Player::hurt` 手上有世界的调用方全部换成 `hurt_in`（没有世界的两类见 design.md D9）；client 每刻同步 `bus`、执行命令。验证：`cargo test -p sim --test scenario_mod_damage_events --test scenario_interaction_events` 全过；`grep` 确认 client、sim 的非测试代码里剩下的 `.hurt(Cause` 只有那两类和 `main.rs` 的试玩视图。
- [ ] 3.4 提交前自查，同 2.5。验证：`cargo test -p sim`、`cargo test -p client --bins` 全过；提交。

## 4. 存档和渲染状态（client）

- [ ] 4.1 先读稳定性能审查必查项里存档那几条。接口定义：`MobData` 的三个可选字段、`back` 带事件总线；`RenderData`、`extract_render_state`。先 grep 用字面量建 `LivingEntityRenderState` 的测试，同一组里各加一行。验证：`cargo check --workspace --all-targets` 通过。
- [ ] 4.2 派子代理写 client 的 `#[cfg(test)]` 模块 `scenario_mod_entity_ai`：存档读回、旧存档、附件存档、修饰符存档、渲染状态。验证：能编译，每个场景一个测试，实现前失败。
- [ ] 4.3 实现。验证：`cargo test -p client --bins scenario_mod_entity_ai` 全过；拿本变更之前的一份测试存档读得回来。
- [ ] 4.4 提交前自查，同 2.5。验证：`cargo test -p client --bins`、`cargo test -p modapi` 全过；提交。

## 5. 试点和试玩视图

- [ ] 5.1 派两个子代理：`mods/waddles/tests/scenario_waddles_ai.rs`（「Waddles 企鹅接上 Goal 和字段」4 个场景）；client 的 `#[cfg(test)]` 模块 `scenario_carryon_hit`（「Carry On 受伤时放下」3 个场景）。验证：能编译，实现前失败。
- [ ] 5.2 Waddles 实现，数值逐个和字节码对。验证：`cargo test -p waddles` 全过，已有的测试没改断言；提交。
- [ ] 5.3 Carry On 实现。验证：`cargo test -p carryon`、`cargo test -p client --bins carryon` 全过；提交。
- [ ] 5.4 试玩视图 `--ui-test ai-play:<chase|guard>`（`crates/client/src/play_ai.rs`，走真实输入 `App::bind_event`，失败非 0 退出）和 client 的 `testmods` 特性。验证：带和不带特性都能编译；带特性的 release 客户端各跑一次，退出码 0；提交。

## 6. 收尾

- [ ] 6.1 场景对照表写在 `review.md` 开头：两份规格每个场景对应哪个测试。验证：表里场景数和规格一样。
- [ ] 6.2 自查一次（冲刺例外第 2 条）：对照表、通读 `git diff origin/main...HEAD`、试点数值和字节码抽查。只改会崩或卡死、坏存档或丢数据、展示看得出的三类，别的记 `debt.md`。验证：每条在 `review.md` 里有结论。
- [ ] 6.3 `debt.md`：design.md 的 Non-Goals 逐条，加上过时的两句规格、欠的性能验收、砍掉的东西。`docs/总纲/计划.md`「进度」的「模组接口」小节末尾加一行，单独提交。验证：13 条 Non-Goals 都找得到。
- [ ] 6.4 合最新的 main（`git merge origin/main`）。验证：`cargo build --workspace` 有 `Finished`，两个能力的场景测试全过。
- [ ] 6.5 全量测试两半，同一个提交：推分支等 CI（按完整哈希找运行）；本机 `pwsh tools/ci/test.ps1 -Local`。验证：CI 是 success，本机全过。
- [ ] 6.6 端到端：`cargo build --release --workspace`；拿 `e2e.lock` 跑 5.4 的视图；再跑展示清单 `pwsh C:\Users\12953\Desktop\rust-mc-wt\demo\run.ps1 -Root <本 worktree> -Who mod-entity-ai` 的 16 个视图。截图逐张看。验证：退出码都是 0，截图符合规格，没有缺失贴图和个人信息。
- [ ] 6.7 和 main 对照跑一次性能（`bench_hooks` 四项、客户端 `--offscreen --bench 10 --preset 上次`），记进 `bench.md`。慢 1.5 倍以上才处理。验证：每项有两边的数字。
- [ ] 6.8 踩坑记录（有才写），单独提交。
- [ ] 6.9 拿 `merge.lock`；main 有新提交先重做 6.4、6.5；归档；`git switch --detach origin/main`、`git merge --no-ff`、`git push origin HEAD:main`；删本地和远端分支、删锁。验证：`origin/main` 的最新提交是这个合并。
- [ ] 6.10 收尾说明：做了什么、怎么演示、`debt.md` 要点、要用户定的事。
