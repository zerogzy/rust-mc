# Tasks

每组是一个功能。组内先写接口定义（函数体 `todo!()`），派子代理写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。

本变更在三天冲刺里做，例外和几个会话同时做的规矩见 `docs/冲刺.md`（和本文件对不上时以它为准）：不排源码对照、逐组跑分、测波动；不派审查子代理，任务做完主代理自查一次；测试子代理一个只做一件事、可以同时派几个；全量测试和端到端过了不等用户确认，直接归档合回 main。目标是 2026-12-24 16:00 前合回 main。

分工：主会话在本分支上做第 1～7 组和第 10 组。第 8、9 组分给帮手会话，它在 `C:\Users\12953\Desktop\rust-mc-wt\mouse` 的帮手分支 `change/mod-client-ui-mouse` 上做，分支从 2.3 的提交开出；帮手只做这两组，做完打勾提交，不推送、不归档。主会话在 10.1 之前把帮手分支合进来（`git merge --no-ff change/mod-client-ui-mouse`，`main.rs`、`gui/screen.rs`、`modlist::ALL`、根 `Cargo.toml` 的成员冲突时两边的新增都留着），第 10 组只做一次，从 10.4 起照 `docs/冲刺.md` 用 `merge.lock`。下面的砍线看帮手分支上的提交。帮手会话一直没开的，主会话做完第 7 组接着做第 8、9 组。`mod-client-render` 也从 2.3 的提交接着做：2.1 写的接口以后要改形状的，在那个提交说明的「影响」里写明改了哪个。

砍线（只有这一条）：2026-12-24 14:00 时第 8 组还没提交，第 8、9 组都不做；第 8 组提交了、第 9 组到 15:00 还没通过单项测试，丢掉第 9 组没提交的改动。砍掉以后：把规格里对应的部分删掉（第 8 组对应 `client-extensions` 的「容器界面的鼠标事件」「容器界面接口」，第 9 组对应 `specs/mousetweaks/` 整个目录），proposal.md 和 design.md 里相应的条目标上"没做"，单独提交；Mouse Tweaks 的老写法原样留在 `gui/screen.rs` 里，行为和现在一样；记进 `debt.md`，收尾说明里写明。别的组不砍，做不完就晚合回，并在收尾说明里写明晚了多久。

场景测试交给子代理写：子代理只看本变更的 `specs/`、`design.md` 和 `crates/modapi/src/client.rs` 的接口定义，不看实现代码，可以读公共测试辅助（`crates/modtest`、`crates/client/src/testkit.rs`、各场景测试文件开头的辅助函数）。规格里每个场景对应一个测试，测试函数上的注释按「能力 / 需求 / 场景名」写。子代理在后台写测试时，主代理读这一组要照的原版源码、NeoForge 源码和 jar 字节码，不改子代理会编译到的文件。

单项测试的命令（cargo 用 PowerShell 跑，看 `Finished` 和测试结果）：`cargo test -p modapi`；client 的场景测试是 `#[cfg(test)]` 模块，用 `cargo test -p client --bins scenario_<能力>`；模组 crate 用 `cargo test -p <crate>`。一组提交前跑这一组改过的每个 crate 的全部测试。

全程守住：

- 不为了让测试通过而削弱测试。现有的界面、血条、饥饿条、设置测试不改断言（第 9 组删 `mouse_tweaks` 这一个测试除外，它的场景由 `specs/mousetweaks` 的场景测试接替）。
- 不往主工作区 `C:\Users\12953\Desktop\rust-mc`、`C:\Users\12953\Desktop\rust-mc-wt\item-be`、`rust-mc-wt\main`、`rust-mc-wt\dev-tools` 写任何东西；`reference/` 从主工作区只读。
- 模组 jar 只用 `javap` 和解压读，不执行；jar 和反汇编结果不进仓库。
- 测试只结束自己启动的进程（按 PID）；不碰用户的存档和 `run/options.json`；临时目录和测试世界用 `rmc-test-` 前缀，测完自己删。
- 和 sim 线同时改的文件照 design.md D14：新代码放新文件，那几个文件里只加必须的几行。
- 让路：跑端到端或跑分之前，先在 `C:\Users\12953\Desktop\rust-mc-wt\e2e.lock` 写一行（哪条线、几点开始），跑完删掉；每次编译、跑测试之前先看这个文件，在就等它消失。文件已经在、而且是别的线写的，就等，不抢。
- AppleSkin、Mouse Tweaks 的行为以 jar 为准：规格和 jar 对不上时先改规格（单独提交），在 `review.md` 记一笔，再写代码（design.md D9）。

