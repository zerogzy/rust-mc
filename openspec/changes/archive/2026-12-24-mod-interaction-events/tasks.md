# Tasks

每组是一个功能。组内先写接口定义（函数体 `todo!()`），派子代理写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。标“需用户”的任务，要先经用户同意或由用户完成。

本变更在三天冲刺里做，例外和几个会话同时做的规矩见 `docs/冲刺.md`（和本文件对不上时以它为准）：不排源码对照、逐组跑分、测波动；不派审查子代理，任务做完主代理自查一次；测试子代理一个只做一件事、可以同时派几个；全量测试和端到端过了不等用户确认，直接归档合回 main。它在自己的 worktree `C:\Users\12953\Desktop\rust-mc-wt\interaction` 里做，不等 `mod-item-blockentity` 合回。

和 `mod-item-blockentity` 的衔接：只有第 5 组要用它的东西（它 4.6 的提交，在帮手分支 `change/mod-item-blockentity-be` 上，里面有 `crates/sim/src/block_entity.rs`）。组的先后改成 2、3、4、6、7、8、9，最后做第 5 组。做第 5 组之前：`mod-item-blockentity` 合回 main 了就 `git merge origin/main`；没合回、但帮手分支上已经有 4.6 的提交，就 `git merge change/mod-item-blockentity-be`；两样都没有，先做 10.1、10.3 和 10.8 的底稿，每 10 分钟看一次，到 22:00 还没有就照 D16 砍掉第 5 组。合过帮手分支的，要等 `mod-item-blockentity` 合回 main 以后才能做 10.4 起的几项（从 10.4 起照 `docs/冲刺.md` 用 `merge.lock`）。

目标是 2026-12-25 00:00 前合回 main。开始每一组之前看一眼时间：过了 2026-12-24 22:00 就不再开新的组，还没开始的整组砍掉、记进 `debt.md`，直接去第 10 组；砍法见 design.md D16（从后往前，第 2 组和第 10 组不砍）。

场景测试交给子代理写：子代理只看本变更的 `specs/`、`design.md` 和这一组的接口定义，不看实现代码，可以读公共测试辅助（`crates/modtest`、`crates/client/src/testkit.rs`、各场景测试文件开头的辅助函数）。规格里每个场景对应一个测试，测试函数上的注释按「能力 / 需求 / 场景名」写。测试模组写在测试文件里（照 `crates/sim/tests/scenario_mod_events.rs`），不加进 `modlist::ALL`。子代理在后台写测试时，主代理读这一组要照的原版和 NeoForge 源码，把实现要点记下来，不改子代理会编译到的文件。

单项测试的命令点名测试程序，cargo 用 PowerShell 跑：sim 用 `cargo test -p sim --lib --test scenario_<能力>`；client 的场景测试是 `#[cfg(test)]` 模块，用 `cargo test -p client --bins scenario_<能力>`。一组提交前跑这一组改过的每个 crate 的全部测试。

全程守住：不为了让测试通过而削弱测试；没有模组订阅新事件、不交新命令时行为逐项不变，写死的搬运（`crates/sim/src/haul.rs`、`interact.rs` 的 `lift`、`put`）行为不变；存档格式不动；不往主工作区 `C:\Users\12953\Desktop\rust-mc` 和 `C:\Users\12953\Desktop\rust-mc-wt\client-ui` 写任何东西（`reference/` 从主工作区只读），不碰 `rust-mc-wt\main`、`rust-mc-wt\dev-tools`；模组 jar 只用 `javap` 和解压读，不执行；测试只结束自己启动的进程（按 PID），测试世界和临时目录用 `rmc-test-` 前缀；新代码尽量放新文件，`Hooks` 的字段、`Registrar` 的方法、`Cmd` 的变体、`modapi` 的导出只在末尾加（design.md D15）。

让路：跑端到端或跑分之前，先在 `C:\Users\12953\Desktop\rust-mc-wt\e2e.lock` 写一行（哪条线、几点开始），跑完删掉；每次编译、跑测试之前先看这个文件，在就等它消失。文件已经在、而且是别的线写的，就等，不抢。

