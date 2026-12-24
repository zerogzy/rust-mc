# Tasks

本变更在三天冲刺里做，规矩见 `docs/冲刺.md` 的「临时例外」「几个会话同时做时的规矩」「第二波」，和本文件对不上时以它为准。

三件事先说清：

1. **时限和砍线**：最晚 2026-12-25 02:00 合回 main。12-24 22:00 时第 4 组（粒子的客户端）还没过场景测试的，砍掉 design.md D9 里除 `sonic_boom`、`entity_effect`、`heart`、`smoke`、`large_smoke`、`flame`、`poof`、`cloud`、`crit`、`soul`、`explosion`、`explosion_emitter` 以外的原版粒子；24:00 还没过的，砍掉第 5 组的试玩视图以外的画面打磨。砍了什么记进 `debt.md`。注册效果、注册粒子、四个命令、试点不砍。
2. **分工**：功能由主代理写。场景测试由子代理写，一个子代理一个测试文件，只看 `specs/`、`design.md` 和接口定义，不看实现，只写测试文件。规格每个场景一个测试，注释写「能力 / 需求 / 场景名」。
3. **守住**：不削弱测试；只在本 worktree 写；测试世界和临时目录用 `rmc-test-` 前缀并自己删；只按 PID 结束自己启动的进程；编译和跑测试之前看 `e2e.lock`，第一行是 `跑分` 的等它消失。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`；看 C 盘空闲，低于 60 GB 停下告诉用户。

单项测试：sim 用 `cargo test -p sim --lib --test scenario_mod_effects`；client 用 `cargo test -p client --bins <模块名>`；一组提交前跑改过的每个 crate 的全部测试，改了公开接口再加 `cargo check --workspace --all-targets`。

## 1. 准备

- [x] 1.1 建 worktree 和分支，复制不进 git 的运行文件。验证：`git status --short` 是空的，`run/mods/` 有 7 个 jar。
- [x] 1.2 读规则、查现状、查原版源码和 jar 字节码，写提案。验证：`openspec validate mod-effects-particles --strict` 通过，作为分支上的第一个提交。
- [x] 1.3 第一次整仓编译（先数 `rustc` 进程，超过 10 个等）。验证：`cargo build --workspace` 有 `Finished`。

## 2. 效果和命令（sim）

- [x] 2.1 接口定义，函数体能编译即可（没写的用 `todo!()`）：`crates/sim/src/effect.rs`（D1～D3、D5）、`crates/sim/src/particle.rs`（D9 的类型注册和命令数据）、`Cmd` 的新命令和构造函数、`Registrar::mob_effect`、`Registrar::particle_type`、`Vitals::flags`、`Mob::effects`、`Level::later`、`Why::Summoned`；`crates/modapi` 末尾加导出；`crates/modtest/src/testfx.rs` 放测试模组的效果（`bleeding`、`fuse`、`midas`、`marked`）和粒子（`ember`、`ghost`），以及注册会失败的几个测试模组。验证：`cargo check --workspace --all-targets` 通过。
- [x] 2.2 派子代理写 `crates/sim/tests/scenario_mod_effects.rs`：`mod-effects` 的「注册状态效果」「效果的每刻回调」「加效果的命令和开关」（画图标的除外）「给生物加和去效果」「延后执行命令」「生成生物的命令」「爆炸的命令」（伤玩家、伤生物的除外）「冻结的命令」，图标和翻译键的位置；`mod-particles` 的「注册粒子类型」（样子的除外）和「效果冒的粒子」（看世界事件）。验证：能编译，每个场景一个测试。
- [x] 2.3 实现和单元测试。验证：`cargo test -p sim --lib --test scenario_mod_effects` 全过。
- [x] 2.4 提交前自查：`git diff --stat` 没有整文件换行变化；没有改已有测试的断言；共用文件只加必须的几行。验证：`cargo test -p sim`、`cargo test -p modtest` 全过；提交。

## 3. 客户端执行、存档、图标、虚弱

- [x] 3.1 派子代理写 client 的 `#[cfg(test)]` 模块 `scenario_mod_effects`：图标不画和分排、从 jar 读图标和名字、存档三个场景、虚弱两个场景、爆炸伤生物和玩家、重生后玩家命令丢掉。验证：能编译，每个场景一个测试。
- [x] 3.2 实现：`hooks::apply` 接新命令；`camera.rs` 里执行顺序（D6、D8）、效果回调的命令、重生时清队列；`gui/vitals.rs` 的开关和分排；`save.rs` 的两个字段；`interact.rs` 的虚弱。验证：`cargo test -p client --bins scenario_mod_effects` 全过。
- [x] 3.3 提交前自查，同 2.4。验证：`cargo test -p client --bins` 全过；提交。

## 4. 粒子（client）