## 1. 准备（文档和运行文件，不写场景测试：没有行为）

- [x] 1.1 文档（单独提交）：`docs/总纲/计划.md` 第 10 节「路线」的第 3、4、5 步换成 design.md D13 的文字；「进度」的「模组接口」小节末尾加一句冲刺开始和 `docs/冲刺.md` 的位置。验证：`git show --stat HEAD` 只有这一个文件；路线的文字和 D13 一致；「原则」一节没有改动。
- [x] 1.2 运行文件：确认本 worktree 里有 `run/presets/上次.json`、`shaders/vanilla/`、`run/mods/` 下的三个 jar（缺的从主工作区复制，只复制不改原件；两个试点 jar 缺的从 design.md「Context」写的文件名对应的 Modrinth 地址下载）：`mcw-windows-2.4.3-mc26.3neoforge.jar`、`appleskin-neoforge-mc26.3-3.0.10.jar`（80,755 字节，sha1 `1eaf890236c4d0815a3bd0933fd55174ff6249cd`）、`MouseTweaks-neoforge-mc26.3-2.31.jar`（74,133 字节，sha1 `de224d4e3c270b749345c3a6703b51336a3ce5d3`）。验证：三个 jar 的 sha1 对得上（窗户的是 `24c3cf603bba458f2b8dc06e3739cb9dc755b6cf`）；`git status --short` 里没有这些文件。
- [x] 1.3 确认能读字节码：用 JDK 17 的 `javap -c -p -classpath <jar> squeek.appleskin.client.HUDOverlayHandler` 和 `yalter.mousetweaks.Main` 各跑一次，输出写到会话的临时目录（不是仓库里）。验证：两次都有方法的字节码输出。

## 2. 扩展槽、注册和层的顺序（`client-extensions` 的「模组在初始化时注册客户端内容」「模组注册 HUD 层」，「模组注册按键」的"重名"）

- [x] 2.1 主代理写接口定义（design.md D1～D8 的全部接口，一次写全，后面各组的子代理都照它写测试）：`crates/sim/src/hooks/mod.rs` 的 `Registrar::ext`、`mod_id`、`error` 和 `Hooks::ext`（这四个直接写实现，带单元测试）；`crates/modapi/src/client.rs` 的 `ClientContent`、`ClientRegistrar`、`KeyMapping`、`GuiGraphics`、`LayerCtx`、`LocalPlayer`、`ContainerScreen`、`MouseButtonEvent`、`MouseScrollEvent`、`GatherTooltip`、`ClientTooltipComponent`、`ClientTick`，方法体 `todo!()`；`crates/modapi/src/lib.rs` 加 `pub mod client;`；`crates/modtest/src/client.rs` 的 `Recorded` 和假的 `LocalPlayer`（方法体 `todo!()`）。验证：`cargo check --workspace --all-targets` 有 `Finished`；`cargo test -p sim --lib hooks` 通过。
- [x] 2.2 派子代理写场景测试 `crates/modapi/tests/scenario_client_extensions.rs`：「模组在初始化时注册客户端内容」的"注册的内容查得到""处理器的先后"和"没有模组注册时只有原版的"的层顺序那一半；「模组注册 HUD 层」4 个；「模组注册按键」的"重名"。测试模组定义在测试文件里，用 `sim::hooks::build` 建。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 2.3 实现 `ClientRegistrar` 和 `ClientContent`（注册、层的插入顺序照 `RegisterGuiLayersEvent.register`、重名和找不到参照时报错）。单元测试：插在最前、最后，连着插多个。验证：2.2 的场景测试通过；`cargo test -p modapi`、`cargo test -p sim` 通过。提交。