## 1. 准备

- [x] 1.1 确认本 worktree：在 `C:\Users\12953\Desktop\rust-mc-wt\interaction` 里，分支是 `change/mod-interaction-events`，`git status` 干净。验证：`git branch --show-current` 是本分支。
- [x] 1.2 合进最新的 main：`git fetch origin`，`git merge origin/main`（不用 rebase）。验证：`git log --oneline -3` 看得到最新的 main，`openspec list` 里有本变更。`crates/sim/src/block_entity.rs`（`mod-item-blockentity` 加的）这时还没有，做第 5 组之前才合进来，见开头的衔接。
- [x] 1.3 读 `CLAUDE.md`、`docs/冲刺.md`、`docs/review-and-testing.md` 和本变更的 proposal.md、design.md、三份 `specs/`。验证：说得出三个能力、每一组对应哪些需求、砍组的规矩和收尾的顺序。
- [x] 1.4 确认不进 git 的运行文件都在本 worktree 里：`run/presets/上次.json`、`run/mods/`（窗户的 jar）、`shaders/vanilla/`。缺的从主工作区复制（只复制，不改原件）。别的变更合回 main 以后，本机那一半测试会要它们的试点 jar，到时从 `C:\Users\12953\Desktop\rust-mc-wt\jars\` 复制。验证：三处都有。
- [x] 1.5 确认能编：照 `docs/冲刺.md` 先看锁、数 `rustc` 进程，再 `cargo build --workspace`。验证：输出里有 `Finished`。
- [x] 1.6 对照第 1 段合回以后的代码，看 design.md 里写的现状还对不对：`Ctx`、`Cmd`、`Hooks` 的形状，`interact.rs` 的 `start_use`、`start_attack`、`destroy_progress`，`hooks.rs` 的 `apply`，`camera.rs` 的 `respawn`，`entities.rs` 的捡起循环。对不上的先改 design.md（单独提交），不改要求的直接改，要删场景或放宽的停下报告用户（需用户）。验证：对过的结论写进 `review.md` 开头，一行一处。

## 2. 右键实体、攻击实体（能力 `interaction-events`）

- [x] 2.1 接口定义，函数体 `todo!()`：新文件 `crates/sim/src/hooks/interaction.rs` 放 `EntityInteract`、`AttackEntity`（design.md D1、D3）；`Hooks` 末尾加两张处理器表，`freeze` 的排序和 `has` 带上；`crates/modapi` 末尾加导出。验证：`cargo build --workspace` 有 `Finished`。
- [x] 2.2 派子代理写场景测试：client 的 `#[cfg(test)]` 模块 `scenario_interaction_events`（新文件），规格「没有处理器时行为不变」「右键实体事件」「攻击实体事件」三个需求的 11 个场景。`testkit.rs` 里缺的辅助（对着生物右键、左键，搬起东西）由主代理先补好接口。验证：11 个场景各有一个测试；能编译；两个“不订阅时……照常”的场景现在就通过（守的是现有行为），要事件触发才成立的场景现在失败。
- [x] 2.3 实现和单元测试：`interact.rs` 的 `start_use` 里在 `touch` 之前触发 `EntityInteract`，`start_attack` 里在 `strike` 之前触发 `AttackEntity`，取消的处理照 D4；没人订阅时走的路和现在逐行一样。在 `crates/client/src/main.rs` 加试玩视图 `--ui-test interaction-play:<carry|hit|toss>`（照 `windows-play` 的做法走真实输入：`carry` 潜行空手右键箱子搬起来、转身、右键放下；`hit` 打一只羊一下；`toss` 丢 1 个圆石再走过去捡回来），第 10 组端到端用。实现前对照 `reference/NeoForge-26.3` 的 `CommonHooks.onInteractEntity`、`onPlayerAttackTarget` 和原版 `MultiPlayerGameMode.attack`、`interact`。验证：`cargo test -p client --bins scenario_interaction_events`、`cargo test -p sim`、`cargo test -p modtest` 全过；`cargo test -p client` 没有新的失败。
- [x] 2.4 提交前自查并提交：`git diff --stat` 行数对得上（没有整文件换行变化）；没有改已有测试的断言；新代码在新文件或末尾；`cargo build --workspace` 有 `Finished`。提交说明照 `CLAUDE.md` 的格式，关联写 `mod-interaction-events` 第 2 组。验证：`git status` 干净，`git log -1 --stat` 里只有这一组的文件。