- [x] 4.1 接口定义：`crates/modapi/src/client/particle.rs`（`ParticleProvider`、`ParticleCtx`、`SpriteParticle`、`register_particle_provider`）；`crates/client/src/particles.rs` 的 `Particles`（放、走一刻、画）、定义和贴图的读取函数。验证：`cargo check --workspace --all-targets` 通过。
- [x] 4.2 派子代理写 client 的 `#[cfg(test)]` 模块 `scenario_mod_particles`：`mod-particles` 里 2.2 没写的场景。要读原版 jar 的单独标出来。验证：能编译，每个场景一个测试。
- [x] 4.3 实现和单元测试；原版粒子逐个对照 `reference/原版源码-26.3` 的粒子类，文件头写来源。读原版 jar 的测试同一个提交加进 `tools/ci/test.ps1` 的本机清单，找不到 jar 时失败。验证：`cargo test -p client --bins scenario_mod_particles` 全过。
- [x] 4.4 提交前自查，同 2.4。验证：`cargo test -p client --bins`、`cargo test -p modapi`、`cargo test -p assets` 全过；提交。

## 5. 试点 Spooky Foods 和试玩视图

- [x] 5.1 派子代理写 `mods/ls_spooky_foods/tests/scenario_spooky_rest.rs`（「Spooky Foods 吃完后的其余分支」7 个场景），并照字节码更新 `scenario_ls_spooky_foods.rs` 里两处断言旧行为的地方：对药水以外的命令直接 panic 的辅助函数、必得效果对照表里的岩浆曲奇（延后 80 刻）和泥巴面包（多了虚弱）。这两处原来断言的是“没移植”，不算削弱；别的断言不动。验证：能编译，现在跑新场景是失败的。
- [x] 5.2 实现（D13）：`table.rs`、`lib.rs`，数值逐个和字节码对。验证：`cargo test -p ls_spooky_foods`、`cargo test -p client --bins scenario_ls_spooky_foods` 全过。
- [x] 5.3 试玩视图 `--ui-test effects-play:<cookie|cake|steak|bowl>`（`crates/client/src/play_effects.rs`，走真实输入吃掉，照 `play_eat.rs`；出错非 0 退出）和 `--ui-test effects:show`（一排原版粒子、带效果的生物）。验证：debug 或 release 客户端各跑一次，退出码 0。
- [x] 5.4 提交前自查，同 2.4，另外看 `git status` 里没有 jar 和解出来的文件。验证：都满足；提交。

## 6. 收尾

- [x] 6.1 场景对照表写在 `review.md` 开头：两份规格每个场景对应哪个测试。验证：表里场景数和规格一样。
- [x] 6.2 自查一次，不派审查子代理（例外第 2 条）：对照表、通读 `git diff main...HEAD`、试点数值和字节码抽查。只改会崩或卡死、坏存档或丢数据、展示看得出的三类，别的记 `debt.md`。验证：每条在 `review.md` 里有结论。
- [x] 6.3 `debt.md`：design.md 的 Non-Goals 逐条，加上欠的性能验收、`ls-spooky-foods` 规格里过时的那句、砍掉的东西。`docs/总纲/计划.md`「进度」的「模组接口」小节末尾加一行，单独提交。验证：12 条 Non-Goals 都找得到。
- [x] 6.4 合最新的 main（`git merge origin/main`）。验证：`cargo build --workspace` 有 `Finished`，两个能力的场景测试全过。
- [x] 6.5 全量测试两半，同一个提交：推分支等 CI（按完整哈希找运行）；本机 `pwsh tools/ci/test.ps1 -Local`。验证：CI 是 success，本机全过。
- [x] 6.6 端到端：`cargo build --release --workspace`；拿 `e2e.lock` 跑 5.3 的视图；再跑 `pwsh C:\Users\12953\Desktop\rust-mc-wt\demo\run.ps1 -Root <本 worktree> -Who mod-effects-particles` 的 16 个视图。截图逐张看。验证：退出码都是 0，截图符合规格，没有缺失贴图和个人信息。
- [x] 6.7 和 main 对照跑一次性能（`bench_hooks` 四项、客户端 `--offscreen --bench 10 --preset 上次`），记进 `bench.md`。慢 1.5 倍以上才处理。验证：每项有两边的数字。
- [x] 6.8 踩坑记录（有才写），单独提交。
- [x] 6.9 归档、合回 main：main 有新提交先重做 6.4、6.5；拿 `merge.lock`；归档；`git switch --detach origin/main`、`git merge --no-ff`、`git push origin HEAD:main`；删本地和远端分支、删锁。验证：`origin/main` 的最新提交是这个合并。
- [x] 6.10 收尾说明：做了什么、怎么演示、`debt.md` 要点、要用户定的事。