## 3. 画图接口和模组贴图（`client-extensions` 的「画图接口」）

- [x] 3.1 先试风险：在一个临时测试里把 AppleSkin jar 的 `assets/appleskin/textures/icons.png` 读出来放进 GUI 图集。验证：放得进去（放不进去时照 design.md「Risks」处理，处理不了就停下报告）。临时测试不提交。
- [x] 3.2 派子代理写场景测试 `crates/client/src/scenario_client_extensions.rs`（`#[cfg(test)]` 模块，`main.rs` 加 `mod` 一行），本组写「画图接口」4 个场景；测试 jar 在 `rmc-test-` 临时目录里用 `zip` 现场拼。验证：测试能编译，运行时失败。
- [x] 3.3 实现 `crates/client/src/gui/modgfx.rs`（`GuiGraphics` 的客户端实现）和 `Gui::tex` 按命名空间从模组 jar 读贴图、精灵（design.md D2）；实现 `modtest::client::Recorded`。单元测试：`Recorded` 按调用顺序记录；找不到的贴图只警告一次。验证：本组场景测试通过；`cargo test -p client --bins gui`、`cargo test -p modtest` 通过。提交。

## 4. HUD 层的调用、客户端每刻和玩家数据（`client-extensions` 的「HUD 层的调用」「客户端每刻事件」）

- [x] 4.1 派子代理在 `crates/client/src/scenario_client_extensions.rs` 加「HUD 层的调用」6 个场景、「客户端每刻事件」3 个场景。验证：测试能编译，运行时失败。
- [x] 4.2 拆 `gui/vitals.rs` 的 `draw_meters`，按层的顺序表画（design.md D4），算左右高度；`main.rs` 调用处换成新入口。先写一个单元测试：没有模组层时，新入口的绘制调用序列和拆之前的 `draw_meters` 逐个一样（生存满状态、濒死抖动、饥饿效果、创造模式四种情况）。验证：这个测试通过；现有血条、饥饿条测试不改、通过。
- [x] 4.3 `crates/client/src/hooks.rs` 加 `LocalPlayer` 的客户端实现和 `client_tick`，`camera.rs` 每刻里在 `player_tick` 后面调（design.md D7、D8）。验证：本组场景测试通过；`cargo test -p client --bins` 里 `vitals`、`scenario_mod_events`、`scenario_client_extensions` 通过。提交。

## 5. AppleSkin 的 HUD（`appleskin` 的「AppleSkin 在模组列表里」「AppleSkin 的 HUD 层」「HUD 叠加的显示条件」「饱和度外框」「消耗度进度条」「闪烁」「手上食物的饥饿和饱和度预览」「血量预览」）

- [x] 5.1 主代理建 crate `mods/appleskin`（进工作区成员、只依赖 `modapi`），写 `MOD` 和各模块的空壳；`crates/modlist` 的 `ALL` 末尾加 `&appleskin::MOD`。读 `HUDOverlayHandler`（含 `Overlay` 和子类、`HeldFoodCache`）、`FoodHelper`、`ModConfig` 的字节码，和 `specs/appleskin` 的数字逐条核对；对不上的先改规格（单独提交）。验证：`cargo check --workspace --all-targets` 有 `Finished`；核对结果（对上，或改了哪几处）记进 `review.md`。
- [x] 5.2 派子代理写场景测试 `mods/appleskin/tests/scenario_appleskin.rs`（用 `modtest::client::Recorded` 和假的 `LocalPlayer`，不读本机文件）：上面列的需求里除"图标图从 jar 读到"以外的全部场景；`crates/modlist/tests/scenario_mod_loading.rs` 加"列表里有 AppleSkin"；"图标图从 jar 读到"写在 `crates/client/src/scenario_appleskin.rs`，读 `run/mods/` 的 jar，找不到 jar 时失败，同一个提交里加进 `tools/ci/test.ps1` 的本机清单。验证：测试能编译，运行时失败。
- [x] 5.3 照字节码移植六个层、每刻的闪烁、`HeldFoodCache`、`FoodHelper`（design.md D9），文件头写来源，配置写成常量。验证：本组场景测试通过；`cargo test -p appleskin`、`cargo test -p modlist`、`cargo test -p client --bins scenario_appleskin` 通过。提交。
- [x] 5.4 测试视图 `--ui-test appleskin:hud`（design.md D12）。验证：debug 客户端带 `--offscreen --preset 上次 --ui-test appleskin:hud` 出一张截图，自己看：饥饿条上有饱和度的黄色外框、下面有消耗度进度条、面包能恢复的三格在闪。提交。