## 3. 挖掘速度（能力 `interaction-events`）

- [x] 3.1 接口定义，函数体 `todo!()`：`interaction.rs` 加 `BreakSpeed`；`Hooks` 末尾加表；`modapi` 末尾加导出。验证：`cargo build --workspace` 有 `Finished`。
- [x] 3.2 派子代理写场景测试：加进 client 的 `scenario_interaction_events`，规格「挖掘速度事件」的 4 个场景。验证：4 个场景各有一个测试；能编译；现在失败。
- [x] 3.3 实现和单元测试：`destroy_progress` 照 D5 改（从 `continue_destroy` 把 `lv`、`w` 传进来；硬度小于 0 不触发，硬度 0 也触发，取消返回 0）。实现前对照原版 `BlockBehaviour.getDestroyProgress`、NeoForge `EventHooks.getBreakSpeed`。验证：`cargo test -p client --bins scenario_interaction_events` 全过；`cargo test -p client` 没有新的失败。
- [x] 3.4 提交前自查并提交：同 2.4，关联写第 3 组。验证：`git status` 干净。

## 4. 受伤、死亡、重生（能力 `interaction-events`）

- [x] 4.1 接口定义，函数体 `todo!()`：`interaction.rs` 加 `LivingDamagePost`、`LivingDeath`、`PlayerClone`；`Player` 加只在内存里的受伤表（D6）；sim 里放“每刻分发”的函数，client 的 `hooks.rs` 末尾和 `modtest::Game::tick` 都调它；`camera.rs` 的 `respawn` 留旧位置和旧附件。先 grep `crates mods` 里按字段构造或整个比较 `Player` 的地方，一起补。验证：`cargo build --workspace` 有 `Finished`。
- [x] 4.2 派子代理写场景测试：规格「玩家受伤事件」「死亡事件」「玩家重生事件」的 9 个场景。能用 `modtest::Game` 推的（生物死亡在掉落之前、摔伤、命令扣血、玩家死亡）放 `crates/sim/tests/scenario_interaction_events.rs`，要走重生的放 client 的 `scenario_interaction_events`。验证：9 个场景各有一个测试；能编译；现在失败。
- [x] 4.3 实现和单元测试：`Player::hurt` 记账；分发的先后是受伤、死亡、重生，然后才是玩家每刻事件；生物的 `LivingDeath` 在 `crates/sim/src/mob/mod.rs` 触发 `MobDrops` 之前。实现前对照 NeoForge 的 `LivingDamageEvent.Post`、`CommonHooks.onLivingDeath`、`EventHooks.onPlayerClone` 的触发位置。验证：`cargo test -p sim --lib --test scenario_interaction_events`、`cargo test -p client --bins scenario_interaction_events`、`cargo test -p modtest` 全过。
- [x] 4.4 提交前自查并提交：同 2.4；另外确认存档没变（`Player` 的新字段不进存档，`save.rs` 没有改动）。关联写第 4 组。验证：都满足，`git status` 干净。

## 5. 读方块实体、整格拿走、摆放（能力 `world-access`）

