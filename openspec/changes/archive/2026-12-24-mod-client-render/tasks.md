# Tasks

每组是一个功能。组内先写接口定义（函数体 `todo!()`），派子代理写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。

本变更在三天冲刺里做，例外和几个会话同时做的规矩见 `docs/冲刺.md`（和本文件对不上时以它为准）：不排源码对照、逐组跑分、测波动；不派审查子代理，任务做完主代理自查一次；测试子代理一个只做一件事、可以同时派几个；全量测试和端到端过了不等用户确认，直接归档合回 main。它在自己的 worktree `C:\Users\12953\Desktop\rust-mc-wt\client-render` 里做，和 `mod-client-ui` 同时进行，不等它合回。目标是开始后 8 小时内合回 main，最晚不超过 2026-12-25 08:00。

和 `mod-client-ui` 的衔接：

- 第 1 组不依赖它，现在就做。
- 第 2 组要用它 2.3 的提交（`modapi::client` 的全部接口定义、扩展槽、`modtest::client`）。做完第 1 组后看 `git log change/mod-client-ui` 里有没有 2.3 的提交（提交说明的关联写着第 2 组），有就 `git merge change/mod-client-ui`；没有就先做 4.1 的搜索、读第 3、4 组要照的原版源码，每 10 分钟看一次。
- 第 4 组里 `LocalPlayer` 的客户端实现要用它 4.3 的提交，第 6 组要用它第 7 组的提交（`modkeys.rs`）：到那一步再合一次。对方还没做到的，先做本变更不依赖它的部分。
- 每次合进来以后先 `cargo check --workspace --all-targets`：本变更给 `LocalPlayer` 加了两个方法，对方新写的实现里缺的由本变更补上。
- `mod-client-ui` 合回 main 以后才能做 7.4 起的几项（从 7.4 起照 `docs/冲刺.md` 用 `merge.lock`）；它还没合回时，先做 7.1～7.3 和 7.8。
- `vanilla-parity` 可能先合回 main，它在 `crates/client/src/scenario_mod_events.rs` 里加了"Carry On 搬起时不触发右键方块事件"的测试。5.4、6.2 改了搬起的条件以后，那个测试里搬起的前提（模组列表里有 `carryon`、按着 Carry On 的键）要跟着补上，断言不改。

砍线（按这个顺序，各自独立）：

1. 开始后 5 小时第 5 组里"搬动物的画法"还没通过：搬动物不走接口，`carry.rs` 里留下 `general` 和 `beast`、`camera.rs` 里调它的地方原样留着，文件头注明"遗留"；`specs/carryon` 里三个"搬着动物 / 搬着羊"的场景和 `client-render-extensions` 的"画实体"场景删掉，`WorldGraphics::entity` 不做；单独提交，记进 `debt.md`。
2. 开始后 6 小时第 6 组还没开始：第 6 组不做，`specs/carryon` 的「Carry On 的按键」「搬起的条件看按键」两个需求删掉，搬起的条件保持"潜行"；单独提交，记进 `debt.md`，收尾说明里写明"模组按键这一项没有模组在用"。

别的组不砍，做不完就晚合回，并在收尾说明里写明晚了多久。

场景测试交给子代理写：子代理只看本变更的 `specs/`、`design.md` 和 `crates/modapi/src/client/render.rs` 的接口定义，不看实现代码，可以读公共测试辅助（`crates/modtest`、`crates/client/src/testkit.rs`、各场景测试文件开头的辅助函数）。规格里每个场景对应一个测试，测试函数上的注释按「能力 / 需求 / 场景名」写。子代理在后台写测试时，主代理读这一组要照的原版源码、NeoForge 源码和 jar 字节码，不改子代理会编译到的文件。

单项测试的命令（cargo 用 PowerShell 跑，看 `Finished` 和测试结果）：`cargo test -p modapi`；client 的场景测试是 `#[cfg(test)]` 模块，用 `cargo test -p client --bins scenario_<能力>`；模组 crate 用 `cargo test -p <crate>`。一组提交前跑这一组改过的每个 crate 的全部测试。

全程守住：

