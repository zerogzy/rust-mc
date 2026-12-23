# Tasks

每组是一个功能。组内先写接口定义（函数体 `todo!()`），派子代理写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。标“需用户”的任务，要先经用户同意或由用户完成。

本变更在三天冲刺里做，例外和几个会话同时做的规矩见 `docs/冲刺.md`（和本文件对不上时以它为准）：不排源码对照、逐组跑分、测波动；不派审查子代理，任务做完主代理自查一次；测试子代理一个只做一件事、可以同时派几个；全量测试和端到端过了不等用户确认，直接归档合回 main。目标是 2026-12-24 16:00 前合回 main；14:00 还没做完的组整组砍掉、记进 `debt.md`，砍法见 design.md D11。

分工：主会话在本分支上做第 1、2、3 组和第 6 组。第 4、5 组分给帮手会话，它在 `C:\Users\12953\Desktop\rust-mc-wt\be` 的帮手分支 `change/mod-item-blockentity-be` 上做（从本分支开出）；帮手在自己的 worktree 里做 1.1、1.2、1.4，再做第 4、5 组，做完打勾提交，不推送、不归档。主会话在 6.1 之前把帮手分支合进来（`git merge --no-ff change/mod-item-blockentity-be`；`Registrar`、`modapi` 的导出、`modlist::ALL`、根 `Cargo.toml` 的成员、`tools/ci/test.ps1` 的清单、`crates/modtest` 的测试模组、`main.rs` 的试玩视图 `item-be-play:` 两边都在末尾加，冲突时两边都留着），第 6 组只做一次，从 6.4 起照 `docs/冲刺.md` 用 `merge.lock`。14:00 的砍线看帮手分支上的提交。帮手会话一直没开的，主会话做完第 3 组接着做第 4、5 组。`mod-interaction-events` 的第 5 组要用 4.6 的提交，它会把帮手分支合过去。

场景测试交给子代理写：子代理只看本变更的 `specs/`、`design.md` 和这一组的接口定义，不看实现代码，可以读公共测试辅助（`crates/modtest`、`crates/client/src/testkit.rs`、各场景测试文件开头的辅助函数）。规格里每个场景对应一个测试，测试函数上的注释按「能力 / 需求 / 场景名」写。子代理在后台写测试时，主代理读这一组要照的原版源码和 jar 字节码，把实现要点记下来，不改子代理会编译到的文件。

单项测试的命令点名测试程序，cargo 用 PowerShell 跑：sim 用 `cargo test -p sim --lib --test scenario_<能力>`；client 的场景测试是 `#[cfg(test)]` 模块，用 `cargo test -p client --bins scenario_<能力>`；模组 crate 用 `cargo test -p <crate> --lib --test scenario_<能力>`。一组提交前跑这一组改过的每个 crate 的全部测试。

全程守住：不为了让测试通过而削弱测试；不往主工作区 `C:\Users\12953\Desktop\rust-mc` 和 `C:\Users\12953\Desktop\rust-mc-wt\client-ui` 写任何东西（`reference/` 从主工作区只读）；模组 jar 只用 `javap` 和解压读，不执行；测试只结束自己启动的进程（按 PID），测试世界和临时目录用 `rmc-test-` 前缀；新代码尽量放新文件，`Registrar`、`modapi` 的导出、`modlist::ALL` 只在末尾加（design.md D10）。

让路：跑端到端或跑分之前，先在 `C:\Users\12953\Desktop\rust-mc-wt\e2e.lock` 写一行（哪条线、几点开始），跑完删掉；每次编译、跑测试之前先看这个文件，在就等它消失。文件已经在、而且是别的线写的，就等，不抢。

## 1. 准备