## 6. 提示框组件和 AppleSkin 的食物提示框（`client-extensions` 的「提示框组件」，`appleskin` 的「食物提示框」）

- [x] 6.1 派子代理写场景测试：`crates/client/src/scenario_client_extensions.rs` 加「提示框组件」4 个；`mods/appleskin/tests/scenario_appleskin.rs` 加「食物提示框」的全部场景。验证：测试能编译，运行时失败。
- [x] 6.2 `gui/screen.rs` 的 `tooltip` 加组件列表、照 design.md D6 排版；`Screen` 画物品提示框的地方触发收集事件。单元测试：没有组件时，位置和大小与改之前逐像素一样（一行、多行、带物品的三种）。验证：「提示框组件」场景通过；现有提示框测试不改、通过。
- [x] 6.3 照字节码移植 `TooltipOverlayHandler`、`FoodTooltip`、`FoodTooltipRenderer`；先和规格的数字核对，对不上的先改规格。验证：「食物提示框」场景通过；`cargo test -p appleskin` 通过。
- [x] 6.4 测试视图 `--ui-test appleskin:tooltip`。验证：截图里面包的提示框有三个饥饿图标和三个饱和度图标。提交。

## 7. 按键（`client-extensions` 的「模组注册按键」其余 5 个场景、「查询按键有没有按下」，「模组在初始化时注册客户端内容」里"按键设置页的条目数"那一半）

- [x] 7.1 派子代理在 `crates/client/src/scenario_client_extensions.rs` 加这些场景；设置文件读写到 `rmc-test-` 临时目录，不碰 `run/options.json`。验证：测试能编译，运行时失败。
- [x] 7.2 实现 design.md D3：`crates/client/src/modkeys.rs`（26.3 键码对照表、启动时套用绑定、记点击）、`Options.mod_keys`、按键设置页列出和改绑、`main.rs` 键盘事件里记点击和打开界面时全部松开。单元测试：对照表和原版 26.3 `Options.java` 里的默认键逐个对上（`key.forward` 26 是 W、`key.left` 4 是 A、`key.inventory` 8 是 E、`key.jump` 44 是空格、`key.sneak` 225 是左 Shift、`key.sprint` 224 是左 Ctrl、`key.hotbar.1` 30 是 1、`key.togglePerspective` 62 是 F5）；旧设置文件（`crates/client` 现有的设置测试数据）读得进。验证：本组场景测试通过；`cargo test -p client --bins options`、`pages` 相关测试通过。提交。

## 8. 容器界面的鼠标事件和容器界面接口（`client-extensions` 的「容器界面的鼠标事件」「容器界面接口」；可砍，见开头）

- [x] 8.1 派子代理在 `crates/client/src/scenario_client_extensions.rs` 加「容器界面的鼠标事件」6 个、「容器界面接口」5 个。验证：测试能编译，运行时失败。
- [x] 8.2 实现 design.md D5：`Screen` 里把"点一格"提成一个方法；`crates/client/src/gui/modscreen.rs` 实现 `ContainerScreen`；鼠标分发提成不依赖窗口的函数，`main.rs` 原来调 `sc.mouse_down` / `mouse_move` / `mouse_up` / `wheel` 的地方换成调它；`Screen::wheel` 返回用掉了没有（这一步 `tweak_wheel` 还留着、仍然先调，行为不变）。验证：本组场景测试通过（"界面没用掉的滚轮触发"要在物品栏里没有可滚的东西时通过）；`cargo test -p client --bins screen` 现有测试不改、通过。提交。