- 不为了让测试通过而削弱测试。现有的手、玩家模型、搬运、真实第一人称的测试不改断言。
- 搬运的逻辑不动：`crates/sim/src/haul.rs`、`interact.rs` 的 `lift` / `put`（第 6 组改搬起条件那一处除外）、`Inventory.carry`、存档的 `CarryData`、各处写死的拦截。
- 不往主工作区 `C:\Users\12953\Desktop\rust-mc`、`C:\Users\12953\Desktop\rust-mc-wt\item-be`、`rust-mc-wt\main`、`rust-mc-wt\dev-tools` 写任何东西；`reference/` 从主工作区只读。
- 模组 jar 只用 `javap` 和解压读，不执行；jar 和反汇编结果不进仓库。
- 测试只结束自己启动的进程（按 PID）；不碰用户的存档和 `run/options.json`；临时目录和测试世界用 `rmc-test-` 前缀，测完自己删。
- 和 sim 线同时改的文件照 design.md D10。
- 让路：跑端到端或跑分之前，先在 `C:\Users\12953\Desktop\rust-mc-wt\e2e.lock` 写一行（哪条线、几点开始），跑完删掉；每次编译、跑测试之前先看这个文件，在就等它消失。文件已经在、而且是别的线写的，就等，不抢。
- Carry On 的画法以 jar 为准：规格和 jar 对不上时先改规格（单独提交），在 `review.md` 记一笔，再写代码（design.md D8）。

## 1. 准备（分支、运行文件、改动前的对照数据；不写场景测试：没有新行为）

- [x] 1.1 确认本 worktree：在 `C:\Users\12953\Desktop\rust-mc-wt\client-render` 里，分支是 `change/mod-client-render`，`git status` 干净；`git fetch origin`、`git merge origin/main`。确认运行文件在：`run/presets/上次.json`、`shaders/vanilla/`、`run/mods/` 下窗户的 jar（缺的从主工作区复制，只复制不改原件）。照 `docs/冲刺.md` 先数 `rustc` 进程，再 `cargo build --workspace`。验证：`openspec list` 里有 `mod-client-render`；编译输出里有 `Finished`。
- [x] 1.2 Carry On 的 jar：从 `C:\Users\12953\Desktop\rust-mc-wt\jars\carryon-neoforge-26.3-2.12.4.jar` 复制到本 worktree 的 `run/mods/`（那个目录里没有就从 Modrinth 的 carry-on 项目下 26.3 NeoForge 的 2.12.4 版，下载时不带任何个人信息）。验证：文件 379,779 字节，sha1 和 `rust-mc-wt\jars\SHA1.txt` 里记的一样；`git status --short` 里没有它。
- [x] 1.3 确认能读字节码：`javap -c -p -classpath <jar>` 读 `CarriedObjectRender` 和 `CarryingItemRenderLayer`（先用 `python -I` 列 jar 目录找到完整类名），输出写到会话的临时目录。把规格里 `carryon` 的「第一人称的画法」「第三人称的层」「手臂姿势」的数值和字节码逐条核对，对不上的先改规格（单独提交）。验证：核对结果（对上，或改了哪几处）记进 `review.md`。
- [x] 1.4 改动前的对照截图：用现有的 release 客户端（`client.exe` 的修改时间晚于 1.1 的合并；不是就先 `cargo build --release -p client`）带 `--offscreen --preset 上次` 跑 `--ui-test carry:block`、`carry:block3`、`carry:block5`、`carry:beast`、`carry:beast3`，截图存到会话的临时目录（不进仓库）。照让路规矩拿 `e2e.lock`。验证：5 张截图都在，自己看过：方块和羊在胸前。
- [x] 1.5 改动前的对照数据（单独提交，只有数字）：写一个只在这一步用的测试，把这几样存成 `crates/client/tests/data/render-baseline/` 下的文件：第一人称空手、主手拿石头时 `Hands::build` 生成的顶点；玩家站着、走路第 5 刻、潜行、游泳四种情况 `pose()` 的 6 个部位；第三人称不搬东西时 `player_model::build` 生成的顶点。验证：文件在；同一个测试再跑一遍，生成的和存下的逐字节一样（确认是确定的）。

## 2. 接口和注册（`client-render-extensions` 的「玩家模型的层」里"层的先后""层的 id 重复"）