- [x] 1.1 读 `CLAUDE.md`、`docs/冲刺.md`、`docs/review-and-testing.md` 和本变更的 proposal.md、design.md、四份 `specs/`。验证：说得出本变更的四个能力、砍组的规矩和收尾的顺序。
- [x] 1.2 把不进 git 的运行文件从主工作区复制到本 worktree（只复制，不改原件）：`run/presets/上次.json`、`run/mods/`、`shaders/vanilla/`。验证：三处在本 worktree 里都有，文件数和主工作区一样。
- [x] 1.3 把两个试点模组的 jar 放进本 worktree 的 `run/mods/`（jar 不进仓库）。下载时不带任何个人信息，用通用的 User-Agent。验证：两个文件的大小和 SHA-256 和下面一样。
  - Spooky Foods 1.0.3：`https://cdn.modrinth.com/data/Iab86Kv6/versions/VHi3xkJK/ls_spooky_foods-1.0.3-neoforge-26.3.jar`，文件名 `ls_spooky_foods-1.0.3-neoforge-26.3.jar`，72,795 字节（71 KB），SHA-256 `fdec027fec0a14ddbe4e3d3a275d12d952e3090ff010a5479ceff36319562277`。
  - Macaw's Furniture 3.4.2：`https://cdn.modrinth.com/data/dtWC90iB/versions/uozKZar1/mcw-furniture-3.4.2-mc26.3neoforge.jar`，文件名 `mcw-furniture-3.4.2-mc26.3neoforge.jar`，2,450,372 字节（2392 KB），SHA-256 `bce031ec39b9148054f1f0cb457ff1b4a9c1d4920b1d4f0327bc21be81d152e2`。
- [x] 1.4 确认 worktree 能编：先看别的 worktree 是不是在跑全量测试、端到端或跑分（是就等），再 `cargo build --workspace`。验证：输出里有 `Finished`。

## 2. 物品行为（能力 `item-behavior`）

- [x] 2.1 接口定义，函数体 `todo!()`：`ItemProps` 加 `food`、`consume_seconds`、`using_converts_to`，`world::blocks::Item` 加对应字段（design.md D1）；新文件 `crates/sim/src/item_behavior.rs` 放 `ItemBehaviour`、`ItemCtx` 和吃完结算的函数（D2、D3）；`Registrar` 末尾加 `item_with`；`crates/modapi` 末尾加导出；`crates/modtest` 的测试模组加规格里用到的物品（`snack`、`feast`、`drink`、`soup`、`stew`、`pebble`、`tonic`、`gamble`）。验证：`cargo build --workspace` 有 `Finished`。
- [x] 2.2 派子代理写场景测试：只和结算有关的放 `crates/sim/tests/scenario_item_behavior.rs`，要走按键和计时的放 client 的 `#[cfg(test)]` 模块 `scenario_item_behavior`。验证：`specs/item-behavior/spec.md` 的 16 个场景各有一个测试；能编译；现在跑是失败的（撞到 `todo!()`）。
- [x] 2.3 实现和单元测试：`sim::vitals::food` 先查固定表、查不到再看物品自己的食物数值；吃完结算（加饥饿值和饱和、减数量、换物品、调行为、执行命令）；`crates/client/src/interact.rs` 的 `eat` 接上结算。实现前先对照 `reference/原版源码-26.3` 里的 `FoodData.eat`、`UseRemainder.convertIntoRemainder`、`Player.canEat`。验证：`cargo test -p sim --lib --test scenario_item_behavior`、`cargo test -p client --bins scenario_item_behavior`、`cargo test -p world`、`cargo test -p modtest` 全过。
- [x] 2.4 提交前自查：`git diff --stat` 行数对得上（没有整文件换行变化）；没有改已有测试的断言；新代码在新文件或末尾；`cargo build --workspace` 有 `Finished`。验证：四条都满足。
- [x] 2.5 提交这一组（说明照 `CLAUDE.md` 的格式，关联写 `mod-item-blockentity` 第 2 组）。验证：`git status` 干净，`git log -1 --stat` 里只有这一组的文件。

## 3. 试点模组 Spooky Foods（能力 `ls-spooky-foods`）