## 9. Mouse Tweaks 搬成模组（`mousetweaks`；可砍，见开头；删老写法和加模组在同一个提交里）

- [x] 9.1 读 `yalter.mousetweaks.Main`、`handlers.GuiContainerHandler`、`Config` 的字节码，和 `specs/mousetweaks` 的场景核对，对不上的先改规格（单独提交）。建 crate `mods/mousetweaks`（空壳）。验证：`cargo check --workspace --all-targets` 有 `Finished`；核对结果记进 `review.md`。
- [ ] 9.2 派子代理写场景测试 `crates/client/src/scenario_mousetweaks.rs`：`specs/mousetweaks` 的全部场景（"不装时手势不生效"的模组列表给 `[incontrol]`）；`crates/modlist/tests/scenario_mod_loading.rs` 加"列表里有 Mouse Tweaks"。验证：测试能编译，运行时失败。
- [ ] 9.3 照字节码移植（design.md D10），`crates/modlist` 的 `ALL` 末尾加 `&mousetweaks::MOD`；从 `gui/screen.rs` 删掉老写法（`tweakable`、`mine`、`tweak_put`、`tweak_drag`、`tweak_wheel`、`wheel_result`、`push_to`、`give` 里只给手势用的、字段 `tweak`、测试 `mouse_tweaks`），`Screen::wheel` 不再调 `tweak_wheel`。验证：`cargo test -p client --bins scenario_mousetweaks`、`cargo test -p client --bins screen`、`cargo test -p mousetweaks`、`cargo test -p modlist` 通过；在 `gui/screen.rs` 里搜 `tweak` 没有结果。提交。

## 10. 收尾