- [x] 2.1 主代理写接口定义（design.md D1、D3、D6 的全部类型，一次写全）：`crates/modapi/src/client/render.rs`（`RenderContent`、`RenderRegistrar`、`RenderHand`、`WorldGraphics`、`LayerCtx`、`HumanoidPose`、`PartPose`、`HumanoidRenderState`、`InteractionHand`、`ItemDisplayContext`），方法体 `todo!()`；`client.rs` 加 `pub mod render;`，`LocalPlayer` 加 `attachments()` 和 `legacy_carry()`；`crates/modtest/src/client.rs` 加 `RecordedWorld`（方法体 `todo!()`），假的 `LocalPlayer` 补上这两个方法。验证：`cargo check --workspace --all-targets` 有 `Finished`。
- [x] 2.2 派子代理写场景测试 `crates/modapi/tests/scenario_client_render_extensions.rs`：注册的层查得到、"层的先后"（直接按顺序调层的处理器）、"层的 id 重复"。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 2.3 实现 `RenderRegistrar`、`RenderContent`、`RecordedWorld`。验证：2.2 的场景测试通过；`cargo test -p modapi`、`cargo test -p modtest` 通过。提交。

## 3. 世界画图接口和画手之前的事件（`client-render-extensions` 的「世界画图接口」「画手之前的事件」）

- [x] 3.1 派子代理写场景测试 `crates/client/src/scenario_client_render_extensions.rs`（`#[cfg(test)]` 模块，`main.rs` 加 `mod` 一行）：「画手之前的事件」6 个；「世界画图接口」里不依赖层的部分先用画手事件验证，依赖层的 4 个留到第 4 组一起通过。"不取消时和原来一样"和 1.5 的对照数据比。验证：测试能编译，运行时失败。
- [x] 3.2 实现 `crates/client/src/modworld.rs`（`WorldGraphics` 的客户端实现，design.md D3）；`Hands::build` 里触发画手事件、处理取消（design.md D2）。这一步 `Hands::build` 开头 Carry On 的分支和 `carry` 参数还留着。验证：「画手之前的事件」6 个场景通过；`cargo test -p client --bins hand` 现有测试不改、通过。提交。

## 4. 玩家模型的层、姿势的后处理和渲染状态（`client-render-extensions` 的「玩家模型的层」其余场景、「玩家模型姿势的后处理」「渲染时能读的玩家状态」）

- [x] 4.1 先搜出 `player_model::build` 和 `pose` 的全部调用处（含 `realcam.rs`、`gui/preview.rs`、影子），列进 `review.md`。派子代理在 `crates/client/src/scenario_client_render_extensions.rs` 加这三个需求的场景和第 3 组留下的 4 个；"没有处理器时不变"和 1.5 的对照数据比。验证：测试能编译，运行时失败。
- [x] 4.2 实现 design.md D4、D5、D6：`build` 和 `pose` 加模组渲染的上下文参数、各调用处都传；层在写死的附加物之后调，`Show::Head`、`Show::Body` 不调；`pose()` 末尾调姿势处理器；现算渲染状态（先用原版 `AvatarRenderer.extractRenderState` 核对那几个标志）；`LocalPlayer::attachments` 的客户端实现。用原版 `LivingEntityRenderer.submit` 核对层进入时的变换，必要时补换算。这一步 `pose()` 里 Carry On 的手臂分支还留着。验证：本组和第 3 组留下的场景全部通过；`cargo test -p client --bins player_model`、`realcam` 现有测试不改、通过。提交。

## 5. Carry On 的画法搬成模组（`carryon` 的「Carry On 在模组列表里」「不装时搬不起来」「第一人称的画法」「第三人称的层」「手臂姿势」；删老写法和加模组在同一个提交里）