- [x] 5.1 接口定义，函数体 `todo!()`：`Ctx::block_entity`（D8）；`Cmd` 末尾加 `RemoveBlock`、`SetBlockEntity`（D9）。先 grep `crates mods` 里所有匹配 `Cmd` 的地方（含 `for_player`、client 的 `apply`、`modtest::Game::apply`、各模组），补上分支。验证：`cargo build --workspace` 有 `Finished`。
- [x] 5.2 派子代理写场景测试 `crates/sim/tests/scenario_world_access.rs`：规格「处理器读方块实体」「整格拿走」「摆放并装回方块实体」的 12 个场景。验证：12 个场景各有一个测试；能编译；现在失败。
- [x] 5.3 实现和单元测试：`haul.rs` 的 `Edits::lift` 里去掉方块实体、换成流体留下的方块那一段抽成不带 `movable` 判断的内部函数，`lift` 和 `RemoveBlock` 都调它；`SetBlockEntity` 复用 `set_load`；两条都在 `Edits::exec` 里执行；`modtest::Game::apply` 跟上。实现前对照原版 `Level.removeBlock`、`removeBlockEntity`、`BlockEntity.loadStatic`。验证：`cargo test -p sim --lib --test scenario_world_access`、`cargo test -p modtest` 全过；`cargo test -p sim`、`cargo test -p client`（含现有搬运的测试）没有新的失败。
- [x] 5.4 提交前自查并提交：同 2.4，关联写第 5 组。验证：`git status` 干净。

## 6. 去掉效果、放声音、挥手（能力 `world-access`）

- [x] 6.1 接口定义，函数体 `todo!()`：`Cmd` 末尾加 `RemoveEffect`、`PlaySound`、`Swing`（D10）；挥手要的那条世界事件；同 5.1 补全匹配 `Cmd` 和世界事件的地方。验证：`cargo build --workspace` 有 `Finished`。
- [x] 6.2 派子代理写场景测试：规格「去掉效果」「放声音」「挥手」的 6 个场景，前 5 个放 `crates/sim/tests/scenario_world_access.rs`，挥手放 client 的 `#[cfg(test)]` 模块 `scenario_world_access`。验证：6 个场景各有一个测试；能编译；现在失败。
- [x] 6.3 实现和单元测试：client 的 `apply` 和 `modtest::Game::apply` 去掉效果；`Edits::exec` 把放声音转给 `Level::sound_at`；`camera.rs` 处理世界事件的地方开始挥手。验证：`cargo test -p sim --lib --test scenario_world_access`、`cargo test -p client --bins scenario_world_access`、`cargo test -p modtest` 全过。
- [x] 6.4 提交前自查并提交：同 2.4，关联写第 6 组。验证：`git status` 干净。

## 7. 生物的拿走和放回（能力 `world-access`）

- [x] 7.1 接口定义，函数体 `todo!()`：`Cmd` 末尾加 `RemoveMob`、`AddMob`（D11，`Mob` 照 `Shared` 的做法包一层）；`Level` 上只在内存里的待办表；同 5.1 补全匹配 `Cmd` 的地方。验证：`cargo build --workspace` 有 `Finished`。
- [x] 7.2 派子代理写场景测试：规格「生物的拿走和放回」的 3 个场景，加进 `crates/sim/tests/scenario_world_access.rs`（`modtest::Game` 推不动右键实体事件的话放 client 的 `scenario_world_access`）。验证：3 个场景各有一个测试；能编译；现在失败。
- [x] 7.3 实现和单元测试：命令执行时进待办表；`Mobs` 每刻更新开头取走执行；`haul.rs` 的 `Mobs::lift`、`set_beast` 抽出公共部分，它们自己的行为不变；不触发生物生成、掉落、死亡事件。实现前对照原版 `Entity.remove`、`ServerLevel.addFreshEntity`。验证：这一组的场景测试全过；`cargo test -p sim`、`cargo test -p client` 没有新的失败。
- [x] 7.4 提交前自查并提交：同 2.4，关联写第 7 组。验证：`git status` 干净。

## 8. 捡起、丢出（能力 `interaction-events`）