- [x] 3.1 用 `javap -p -c` 读 jar 里 14 个物品类和 14 个“吃完”过程类，以及 `LsSpookyFoodsModTabs`，把食物数值、最多叠多少、换成的物品、药水效果（种类、时长、amplifier、概率）、物品页顺序记下来。和 `specs/ls-spooky-foods/spec.md` 逐项对；对不上的先改规格（单独提交）。引擎 `sim::vitals::Effect` 里没有的效果、药水效果以外的分支，逐条记进 `debt.md` 的底稿。验证：14 个物品每个都有一行记录，写明出自哪个类。
- [x] 3.2 新 crate `mods/ls_spooky_foods`（结构照 `mods/mcwwindows`）：`ModDef`（id `ls_spooky_foods`、版本 `1.0.3`）、`table.rs`（3.1 读出来的数据，文件头写来源）、物品行为的接口（函数体 `todo!()`）；加进工作区成员；`crates/modlist` 的 `ALL` 末尾加一项。验证：`cargo build --workspace` 有 `Finished`。
- [x] 3.3 派子代理写场景测试 `mods/ls_spooky_foods/tests/scenario_ls_spooky_foods.rs`（要走吃的流程的场景放 client 的 `#[cfg(test)]` 模块 `scenario_ls_spooky_foods`）。验证：规格的 19 个场景各有一个测试；能编译；现在跑是失败的。
- [x] 3.4 实现和单元测试：注册 14 个物品和物品页，`resources_from_jar`，各物品的 `finish_using_item`；写 jar 覆盖测试（照 `mods/mcwwindows/tests/jar_coverage.rs`，找不到 jar 直接失败，同一个提交里加进 `tools/ci/test.ps1` 开头的本机测试清单）；在 `crates/client/src/main.rs` 加试玩视图 `--ui-test item-be-play:eat`（照 `windows-play` 的做法：生存模式拿着 `ashen_apple`，走真实输入吃掉）。验证：`cargo test -p ls_spooky_foods`、`cargo test -p client --bins scenario_ls_spooky_foods`、`cargo test -p modlist` 全过。
- [x] 3.5 提交前自查：同 2.4；另外看 `git status` 里没有 jar、没有从 jar 解出来的文件。验证：都满足。
- [x] 3.6 提交这一组（关联写第 3 组）。验证：`git status` 干净。

## 4. 方块实体和通用容器（能力 `block-entity`）

- [x] 4.1 先确认存档：读 `crates/client/src/save.rs` 里方块实体的存和读，确认记录和方块是哪一类无关、模组方块实体不用改格式就存得进去（design.md D6）。确认下来要改存档格式的，停下报告用户（需用户）。在还没改任何存档相关代码时，用当前代码写一份小存档（一个放了 5 个圆石的原版箱子）作旧存档的固定测试数据，放进测试数据目录。验证：结论写进 `review.md`；固定数据文件在，几 KB 以内，里面没有用户名和本机路径。
- [x] 4.2 接口定义，函数体 `todo!()`：新文件 `crates/sim/src/block_entity.rs` 放 `BlockEntityType` 和类型表（D4）；`Registrar` 末尾加 `block_entity`；`BlockCtx` 加 `open_container`（D7）；`crates/modapi` 末尾加导出；`crates/modtest` 加规格里用到的方块和类型（`crate`、`crate_small`、`crate_big`、`crate_locked`、`plain`，以及三个注册会失败的测试模组）。验证：`cargo build --workspace` 有 `Finished`。
- [x] 4.3 派子代理写场景测试 `crates/sim/tests/scenario_block_entity.rs`（存档往返、旧存档、界面标题和排数的场景放 client 的 `#[cfg(test)]` 模块 `scenario_block_entity`）。验证：规格的 22 个场景各有一个测试；能编译；现在跑是失败的。
- [x] 4.4 实现和单元测试：注册检查和类型表；`crates/sim/src/level.rs` 里 `has_entity`、`slots`、`fresh` 对模组方块查类型表，建、移除、掉落走现有的那一段（D5）；`crates/sim/src/uses.rs` 里 `mod_use` 打开容器、`Edits::view` 调开关回调（D7、D8）；`crates/client/src/gui/screen.rs` 的排数和标题（只改必须改的行）。实现前对照 `reference/原版源码-26.3` 的 `LevelChunk.setBlockState`、`BlockEntity.preRemoveSideEffects`、`Containers.dropContents`、`ContainerOpenersCounter`。验证：`cargo test -p sim --lib --test scenario_block_entity`、`cargo test -p client --bins scenario_block_entity`、`cargo test -p modtest` 全过；原版箱子的现有测试（`cargo test -p sim`、`cargo test -p client`）没有新的失败。
- [x] 4.5 提交前自查：同 2.4；另外确认存档版本号没变、没有改 `save.rs` 的格式。验证：都满足。
- [x] 4.6 提交这一组（关联写第 4 组）。验证：`git status` 干净。