- [x] 5.1 建 crate `mods/carryon`（进工作区成员、只依赖 `modapi`；`lib.rs` 写 `MOD` 和 `init`，`client.rs` 空壳）；`crates/modlist` 的 `ALL` 末尾加 `&carryon::MOD`；`LocalPlayer::legacy_carry` 的客户端实现（design.md D7）。验证：`cargo check --workspace --all-targets` 有 `Finished`。
- [x] 5.2 派子代理写场景测试：`mods/carryon/tests/scenario_carryon.rs`（「第一人称的画法」「第三人称的层」「手臂姿势」，用 `RecordedWorld`、假的 `LocalPlayer` 和手工造的渲染状态，矩阵每个分量差不超过 1e-5）；`crates/modlist/tests/scenario_mod_loading.rs` 加"列表里有 Carry On"；`crates/client/src/scenario_carryon.rs` 写"不放 jar 也能启动"和「不装时搬不起来」2 个。验证：测试能编译，运行时失败。
- [x] 5.3 照字节码移植画手事件的处理器、层 `carryon:carrying_item`、姿势处理器（design.md D8），文件头写来源，客户端配置写成常量。先做搬方块，再做搬动物（砍线 1）。验证：`mods/carryon` 的场景测试通过。
- [x] 5.4 删老写法：`crates/client/src/carry.rs` 整个文件和 `main.rs` 里的 `mod carry;`；`Hands::build` 开头的分支和 `carry` 参数；`camera.rs` 里 `carry::block_third`、`carry::beast` 的调用（抱着的动物改从 `modworld` 的列表来）；`pose()` 里 337～346 行的分支；`Player.hold` 和给它赋值的地方（先搜确认没有别的读者）。搬起之前加"模组列表里有 `carryon` 才能搬"的判断（design.md D7，标"遗留"）。验证：`cargo test -p carryon`、`cargo test -p modlist`、`cargo test -p client --bins scenario_carryon`、`cargo test -p client --bins scenario_client_render_extensions`、`cargo test -p sim` 通过；在 `crates/client/src` 里搜 `carry::` 只剩 `inv.carry` 相关的逻辑代码。提交。
- [x] 5.5 debug 客户端带 `--offscreen --preset 上次` 跑 `--ui-test carry:block`、`carry:block3`、`carry:beast3` 各截一张，和 1.4 的对照截图对着看。验证：方块和羊在胸前、手臂往前端着、第一人称没有手；和对照不一样的地方都能用 design.md D8 列的差别或 `review.md` 里记的解释，解释不了的先查原因再往下做。

## 6. Carry On 的按键和搬起的条件（`carryon` 的「Carry On 的按键」「搬起的条件看按键」；可砍，见开头）

- [x] 6.1 派子代理在 `crates/client/src/scenario_carryon.rs` 加这两个需求的 6 个场景（按键的状态通过句柄直接设；设置文件读写到 `rmc-test-` 临时目录）。验证：测试能编译，运行时失败。
- [x] 6.2 模组在 `client.rs` 里注册按键（名字、分类、默认键 225，先用字节码核对）；`crates/client/src/modkeys.rs` 加"Carry On 的按键算不算按着"的函数，`interact.rs` 搬起之前的判断换成它（design.md D7，标"遗留"）。验证：本组场景通过；`cargo test -p client --bins scenario_carryon`、现有搬运相关的测试不改、通过。提交。

## 7. 收尾