- [x] 8.1 接口定义，函数体 `todo!()`：`interaction.rs` 加 `TriState`、`ItemEntityPickupPre`、`ItemEntityPickupPost`、`ItemToss`；`Hooks` 末尾加表；`modapi` 末尾加导出；client `hooks.rs` 末尾放丢出的辅助函数。验证：`cargo build --workspace` 有 `Finished`。
- [x] 8.2 派子代理写场景测试：加进 client 的 `scenario_interaction_events`，规格「捡起物品事件」「丢出物品事件」的 7 个场景。验证：7 个场景各有一个测试；能编译；现在失败。
- [x] 8.3 实现和单元测试：`entities.rs` 捡起循环照 D7 的三步；`main.rs` 三处 `fx.world.throw` 换成辅助函数。实现前对照 NeoForge 的 `ItemEntity.java.patch`（`playerTouch`）和 `CommonHooks.onPlayerTossEvent`。验证：`cargo test -p client --bins scenario_interaction_events` 全过；`cargo test -p client` 没有新的失败。
- [x] 8.4 提交前自查并提交：同 2.4，关联写第 8 组。验证：`git status` 干净。

## 9. 客户端到服务端的消息（能力 `mod-payloads`）

- [x] 9.1 接口定义，函数体 `todo!()`：新文件 `crates/sim/src/hooks/payload.rs` 放 `Payload<T>`；`Registrar` 末尾加 `play_to_server`；`Hooks` 末尾加队列；`modapi` 末尾加导出（D12）。验证：`cargo build --workspace` 有 `Finished`。
- [x] 9.2 派子代理写场景测试：规格「注册客户端到服务端的消息」「发送和送达」的 6 个场景。注册的 2 个和能用 `modtest::Game` 推的放 `crates/sim/tests/scenario_mod_payloads.rs`，要进出世界的放 client 的 `#[cfg(test)]` 模块 `scenario_mod_payloads`。验证：6 个场景各有一个测试；能编译；现在失败。
- [x] 9.3 实现和单元测试：注册和重名检查；发送进队列；client 每刻在玩家每刻事件之前送达、执行命令；退出世界清空；`modtest::Game::tick` 跟上。实现前对照 NeoForge 的 `PayloadRegistrar.playToServer`、`ClientPacketDistributor.sendToServer`。验证：`cargo test -p sim --lib --test scenario_mod_payloads`、`cargo test -p client --bins scenario_mod_payloads`、`cargo test -p modtest` 全过。
- [x] 9.4 提交前自查并提交：同 2.4，关联写第 9 组。验证：`git status` 干净。

## 10. 收尾