## 5. 试点模组 Macaw's Furniture 的柜台（能力 `mcwfurnitures`）

- [x] 5.1 用 `javap -p -c` 读 jar 里的 `Counter`、`StorageCounter`、`CupboardCounter`、`StorageTileEntity`（含内部类）、`BlockInit`、`TabInit`，记下 96 个柜台方块的名字和属性、四个朝向的形状、合页算法、开关声音、物品页里这 96 个的先后。和 `specs/mcwfurnitures/spec.md` 逐项对；对不上的先改规格（单独提交）。验证：96 个名字列全了；规格里每个数值都找到了字节码出处。
- [x] 5.2 新 crate `mods/mcwfurnitures`（结构照 `mods/mcwwindows`）：`ModDef`（id `mcwfurnitures`、版本 `3.4.2`）、`table.rs`（96 个方块，文件头写来源）、`classes.rs`（三个方块类的行为，函数体 `todo!()`，文件头写来源和照搬的地方，见 design.md D9）；加进工作区成员；`crates/modlist` 的 `ALL` 末尾加一项。验证：`cargo build --workspace` 有 `Finished`。
- [x] 5.3 派子代理写场景测试 `mods/mcwfurnitures/tests/scenario_mcwfurnitures.rs`（存档和界面的场景放 client 的 `#[cfg(test)]` 模块 `scenario_mcwfurnitures`）。验证：规格的 25 个场景各有一个测试；能编译；现在跑是失败的。
- [x] 5.4 实现和单元测试：注册 96 个方块、方块物品和物品页，`resources_from_jar`；朝向、形状、合页；一种 27 格的方块实体类型（72 个方块），右键和开关声音；jar 覆盖测试（同 3.4，加进本机测试清单）；试玩视图加 `--ui-test item-be-play:open` 和 `item-be-play:dig`（放下 `oak_drawer_counter`、右键打开、放进东西、关上；再挖掉）。验证：`cargo test -p mcwfurnitures`、`cargo test -p client --bins scenario_mcwfurnitures`、`cargo test -p modlist` 全过。
- [x] 5.5 编 release 客户端，带 `--offscreen --preset 上次` 启动一次（先确认别的 worktree 没在跑端到端或跑分），看日志：jar 里没移植的方块和物品的资源引起了多少条警告、启动多了多久。验证：条数和启动时间记进 `debt.md` 的底稿；有报错（不是警告）的先修。
- [x] 5.6 提交前自查：同 3.5。验证：都满足。
- [x] 5.7 提交这一组（关联写第 5 组）。验证：`git status` 干净。

## 6. 收尾