- [ ] 10.1 场景对照表：把三份规格的每个场景和对应的测试文件、测试名列成表，写在 `review.md` 开头；没有测试的补上，补不了的写明由端到端的哪一步覆盖。砍掉的组在这里写明。验证：表里的场景数和规格一样（用 `openspec show mod-client-ui --json --deltas-only` 数）。
- [ ] 10.2 自查，只做一次，不派审查子代理（`docs/冲刺.md` 例外 2）：主代理自己通读 `git diff main...HEAD`，对着 10.1 的对照表看每个场景都有测试、测试没被削弱。重点看：处理器里拿锁以后会不会再进同一把锁；模组贴图读不到、jar 是坏的时候崩不崩；HUD 每帧有没有分配；鼠标分发有没有哪条路径丢了松开事件（会卡在拖动状态）；`options.json` 旧文件、坏字段读不读得进；AppleSkin、Mouse Tweaks 的数值抽查和字节码对不对得上。查了什么、查出什么记进 `review.md`。只改三类：会崩或卡死、会坏存档或丢数据（含丢设置）、展示时看得出来。改完、单项测试通过后单独提交，不查第二遍；其余的逐条记进 `debt.md`。验证：查出的每条在 `review.md` 里都有"改了"或"记 debt"的结论；改了的都有对应的提交。
- [ ] 10.3 `docs/总纲/计划.md`「进度」的「模组接口」小节加一行，写本变更做了什么、试点是哪两个。单独提交。验证：`git diff HEAD~1 --stat` 只有这个文件。
- [ ] 10.4 把最新的 main 合进分支：`git merge main`（不用 rebase）。和 sim 线的冲突两边的新增都留着（design.md D14）；`gui/screen.rs` 冲突时，sim 线改的箱子排数和标题留着，本变更删掉的手势代码照样删。验证：`cargo build --workspace` 有 `Finished`；`cargo test -p modapi`、`-p appleskin`、`-p mousetweaks`、`-p modlist` 和 client 的三个场景测试模块通过。
- [ ] 10.5 全量测试，两半都要过。CI 那一半：先 `git log --stat origin/main..HEAD` 看一遍要推的提交（没有 jar、存档、`run/options.json`、`run/presets/上次.json`、反汇编结果），`git push -u origin change/mod-client-ui`，按刚推的提交的完整哈希找运行（`gh run list --branch change/mod-client-ui --commit <完整哈希> --limit 1`，推完约一分钟才出现）等结果。本机那一半：`pwsh tools/ci/test.ps1 -Local`。失败的照 `docs/review-and-testing.md` 拿 main 对照：只在分支上失败的返工，main 上也失败的记下来报告。验证：CI 那次运行是成功；本机清单全部通过，新加的 `scenario_appleskin` 在清单里、不是 0.00 秒空跑。
- [ ] 10.6 端到端：`cargo build --release --workspace`（看 `client.exe` 的修改时间是不是刚才），照开头的让路规矩拿到 `e2e.lock`，用 release 客户端带 `--offscreen --preset 上次` 跑现有的截图自测、`--ui-test appleskin:hud`、`--ui-test appleskin:tooltip`，跑 design.md D12 的截图检查脚本，自己再看一遍截图。验证：检查脚本退出码 0；截图里没有缺失贴图的品红色；截图里没有用户名这类个人信息。
- [ ] 10.7 性能对照，只跑一次、不测波动：release 客户端 `--offscreen --bench 10 --preset 上次` 跑一次，和 `openspec/changes/archive/2026-12-23-mod-registry/bench.md` 里 main 最近一次同样命令的启动、进世界、平均帧时间比。数字和两边的提交号记进本变更目录的 `bench.md`，写明这是和记录比、不是同一次开机里交替跑的。有一项慢到 1.5 倍以上，才另开 worktree 编 main 认真对照、找原因；其余只记数字。跑完删掉 `e2e.lock`。验证：`bench.md` 里三项都有两边的数字和倍数。
- [ ] 10.8 写 `debt.md`：design.md 的 Non-Goals 逐条抄过来，加上没采纳的审查意见、欠着的性能验收、D7 写的和 NeoForge 不一样的地方、砍掉的组、实施中发现但没做的。每条写清楚现在是什么样、以后要做什么。验证：Non-Goals 的每一条在 `debt.md` 里都找得到。
- [ ] 10.9 踩坑记录：这次变更里走进死胡同的、全量测试里本次引入的失败、采纳的审查意见里会重复犯的，记进 `docs/lessons.md`，同一个提交里在 `docs/lessons-summary.md` 加一行。单独提交。没有就跳过。验证：有记录的话两个文件都改了。
- [ ] 10.10 归档和合回，不等用户确认（`docs/冲刺.md`）：main 在 10.5 之后又有新提交的（sim 线先合回了），先重做 10.4 和 10.5。然后 `/openspec-archive-change mod-client-ui`（提交）；在本 worktree 里合并，不签出 main 分支（两条线各有 worktree，main 同时只能被一处签出）：`git fetch origin`，`git switch --detach main`，`git merge --no-ff change/mod-client-ui`（合并说明写变更名、包含的功能、全量测试和端到端的结果、审查记录的位置），`git push origin HEAD:main`，推成功以后 `git branch -f main HEAD`；删本地分支和远端分支。推被拒绝（main 又变了）就回到本条开头。不在主工作区里做这些。验证：`git log --first-parent -1 origin/main` 是这个合并提交；`openspec list` 里没有 `mod-client-ui`；`git branch -a` 里没有 `change/mod-client-ui`。
- [ ] 10.11 发收尾说明：做了哪些、砍了哪些、比 16:00 晚了多久；展示清单第 3 项怎么演示（拿什么物品看 HUD、指着什么看提示框、怎么演示右键拖和滚轮；模组按键这一项要等 Carry On 那个变更才有模组用到）；和原件不一样的地方（design.md D5 的滚轮先后、D7）；`debt.md` 的要点；提醒 AppleSkin 的 jar 要放进主工作区的 `run/mods/` 才有贴图（本会话不往主工作区写）；本 worktree 和它的 `target/` 先留着，下一段还用。验证：说明里这几项都有。