- [x] 10.1 场景对照表：把三份规格的每个场景和对应的测试名列成表，写在 `review.md` 里（1.6 的结论后面）；没有测试的场景补上，补不了的写明由端到端的哪一步覆盖。砍掉的组在这里写明，对应的需求照 D16 从规格里拿掉（单独提交）。验证：表里场景数和规格一样（31、21、6，砍掉的除外）。
- [x] 10.2 自查，只做一次，不派审查子代理（`docs/冲刺.md` 例外 2）：主代理自己通读 `git diff main...HEAD`，对着 10.1 的对照表看每个场景都有测试、测试没被削弱。重点看：没有模组订阅时每条路径是不是和原来逐行一样；处理器里拿锁以后会不会再进同一把锁；取消事件以后有没有东西丢了或多了（物品、方块实体里的东西、生物）；`Player` 的新字段进没进存档；消息队列退出世界时清没清。查了什么、查出什么记进 `review.md`。只改三类：会崩或卡死、会坏存档或丢数据、展示时看得出来。改完、单项测试通过后单独提交，不查第二遍；其余的逐条记进 `debt.md`。验证：查出的每条在 `review.md` 里都有“改了”或“记 debt”的结论；改了的都有对应的提交。
- [x] 10.3 `docs/总纲/计划.md`「进度」的「模组接口」小节末尾加一行，写本变更做了什么。不动第 10 节的路线（客户端线在改）。单独提交。验证：`git diff` 里这个文件只多了一行。
- [x] 10.4 把最新的 main 合进分支：`git merge main`（不用 rebase）。和客户端线的冲突（`hooks/mod.rs`、`modapi` 导出、client 的 `hooks.rs`、`interact.rs`、`camera.rs`、`main.rs`）两边的新增都留着。验证：`cargo build --workspace` 有 `Finished`；三个能力的场景测试全过。
- [x] 10.5 全量测试，两半都要过。CI 那一半：先 `git log --stat origin/main..HEAD` 看一遍要推的提交（没有 jar、存档、`run/options.json`、`run/presets/上次.json`），推分支，按刚推的提交的完整哈希找运行（`gh run list --branch change/mod-interaction-events --commit <完整哈希> --limit 1`）等结果。本机那一半：`pwsh tools/ci/test.ps1 -Local`。失败的照 `docs/review-and-testing.md` 拿 main 对照：只在分支上失败的返工，main 上也失败的告诉用户、不在这里修。验证：CI 结论是 success；本机那一半全过。
- [x] 10.6 端到端：`cargo build --release --workspace`（有 `Compiling client` 的看 `client.exe` 的修改时间是不是刚才），再用 release 客户端带 `--offscreen --preset 上次` 跑截图自测、现有的搬运视图 `--ui-test carry:block`、`carry:beast`，以及试玩视图 `--ui-test interaction-play:carry`、`interaction-play:hit`、`interaction-play:toss`，自己看截图。跑之前照开头的让路规矩拿到 `e2e.lock`，并确认别的 worktree 没在编译。验证：箱子搬得起来、放得下，放下后打开里面的东西还在；羊挨了一下掉血、被击退；丢出去的圆石落在地上、走过去捡得回来；截图里没有缺失贴图，没有用户的个人信息。
- [x] 10.7 和 main 对照跑一次性能，只跑一次、不测波动：`bench_hooks` 四项（钉 P 核：`cmd /c start "" /affinity FFF /high /wait /b <exe>`）和客户端 `--offscreen --bench 10 --preset 上次`，只跑本分支，main 那边用 `openspec/changes/archive/` 里日期最新的那份 `bench.md` 里同样命令的数字（没有新的就用 `2026-12-23-mod-registry/bench.md`；`..\main` 那份 worktree 是别的会话的基线，不在那里编译、不从那里跑）。照开头的让路规矩拿到 `e2e.lock` 再跑，跑的时候本机不编译、不跑测试，跑完删掉。数字记进本变更目录的 `bench.md`，写明命令和两边的提交号，写明这是和记录比、不是同一次开机里交替跑的。有一项慢到 1.5 倍以上，才另开 worktree 编 main 认真对照、找原因；其余只记数字。验证：`bench.md` 里每一项都有两边的数字和倍数。
- [x] 10.8 写 `debt.md`：design.md 的 Non-Goals 逐条抄过来（第 1 条连同“迁 Carry On 还缺什么”那几项），加上没采纳的审查意见、欠着的性能验收、砍掉的组。每条写清楚现在是什么样、以后要做什么。验证：Non-Goals 的 16 条在 `debt.md` 里都找得到。
- [x] 10.9 踩坑记录：这次变更里用户纠正过的、走进死胡同的、全量测试里本次引入的失败，记进 `docs/lessons.md`，同一个提交里在 `docs/lessons-summary.md` 加一行。单独提交。没有就跳过。验证：有记录的话两个文件都改了。
- [ ] 10.10 归档和合回，不等用户确认（`docs/冲刺.md`）：main 在 10.5 之后又有新提交的，先重做 10.4 和 10.5。然后 `/openspec-archive-change mod-interaction-events`；在本 worktree 里合并，不签出 main 分支（两条线各有 worktree，main 同时只能被一处签出）：`git fetch origin`，`git switch --detach main`，`git merge --no-ff change/mod-interaction-events`（合并说明写变更名、包含的功能、全量测试和端到端的结果、审查记录的位置），`git push origin HEAD:main`，推成功以后 `git branch -f main HEAD`；删本地分支和远端分支。推被拒绝（main 又变了）就回到本条开头。不在主工作区里做这些。验证：`git log --first-parent -1 origin/main` 是这个合并提交；`openspec list` 里没有这个变更；远端没有 `change/mod-interaction-events`。
- [ ] 10.11 发收尾说明：做了哪些、砍了哪些；每个新事件、新命令和消息一句话怎么用；`debt.md` 的要点，其中把 Carry On 迁成模组还缺什么单独列出来；本 worktree 现在停在哪个提交，下一段可以接着用。验证：说明里这四项都有。
