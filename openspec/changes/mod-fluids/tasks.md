# Tasks

三天冲刺第三波的变更，例外和几个会话同时做的规矩以 `docs/冲刺.md` 为准：不派审查子代理，任务做完主代理自查一次；不逐组跑分；全量和端到端过了自己归档合回。最晚 2026-12-25 10:00 合回 main。

**砍线**：2026-12-25 08:00 还没提交的整组砍掉，先砍远景的贴图（4.2 的后半）和"被推着走"，再砍发射器。第 2、3 组和近景的画面不砍。砍了的场景从规格里删掉，记进 `debt.md`。

**每组开始前三件事**：`git fetch origin`，main 有新的合并就 `git merge origin/main`；C 盘空闲不到 60 GB 停下告诉用户；`e2e.lock` 第一行是 `跑分` 时不编译、不跑测试。

场景测试由子代理写：只看 `specs/`、`design.md`、接口定义和公共测试辅助，不看实现；一个子代理只写一个文件；测试注释按「能力 / 需求 / 场景名」写。单元测试和功能由主代理写。cargo 用 PowerShell 跑，改代码时点名测试程序，提交前跑这一组改过的 crate 的全部测试；改了公开接口再跑 `cargo check --workspace --all-targets`。

## 1. 准备

- [x] 1.1 建 worktree，复制不进 git 的运行文件（`run/presets/上次.json`、`run/mods/`、`shaders/vanilla/`）。验证：三处都在，`git status` 干净。
- [x] 1.2 第一次整仓编译：`cargo build --workspace`。验证：输出里有 `Finished`。
- [x] 1.3 改流动代码之前，写水和岩浆的对照测试（`crates/sim/tests/fluid_baseline.rs`），用现在的代码算出基准存进仓库。验证：`cargo test -p sim --test fluid_baseline` 通过；基准里水和岩浆都流过坑和台阶。提交。

## 2. 登记和流动

- [x] 2.1 全部接口的定义（design.md D1、D2、D5、D6），没实现的函数体写 `todo!()`；`modapi` 导出；`crates/modtest/src/testfluid.rs` 放三种测试流体。验证：`cargo check --workspace --all-targets` 通过。
- [x] 2.2 同时派子代理写场景测试，各写一个文件：sim `scenario_mod_fluids`（登记、流动、发射器、存档里 sim 能测的）、sim `scenario_mod_fluids_player`（玩家的移动）、client `scenario_mod_fluids`（桶、画面、存档）。验证：规格每个场景有一个测试（「水和岩浆照旧」是 1.3 的），能编译。
- [x] 2.3 实现登记和流动。验证：`cargo test -p sim --lib --test fluid_baseline --test scenario_mod_fluids` 里登记和流动的场景全过，原有的流体单元测试全过。
- [x] 2.4 跑 `cargo test -p world`、`-p sim`、`-p modtest`，提交。验证：全过，`cargo build --workspace` 有 `Finished`。

## 3. 桶和玩家

- [x] 3.1 实现桶（`use_bucket`、`scoop`、`pour`、`interact.rs`、轻松建造）。验证：桶的 7 个场景全过。
- [x] 3.2 实现玩家在模组流体里的移动。验证：玩家的 5 个场景和 `fluid_baseline`、原有的玩家单元测试全过。
- [x] 3.3 跑 `cargo test -p sim`、`-p client`，提交。验证：全过。

## 4. 画面

- [x] 4.1 网格带上编号，`register_fluid_model`，贴图和材质。验证：画面的 5 个场景和 `cargo test -p world`、`-p assets` 全过。
- [x] 4.2 着色器近景、远景（远景没截图，材质由 `crates/modtest/tests/fluid_far.rs` 查）。验证：`cargo test -p gfx` 全过（着色器能编译），4.3 的截图里颜色对。
- [x] 4.3 视图 `--ui-test fluids:show`（一排：三种流体的源、流开的样子、隔玻璃的、旁边放水和岩浆）和 `fluids-play:<pour|scoop|walk>`（真实输入：拿桶右键倒出来等它流开、空桶舀回来、走进去）。验证：release 客户端 `--offscreen --preset 上次` 各截一张，逐张看过，和规格一致。
- [x] 4.4 跑 `cargo test -p client`、`-p modapi`、`-p modtest`，提交。验证：全过。

## 5. 收尾

- [x] 5.1 自查一次写 `review.md`：场景对照表、通读 `git diff main...HEAD`、数值抽查；没修的记 `debt.md`；`docs/总纲/计划.md` 的进度加一行。验证：两份文件在，规格每个场景在表里有测试名。
- [x] 5.2 （全量在 `1ec873a` 上：CI 运行 51624047772 和本机都过）拿 `merge.lock`，合最新的 `origin/main`，推分支跑 CI；本机 `pwsh tools/ci/test.ps1 -Local`。验证：同一个提交两半都过。
- [x] 5.3（规划会话在代码相同的 `951fdbd` 上跑的，见 `debt.md` 第 15 条）端到端：自己的 4 个视图和展示清单 16 个视图。验证：逐张看过。
- [ ] 5.4（没做：同一决定，见 `debt.md` 第 14 条）和 main 对照跑一次分（`bench_hooks` 四项、客户端 `--bench`），记 `bench.md`。验证：没有慢到 1.5 倍以上的。
- [x] 5.5 归档、合回 main、推送、删分支、放锁、写收尾说明。验证：`origin/main` 上有合并提交，CI 过。
