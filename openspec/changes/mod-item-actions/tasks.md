# Tasks

三天冲刺第二波的变更，例外和几个会话同时做的规矩以 `docs/冲刺.md` 为准：不派审查子代理，任务做完主代理自查一次；不逐组跑分；全量和端到端过了自己归档合回。最晚 2026-12-25 02:00 合回 main。

**砍线**：2026-12-25 00:00 还没提交的组整组砍掉，先砍第 6 组（查放置状态），再砍第 5 组（旋转镜像），再砍第 4 组（吃完的完整语义）。第 2、3 组不砍。砍了的场景从规格里删掉，记进 `debt.md`。

**每组开始前三件事**：`git fetch origin`，main 有新的合并就 `git merge origin/main`；C 盘空闲不到 60 GB 停下告诉用户；`e2e.lock` 第一行是 `跑分` 时不编译、不跑测试。

场景测试由子代理写：只看 `specs/`、`design.md`、接口定义和公共测试辅助，不看实现；一个子代理只写一个文件；测试注释按「能力 / 需求 / 场景名」写。单元测试和功能由主代理写。cargo 用 PowerShell 跑，改代码时点名测试程序，提交前跑这一组改过的 crate 的全部测试；改了公开接口再跑 `cargo check --workspace --all-targets`。

## 1. 准备

- [x] 1.1 建 worktree，复制不进 git 的运行文件（`run/presets/上次.json`、`run/mods/`、`shaders/vanilla/`）。验证：三处都在，`git status` 干净。
- [ ] 1.2 第一次整仓编译：`cargo build --workspace`。验证：输出里有 `Finished`。

## 2. 接口定义、燃料、提示文字

- [ ] 2.1 全部接口的定义（design.md D1～D8），还没实现的函数体写 `todo!()`；`modapi` 导出；`crates/modtest/src/testaction.rs` 放规格里用到的测试物品和方块。验证：`cargo check --workspace --all-targets` 通过。
- [ ] 2.2 同时派子代理写场景测试，各写一个文件：client `scenario_item_actions_use`（右键方块、对空使用、右键生物、耐久前两条）、client `scenario_item_actions_eat`（吃完的完整语义、提示文字、轻松建造镜像）、sim `scenario_mod_item_actions`（耐久后两条、燃料、旋转镜像前三条、查放置状态）、client `scenario_item_actions_pilots`（窗户和家具试点，读 jar 的语言文件，加进 `tools/ci/test.ps1` 的本机清单）。验证：规格每个场景有一个测试，能编译。
- [ ] 2.3 实现燃料和提示文字，窗户 `Hammer`、`Key`、`ToolTip` 试点。验证：`cargo test -p sim --lib --test scenario_mod_item_actions` 的燃料场景、client 的提示文字场景和试点的提示、燃料场景通过；`cargo test -p world`、`cargo test -p mcwwindows` 通过。
- [ ] 2.4 提交。没实现的接口先不进这个提交，或者实现到能过。验证：`cargo build --workspace` 有 `Finished`，`git diff --stat` 行数对得上。

## 3. 使用、右键生物、耐久

- [ ] 3.1 实现 `use_on`、`use_item`、`interact_living_entity`、`hurt_and_break` 和 `interact.rs` 的三处接线，写单元测试。验证：`cargo test -p client --bins scenario_item_actions_use` 全过，sim 的耐久场景通过。
- [ ] 3.2 提交前跑 `cargo test -p sim`、`cargo test -p client`、`cargo test -p modtest`，提交。验证：全过，工作区干净。

## 4. 吃完的完整语义

- [ ] 4.1 实现 `finish_using` 和 `eat` 的接线。验证：`scenario_item_actions_eat` 的 4 个场景和原有的 `scenario_item_behavior`（sim、client）、`scenario_ls_spooky_foods` 全过。
- [ ] 4.2 跑 `cargo test -p sim`、`cargo test -p client`，提交。验证：全过。

## 5. 旋转和镜像

- [ ] 5.1 实现 `sim::turn::rotate_state`、`mirror_state`，换掉调用方，窗户和柜台照 jar 写 `rotate`、`mirror`。验证：旋转镜像的场景（sim、client、试点）全过；`rg "world::turn::"` 在 `crates/*/src` 里只剩 `sim/src/turn.rs` 里的。
- [ ] 5.2 跑 `cargo test -p sim`、`-p client`、`-p mcwwindows`、`-p mcwfurnitures`，提交。验证：全过。

## 6. 处理器里查放置状态

- [ ] 6.1 实现 `Ctx::placement`、`Ctx::survives`，`UseItemOn` 加 `point`、`inside`。验证：查放置状态的 5 个场景全过。
- [ ] 6.2 跑 `cargo test -p sim`、`-p client`、`-p modtest`、`-p mcwfurnitures`，提交。验证：全过。

## 7. 收尾

- [ ] 7.1 试玩视图 `--ui-test item-actions-play:<hammer|tooltip>`：走真实右键，用窗户的锤子换一扇窗户的样式；物品栏里鼠标停在锤子上看提示。验证：能编译，步骤出错时退出码 1。
- [ ] 7.2 场景对照表写在 `review.md` 开头：规格每个场景对应的测试名。验证：条数和规格一样，没有空着的。
- [ ] 7.3 自查一次：测试没被削弱；通读 `git diff main...HEAD`，找会崩、卡死、坏存档、展示时看得出来的问题；抽查 jar 字节码数值。结果写进 `review.md`，这三类返工，其余记 `debt.md`。验证：每条有结论。
- [ ] 7.4 写 `debt.md`（Non-Goals 13 条、实施时记下的、欠着的性能验收）；`docs/总纲/计划.md`「进度」的「模组接口」加一行；踩坑有的话单独提交。验证：Non-Goals 每条都在。
- [ ] 7.5 拿 `merge.lock`，`git merge origin/main`，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`。推之前看一遍 `git log --stat origin/main..HEAD`。验证：两半在同一个提交上全过。
- [ ] 7.6 端到端：`cargo build --release --workspace`，跑自己的试玩视图和展示清单 16 个视图（`demo\run.ps1`），逐张看截图。验证：退出码都是 0，画面符合规格，没有个人信息。
- [ ] 7.7 性能对照一次：`bench_hooks` 四项（钉 P 核）、客户端 `--offscreen --bench 10 --preset 上次`，和 main 的记录比，写进 `bench.md`。验证：每项有两边数字，1.5 倍以上的处理掉。
- [ ] 7.8 归档，照 `docs/冲刺.md` 合回 main 并推送，删分支、锁、worktree。验证：`git log --first-parent -1 origin/main` 是这次合并。
- [ ] 7.9 收尾说明：做了什么、砍了什么、`debt.md` 要点、`getBurnTime` 在 26.3 不起作用这件事。验证：四样都有。