- [x] 6.1 场景对照表：把四份规格的每个场景和对应的测试名列成表，写在 `review.md` 开头；没有测试的场景补上，补不了的写明由端到端的哪一步覆盖。砍掉的组在这里写明。验证：表里场景数和规格一样（16、22、19、25，砍掉的除外）。
- [x] 6.2 自查，只做一次，不派审查子代理（`docs/冲刺.md` 例外 2）：主代理自己通读 `git diff main...HEAD`（含帮手分支合进来的），对着 6.1 的对照表看每个场景都有测试、测试没被削弱。重点看：吃完结算、打开容器的路径上有没有会崩的（空手、物品数量到 0、方块在打开时被挖掉）；方块实体的存和读、旧存档读不读得进、挖掉时里面的东西掉不掉；两个试点模组的数值抽查和 jar 字节码对不对得上。查了什么、查出什么记进 `review.md`。只改三类：会崩或卡死、会坏存档或丢数据、展示时看得出来。改完、单项测试通过后单独提交，不查第二遍；其余的逐条记进 `debt.md`。验证：查出的每条在 `review.md` 里都有“改了”或“记 debt”的结论；改了的都有对应的提交。
- [x] 6.3 `docs/总纲/计划.md`「进度」的「模组接口」小节末尾加一行，写本变更做了什么。不动第 10 节的路线（客户端线在改）。单独提交。验证：`git diff` 里这个文件只多了一行。
- [x] 6.4 把最新的 main 合进分支：`git merge main`（不用 rebase）。和客户端线的冲突（`Registrar`、`modapi` 导出、`modlist::ALL`、`gui/screen.rs`、`main.rs`）两边的新增都留着。验证：`cargo build --workspace` 有 `Finished`；四个能力的场景测试全过。
- [x] 6.5 全量测试，两半都要过。CI 那一半：先 `git log --stat origin/main..HEAD` 看一遍要推的提交（没有 jar、存档、`run/options.json`、`run/presets/上次.json`），推分支，按刚推的提交的完整哈希找运行（`gh run list --branch change/mod-item-blockentity --commit <完整哈希> --limit 1`）等结果。本机那一半：`pwsh tools/ci/test.ps1 -Local`。失败的照 `docs/review-and-testing.md` 拿 main 对照：只在分支上失败的返工，main 上也失败的告诉用户、不在这里修。验证：CI 结论是 success；本机那一半全过。
- [x] 6.6 端到端：`cargo build --release --workspace`（有 `Compiling client` 的看 `client.exe` 的修改时间是不是刚才），再用 release 客户端带 `--offscreen --preset 上次` 跑截图自测，以及试玩视图 `--ui-test item-be-play:eat`、`item-be-play:open`、`item-be-play:dig`，自己看截图。跑之前照开头的让路规矩拿到 `e2e.lock`，并确认别的 worktree 没在编译。验证：截图里吃完后饥饿条涨了、有抗火的效果图标；柜台朝向对，打开是 3 排的界面、标题是“Furniture Inventory”对应的文字，放进去的东西在；挖掉后地上有柜台和里面的东西；截图里没有缺失贴图，没有用户的个人信息。
- [x] 6.7 和 main 对照跑一次性能，只跑一次、不测波动：`bench_hooks` 四项（钉 P 核：`cmd /c start "" /affinity FFF /high /wait /b <exe>`）和客户端 `--offscreen --bench 10 --preset 上次`，只跑本分支，main 那边用 `openspec/changes/archive/2026-12-23-mod-registry/bench.md` 里 main 最近一次同样命令的数字（`..\main` 那份 worktree 是别的会话的基线，不在那里编译、不从那里跑）。照开头的让路规矩拿到 `e2e.lock` 再跑，跑的时候本机不编译、不跑测试，跑完删掉。数字记进本变更目录的 `bench.md`，写明命令和两边的提交号，写明这是和记录比、不是同一次开机里交替跑的。有一项慢到 1.5 倍以上，才另开 worktree 编 main 认真对照、找原因；其余只记数字。验证：`bench.md` 里每一项都有两边的数字和倍数。
- [x] 6.8 写 `debt.md`：design.md 的 Non-Goals 逐条抄过来，加上 3.1、5.5 记的底稿、没采纳的审查意见、欠着的性能验收、砍掉的组。每条写清楚现在是什么样、以后要做什么。验证：Non-Goals 的 16 条在 `debt.md` 里都找得到。
- [x] 6.9 踩坑记录：这次变更里用户纠正过的、走进死胡同的、全量测试里本次引入的失败，记进 `docs/lessons.md`，同一个提交里在 `docs/lessons-summary.md` 加一行。单独提交。没有就跳过。验证：有记录的话两个文件都改了。
- [x] 6.10 归档和合回，不等用户确认（`docs/冲刺.md`）：main 在 6.5 之后又有新提交的，先重做 6.4 和 6.5。然后 `/openspec-archive-change mod-item-blockentity`；在本 worktree 里合并，不签出 main 分支（两条线各有 worktree，main 同时只能被一处签出）：`git fetch origin`，`git switch --detach main`，`git merge --no-ff change/mod-item-blockentity`（合并说明写变更名、包含的功能、全量测试和端到端的结果、审查记录的位置），`git push origin HEAD:main`，推成功以后 `git branch -f main HEAD`；删本地分支和远端分支。推被拒绝（main 又变了）就回到本条开头。不在主工作区里做这些。验证：`git log --first-parent -1 origin/main` 是这个合并提交；`openspec list` 里没有这个变更；远端没有 `change/mod-item-blockentity`。
- [x] 6.11 发收尾说明：做了哪些、砍了哪些；展示清单第 4、5 项怎么演示（拿哪个物品、放哪个方块）；`debt.md` 的要点；提醒两个 jar 还要放进主工作区的 `run/mods/`（本会话不往主工作区写）；本 worktree 和它的 `target/` 可以删了。验证：说明里这五项都有。