- [x] 7.1 场景对照表：把两份规格的每个场景和对应的测试文件、测试名列成表，写在 `review.md` 开头；没有测试的补上，补不了的写明由端到端的哪一步覆盖。砍掉的在这里写明。验证：表里的场景数和规格一样（用 `openspec show mod-client-render --json --deltas-only` 数）。
- [x] 7.2 自查，只做一次，不派审查子代理（`docs/冲刺.md` 例外 2）：主代理自己通读 `git diff main...HEAD`，对着 7.1 的对照表看每个场景都有测试、测试没被削弱。重点看：处理器里拿锁以后会不会再进同一把锁；画手和画玩家模型每帧有没有新的分配；`build` 和 `pose` 的调用处有没有漏传上下文（漏了就是那条路径上模组的层和姿势不生效）；删掉 `Player.hold` 以后有没有别处还依赖它；不装 `carryon` 时已经搬着东西的存档能不能读、能不能放下；Carry On 的变换抽查和字节码对不对得上。查了什么、查出什么记进 `review.md`。只改三类：会崩或卡死、会坏存档或丢数据、展示时看得出来。改完、单项测试通过后单独提交，不查第二遍；其余的逐条记进 `debt.md`。验证：查出的每条在 `review.md` 里都有"改了"或"记 debt"的结论；改了的都有对应的提交。
- [x] 7.3 `docs/总纲/计划.md`「进度」的「模组接口」小节加一行，写本变更做了什么、试点是什么、逻辑没迁。单独提交。验证：`git diff HEAD~1 --stat` 只有这个文件。
- [x] 7.4 把最新的 main 合进分支：`git merge main`（不用 rebase）。和 sim 线的冲突两边的新增都留着（design.md D10）。验证：`cargo build --workspace` 有 `Finished`；`cargo test -p modapi`、`-p carryon`、`-p modlist` 和 client 的两个场景测试模块通过。
- [x] 7.5 全量测试，两半都要过。CI 那一半：先 `git log --stat origin/main..HEAD` 看一遍要推的提交（没有 jar、存档、`run/options.json`、`run/presets/上次.json`、反汇编结果、截图），`git push -u origin change/mod-client-render`，按刚推的提交的完整哈希找运行（`gh run list --branch change/mod-client-render --commit <完整哈希> --limit 1`，推完约一分钟才出现）等结果。本机那一半：`pwsh tools/ci/test.ps1 -Local`（新写的测试要读 `run/mods/` 的，同一个提交里加进清单，找不到文件时失败、不静默跳过）。失败的照 `docs/review-and-testing.md` 拿 main 对照：只在分支上失败的返工，main 上也失败的记下来报告。验证：CI 那次运行是成功；本机清单全部通过。
- [x] 7.6 端到端：`cargo build --release --workspace`（看 `client.exe` 的修改时间是不是刚才），照让路规矩拿到 `e2e.lock`，用 release 客户端带 `--offscreen --preset 上次` 跑现有的截图自测和 1.4 那 5 个测试视图，再截一张按键设置页（有 Carry On 的分类；第 6 组砍了就不截）。自己逐张和 1.4 的对照截图对着看。验证：截图里没有缺失贴图的品红色、没有用户名这类个人信息；和对照不一样的地方逐条写进 `review.md`，都有解释。
- [x] 7.7 性能对照，只跑一次、不测波动：release 客户端 `--offscreen --bench 10 --preset 上次` 跑一次，和 `openspec/changes/archive/` 里最近一个带 `bench.md` 的变更记的 main 同样命令的启动、进世界、平均帧时间比。数字和两边的提交号记进本变更目录的 `bench.md`，写明这是和记录比、不是同一次开机里交替跑的。有一项慢到 1.5 倍以上，才另开 worktree 编 main 认真对照、找原因；其余只记数字。跑完删掉 `e2e.lock`。验证：`bench.md` 里三项都有两边的数字和倍数。
- [x] 7.8 写 `debt.md`：design.md 的 Non-Goals 逐条抄过来，加上 D7 的三处遗留衔接、没采纳的审查意见、欠着的性能验收、和 jar 对不上又没改的地方、砍掉的项、实施中发现但没做的。每条写清楚现在是什么样、以后要做什么。验证：Non-Goals 的每一条和 D7 的三处在 `debt.md` 里都找得到。
- [x] 7.9 踩坑记录：这次变更里走进死胡同的、全量测试里本次引入的失败、采纳的审查意见里会重复犯的，记进 `docs/lessons.md`，同一个提交里在 `docs/lessons-summary.md` 加一行。单独提交。没有就跳过。验证：有记录的话两个文件都改了。
- [x] 7.10 归档和合回，不等用户确认（`docs/冲刺.md`）：main 在 7.5 之后又有新提交的，先重做 7.4 和 7.5。然后 `/openspec-archive-change mod-client-render`（提交）；在本 worktree 里合并，不签出 main 分支：`git fetch origin`，`git switch --detach main`，`git merge --no-ff change/mod-client-render`（合并说明写变更名、包含的功能、全量测试和端到端的结果、审查记录的位置），`git push origin HEAD:main`，推成功以后 `git branch -f main HEAD`；删本地分支和远端分支。推被拒绝（main 又变了）就回到本条开头。不在主工作区里做这些。验证：`git log --first-parent -1 origin/main` 是这个合并提交；`openspec list` 里没有 `mod-client-render`；`git branch -a` 里没有 `change/mod-client-render`。
- [x] 7.11 发收尾说明：做了哪些、砍了哪些、用了多久；展示清单第 6 项怎么演示（怎么搬起箱子、切第三人称看、在按键设置里改 Carry On 的键再试）；画面和改动前不一样的地方；玩家能感知的变化（搬起看按键、不装时搬不起来）；逻辑没迁、三处遗留衔接；`debt.md` 的要点；提醒 Carry On 的 jar 要放进主工作区的 `run/mods/`（本会话不往主工作区写）。验证：说明里这几项都有。
