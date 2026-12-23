# Tasks

每组是一个功能。组内先写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。标"需用户"的任务，要先经用户同意或由用户完成。

场景测试交给子代理写：子代理只看本变更的 `specs/`、`design.md` 和接口定义，不看实现代码，可以读公共测试辅助（`crates/modtest`、`crates/client/src/testkit.rs`、各场景测试文件开头的辅助函数）；测试函数上的注释按「能力 / 需求 / 场景名」写。规格里改写、删掉了的需求，原来对应的测试由这个子代理按新规格改或删（delta spec 已经在提案提交里单独提交了）。子代理在后台写测试时，主代理读这一组要照的源码、把实现要点记下来，不改子代理会编译到的源文件。

单项测试的命令点名测试程序（`docs/review-and-testing.md`「什么时候跑什么」）：改代码时 sim 用 `cargo test -p sim --lib --test scenario_mod_events`，client 用 `cargo test -p client --bins <模块名>`（client 的场景测试是 `#[cfg(test)]` 模块，模块名如 `scenario_mod_events`），incontrol 用 `cargo test -p incontrol --lib --test scenario_incontrol_rules`，assets 用 `cargo test -p assets --lib --test scenario_mod_resources`；一组提交前跑这个 crate 的全部测试。cargo 用 PowerShell 跑。

源码对照（每个移植的组最后一个任务）：这一组提交后，派一个只读子代理，只给它这一组的改动（`git diff <上一组的提交>..<这一组的提交>`）和 design.md 这一条决策「对照」里列的源文件，让它逐个方法、逐个分支列出没照搬的地方（design.md「有意不照搬」里写了的不算）。子代理在后台跑，主代理接着做下一组；意见回来后逐条判断，采纳的单独提交，在下一组提交之前改完，记进 `review.md`。

跑分一律钉 P 核：`cmd /c start "" /affinity FFF /high /wait /b <exe> <参数>`；和对照的那一边在同一次开机里交替跑，比中位数；跑的时候本机不编译、不跑测试，先等别的 worktree 的 cargo、rustc 和测试程序结束。客户端两边带同一个 `--preset 上次`，先比「分段 GPU ms」确认负载一样。数字记本变更目录的 `bench.md`，写明命令和两边的提交号。等跑分的时候写 `review.md`、场景对照表，读下一组的源码。

## 1. 文档和基线（不写场景测试：只有文档和数字）

- [x] 1.1 文档（单独提交）：`docs/总纲/计划.md`「架构」第 10 节讲事件总线的那一条，加上"处理器 panic 时不接住，游戏崩溃，照 NeoForge 事件总线（接住、记日志、原样再抛）；往外传之前写一条含模组 ID 和事件名的日志"，以及"破坏、放置事件里命令的执行时机见 OpenSpec 变更 `vanilla-parity` 的 design.md D7、D8"。验证：`git show --stat HEAD` 只有 `docs/总纲/计划.md`；文字和 design.md D1 一致。
- [x] 1.2 准备对照用的 main：`git -C ..\rust-mc-wt\main checkout --detach main`（没有这个 worktree 就 `git worktree add --detach ..\rust-mc-wt\main main`），把 `run/presets/上次.json`、`run/mods/`、`shaders/vanilla/` 复制过去（只复制）。在那里编产品配置的 `bench_hooks` 和 `client`（`cargo build --release -p bench_hooks -p client`），再用 `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1`、`CARGO_PROFILE_RELEASE_LTO=fat`、`CARGO_TARGET_DIR=<系统临时目录>\rmc-test-vp-main-fat` 编一个 `bench_hooks`，这个 exe 留到收尾。验证：三个 exe 都在，`bench.md` 记下 main 的提交号和三条命令。
- [ ] 1.3 量波动，定判法（design.md D11）。挖方块已有记录（3.6%），判法是 cgu1 + fat LTO。爆炸、自然生成、随机刻、客户端的平均帧时间、1% 低帧、启动、进世界没记过：先看归档的 `openspec/changes/archive/2026-12-23-mod-registry/bench.md` 第 5.3、5.4 节里同一份代码两个 exe 的数字够不够算出这几项的波动；不够的，在 main 的 worktree 里多编一个只加了一个不调用的函数的产品配置 exe（改动不提交），两个 exe 交替跑 7 轮，取各 exe 中位数之间的差。把波动记进 `docs/bench-noise.md`（单独提交），逐项按"线不小于波动的两倍用产品配置，否则用 cgu1 + fat LTO"定判法，写在本任务下面。验证：`docs/bench-noise.md` 里这几项都有一行；本任务下面逐项写着判法；`bench.md` 里有 main 各项的基线数字。
  冲刺（`docs/冲刺.md`，2026-12-24 用户让本变更照它做）：不做完，欠的记在 `debt.md`「性能验收」。

## 2. 处理器出错和调用顺序（能力 `mod-events` 的「处理器出错」「处理器的调用顺序」）

- [x] 2.1 先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项：本组改的是每次派发都走的循环，不分配、不加锁。验证：2.3 的实现里循环内没有分配和加锁（自查时对着代码看）。
- [x] 2.2 派子代理改 `crates/sim/tests/scenario_mod_events.rs`：加「处理器出错」的 1 个场景（触发处用 `std::panic::catch_unwind` 接住，日志用 `world::log::Capture`）；「同一优先级」对照新写法核对已有的 `order_same_priority`，不一样就改，注释照新场景。不用先写接口：处理器的注册方式不变。验证：测试能编译；「处理器出错」因为日志里没有那一条而失败，其余通过。
- [x] 2.3 实现（design.md D1）：`world::log::error`；`Hooks` 记下模组 ID 列表；`Hooks::fire` 里的守卫。单元测试：遗留处理器 panic 时日志写"内置"；命令引起的第二层事件里 panic 时只写一条（design.md D1，命令在 `fire` 返回以后才执行）；`no_handlers_no_alloc` 照样通过。验证：`cargo test -p sim --lib --test scenario_mod_events` 通过；提交前 `cargo test -p sim`、`cargo test -p world` 通过。
- [x] 2.4 提交前自查：对照规格这两条需求，每个场景都有测试、注释按「能力 / 需求 / 场景名」；`git diff` 里测试文件的删除行没有改弱断言；稳定性能必查项逐条过。验证：查出的问题已改掉。
- [ ] 2.5 这一组提交后量一次（design.md D11）：`bench_hooks` 四项，和 main 比，各按 1.3 定的判法（用 cgu1 + fat LTO 的，本分支编到 `rmc-test-vp-branch-fat`，这个 exe 留着给第 6 组当对照）。验证：`bench.md` 里有这一组四项的数字，都在线内；没过线的已经在这一组处理，或者连续 3 次改动都看不出差别后报告了用户。
  冲刺：爆炸超线、三次改动看不出差别（`bench.md` 第 3 节），不再处理，记在 `debt.md`「性能验收」，收尾报告里报告用户。

## 3. 玩家每刻事件和死着的玩家（能力 `mod-events` 的「玩家每刻事件（含死着、睡着）」「死着的玩家照常收到命令」；原来的「玩家每刻事件」删掉）

- [x] 3.1 先 grep 出依赖旧行为的测试，列进本任务下面：`crates/client/src/scenario_mod_events.rs` 的 `player_tick_not_when_dead`、`player_tick_not_when_asleep`；`crates/client/src/camera.rs` 测试里断言重生的（`sleeping`）；`crates/client/src/scenario_mod_attachments.rs` 的「死后保留和不保留」；另外搜 `respawn`、`check_death`、`vitals.dead` 在测试里的用法，看有没有靠"死了以后物品栏还在"的。验证：清单写在本任务下面，每条写明要不要改、谁改（规格场景的测试归 3.2 的子代理，单元测试归主代理）。
  清单（2026-12-24 grep `respawn`、`check_death`、`vitals.dead`、`alive()`、`asleep`）：
  - `crates/client/src/scenario_mod_events.rs` 的 `player_tick_not_when_dead`、`player_tick_not_when_asleep`：随旧需求删掉，换成「死着和睡着时照常触发」；`player_tick_every_tick` 注释换成新需求名。3.2 的子代理改。
  - `crates/client/src/camera.rs` 测试（约 1700 行，睡觉、在床边重生）：只看位置、血量、`spawned`，不看物品栏，不用改。
  - `crates/client/src/scenario_mod_attachments.rs` 的 `死后保留和不保留`：只看附件，不看物品栏，不用改。
  - `mods/incontrol/tests/scenario_incontrol_rules.rs` 约 278 行（`effects_not_when_dead`）：靠的是 InControl 自己的提前返回，不靠物品栏；归第 5 组随旧需求删。
  - `crates/modtest` 的 `Game::respawn`、`Game::apply`：不经过 client 的物品栏，本组不用改；`apply` 的新命令归 4.1。
  - `main.rs` 的 `--ui-test respawn`（约 1215 行）：不是测试函数，走 `camera.respawn()`，新行为下照常。
- [x] 3.2 派子代理改 `crates/client/src/scenario_mod_events.rs`：「玩家每刻事件（含死着、睡着）」的 2 个场景（原来「玩家每刻事件」的"每刻一次"的测试留着、注释换成新需求名；"死了和睡觉时不触发"的两个测试随旧需求删掉，换成"死着和睡着时照常触发"）；「死着的玩家照常收到命令」的 3 个场景。告诉它怎么用 `testkit` 让玩家死亡、睡觉、重生，怎么看地上的掉落。验证：测试能编译；新场景因为还没实现而失败。
- [x] 3.3 实现（design.md D2、D3）：`hooks::player_tick` 去掉死着、睡着的提前返回；`settle_death`、新的世界事件、三处调用；`check_death` 去掉撒东西；`Camera::respawn` 清空物品栏。按 3.1 的清单改单元测试。验证：`cargo test -p client --bins scenario_mod_events` 通过；提交前 `cargo test -p client`、`cargo test -p sim` 通过。
- [x] 3.4 提交前自查（同 2.4 的三项；稳定性能必查项里看每刻的路径：`settle_death` 在玩家活着时只是一次判断）。验证：查出的问题已改掉。
- [x] 3.5 源码对照：照文件开头的做法，对照 design.md D2、D3 列的源文件。验证：`review.md` 里有这一组的对照意见和处理。

## 4. 两条新命令（能力 `mod-events` 的「往玩家物品栏里加物品的命令」「在玩家身上生成掉落物的命令」「处理器通过命令改动世界」）

- [x] 4.1 主代理写接口定义（design.md D4）：`sim::hooks::Cmd` 加 `InventoryAdd`、`SpawnAtPlayer`，`for_player()` 对它们为真，`modapi` 照常导出；client 的 `apply` 里两支先写 `todo!()`；`Inventory` 上按 `i32` 数量加的方法签名（函数体 `todo!()`）。先 grep 出对 `Cmd` 做穷尽匹配、或者手工解释命令的地方（`crates/modtest`、各场景测试的辅助函数），一起补上分支。验证：`cargo check --workspace --all-targets` 通过。
- [x] 4.2 派子代理在 `crates/client/src/scenario_mod_events.rs` 加「往玩家物品栏里加物品的命令」的 4 个场景（超过一组的拆开放、没全放进去时执行后续命令、数量是 0 时不成功、创造模式放不下也算成功）和「在玩家身上生成掉落物的命令」的 2 个场景（在玩家身上生成掉落物、数量是 0 时不生成）；「处理器通过命令改动世界」只是在命令清单里加了这两条的名字，原有 5 个场景的测试不动。验证：测试能编译，新场景因为 `todo!()` 而失败。
- [x] 4.3 实现（design.md D4）：`Inventory` 的新方法（单元测试逐条对照 `Inventory.add`：先叠选中格、再副手、再第 0 到 35 格，没有能叠的放第一个空格；一轮没放进去就停；创造模式丢掉剩下的算成功；数量小于等于 0 不成功）；`apply` 的两支；`SpawnAtPlayer` 的拆分和 64 个的上限（单元测试：300 个拆成 255 + 45；超过上限时写一条警告）。验证：`cargo test -p client --bins scenario_mod_events` 通过；提交前 `cargo test -p client`、`cargo test -p sim`、`cargo test -p modtest` 通过，`cargo check --workspace --all-targets` 通过。
- [x] 4.4 提交前自查（同 2.4 的三项；坏数据：`count` 是 `i32::MAX`、`i32::MIN` 时不卡、不崩，各有一个单元测试）。验证：查出的问题已改掉。
- [x] 4.5 源码对照：对照 design.md D4 列的源文件。验证：`review.md` 里有这一组的对照意见和处理。

## 5. InControl 的间隔计数、give 和 drop（能力 `incontrol-rules` 的「玩家效果规则按每个玩家的刻数看」「give 和 drop 的物品写法」「give 和 drop 有几项时只挑一项」「give 给物品的做法」；原来的「玩家效果规则按间隔看」删掉）

- [x] 5.1 先 grep 出断言旧形状的测试，列进本任务下面：`mods/incontrol/src/rules.rs` 的 `bad_values_rejected`（count 65、`"100 …"`、`"0 …"` 报错，64 和 1 能过）；`mods/incontrol/tests/scenario_incontrol_rules.rs` 的 `deny_still_runs_actions`（`"3 minecraft:diamond"`）、`effects_every_20_ticks`、`effects_not_when_dead`；测试辅助里数 `Cmd::Give` 的地方（改成也认 `InventoryAdd`）。验证：清单写在本任务下面，每条写明谁改。
  清单（2026-12-24 grep `"give"`、`"drop"`、`gives(`、`Cmd::Give`）：
  - `mods/incontrol/src/rules.rs` 的 `bad_values_rejected`：`count` 65、`"100 …"`、`"0 …"` 不再报错（数量没上限、前面带数量的整串当 id 认不出才报错），64 和 1 的那一句改成新的读法。主代理在 5.3 改，提交说明里写明。
  - `mods/incontrol/tests/scenario_incontrol_rules.rs` 的 `deny_still_runs_actions`（`"3 minecraft:diamond"`）：改成对象写法；`effects_every_20_ticks`：按新需求改（计数在世界附件上，要 `g.apply` 交出的 `SetData`）；`effects_not_when_dead`：随旧需求删掉；辅助函数 `gives` 改成也认 `InventoryAdd`（按 `count` 算）。5.2 的子代理改。
  - `first_rule_only`（`"give": "minecraft:diamond"`）：读法不变，只靠 `gives` 认新命令，不用改。
  - `rules.rs` 别的单元测试、client 里的 `"give"`（essentials 的 kit 命令）和 InControl 无关。
- [x] 5.2 派子代理写场景测试。`mods/incontrol/tests/scenario_incontrol_rules.rs`：「玩家操作类规则只取第一条对上的」的"拒绝时动作照样执行"（改成对象写法）；只看规则读得对不对、给了多少的放这里：「give 和 drop 的物品写法」的"前面带数量的旧写法不认""drop 的数量没有上限"，「give 和 drop 有几项时只挑一项」的"几项时只给一项""权重"，「give 给物品的做法」的"数量是 0 时什么也不发生"；「玩家效果规则按每个玩家的刻数看」的"每 20 刻给一次""进世界第一刻不给"（原来「玩家效果规则按间隔看」的"每 20 刻给一次"的测试按新需求改，"死了不给"的测试随旧需求删掉）。新文件 `crates/client/src/scenario_incontrol_rules.rs`（`#[cfg(test)]` 挂进 `main.rs`，规则目录用系统临时目录下的 `rmc-test-*`）：要看物品栏格子和地上掉落的放这里：「give 给物品的做法」的"超过 64 个的拆开放""放不全时再掉出一整份""一点也放不下"，「玩家效果规则按每个玩家的刻数看」的"睡着时照常给""死着时给的重生后没有了""重生后接着数""重新进世界从 1 数起"（最后一个用 `session` 的打开、保存、关闭，世界用 `rmc-test-*`）。「玩家操作类规则只取第一条对上的」的"同一格换上的方块被挖掉"放第 6 组，"放置被拒绝时换上的方块被盖掉"放第 7 组。告诉它：这个测试程序装全局注册表时模组列表里要有 `incontrol`（design.md D5）。验证：测试能编译；新场景因为还没实现而失败。
- [x] 5.3 实现解析（design.md D6）：`rules.rs` 的 `stack` 照 `Tools.parseStackWithFactor` 重写，`Acts.give`、`Acts.drop` 换成新的项。单元测试：`"0.5=minecraft:diamond"` 的权重是 0.5；`"x=minecraft:diamond"` 整串当 id（认不出，报错）；`count` 是 `3.7` 读成 3、是 `"5"` 读成 5、是 `"x"` 报错、超出 32 位报错；`{"empty": true}`；带 `{` 的字符串报错。按 5.1 的清单改 `bad_values_rejected`。验证：`cargo test -p incontrol --lib` 通过。
- [x] 5.4 实现执行（design.md D5、D6）：`commands` 里 give、drop 的挑选和命令；注册 `incontrol:tick_counter`；`effects` 改成按附件计数，去掉死着、睡着的判断。单元测试：权重挑选照 `getRandomItem`（给定随机数 0、0.5、1 时各挑中哪一项；全没挑中时不交命令）；只有一项时不抽随机数。验证：`cargo test -p incontrol --lib --test scenario_incontrol_rules` 通过，`cargo test -p client --bins scenario_incontrol_rules` 通过；提交前 `cargo test -p incontrol`、`cargo test -p client`、`cargo test -p modtest` 通过。
- [x] 5.5 提交前自查（同 2.4 的三项；坏数据：规则 json 里 give、drop 写成数字、`null`、嵌套数组时报错不崩）。验证：查出的问题已改掉。
- [x] 5.6 源码对照：对照 design.md D5、D6 列的源文件（InControl 的源码在项目外，只读）。验证：`review.md` 里有这一组的对照意见和处理。

## 6. 破坏方块事件（能力 `mod-events` 的「破坏方块事件」）

- [x] 6.1 先读稳定性能审查必查项：`Edits::dig` 是基准里的热函数，没有处理器时的路径不能多做事。再 grep 出断言旧顺序的测试，列进本任务下面：`crates/sim/src/hooks/mod.rs` 的 `break_and_place_cmds_run_after`（挖的那一半）、`cancel_stops_but_keeps_cmds`；`crates/client/src/scenario_mod_events.rs` 的 `cancelled_commands_still_run`、`cancel_dig`；`mods/incontrol/tests/scenario_incontrol_rules.rs` 的 `deny_with_message`、`only_first_rule`。验证：清单写在本任务下面，每条写明要不要改、谁改。
  清单（2026-12-24 读过这几个测试）：
  - `crates/sim/src/hooks/mod.rs` 的 `break_and_place_cmds_run_after`：挖的那一半断言"挖完换上的金块留下"，新顺序下金块被挖掉、按泥土掉落，要改（主代理，6.3；放的那一半留给 7.3）。
  - `cancel_stops_but_keeps_cmds`：取消时命令执行、不掉东西，新顺序下照样成立，不改。
  - `crates/client/src/scenario_mod_events.rs` 的 `cancelled_commands_still_run`、`cancel_dig`：只看取消时方块还在、命令执行、没有掉落，不改。
  - `mods/incontrol/tests/scenario_incontrol_rules.rs` 的 `deny_with_message`、`only_first_rule`：命令里没有改这一格的，不改。
- [x] 6.2 派子代理写场景测试：`crates/sim/tests/scenario_mod_events.rs` 加「破坏方块事件」新增的 3 个场景（同一格换上的方块也被挖掉、取消时换上的方块留下、命令把这一格拆了就不再掉第二次）；`mods/incontrol/tests/scenario_incontrol_rules.rs` 加「玩家操作类规则只取第一条对上的」的"同一格换上的方块被挖掉"。验证：测试能编译；"同一格换上的方块也被挖掉"和 InControl 的那个因为还没实现而失败。
- [x] 6.3 实现（design.md D7）：`Edits::dig` 的新顺序和 `dig_replaced`。单元测试：换上的方块带方块实体（箱子里有东西）时，箱子里的东西掉出来、按记下的方块掉落；创造模式换上以后被挖空、什么也不掉；这一格事件后已经是空的时不发掉落事件和方块被破坏事件。按 6.1 的清单改单元测试（`break_and_place_cmds_run_after` 挖的那一半按新顺序改，标题写明是按新规格改）。验证：`cargo test -p sim --lib --test scenario_mod_events` 通过，`cargo test -p incontrol --test scenario_incontrol_rules` 通过；提交前 `cargo test -p sim`、`cargo test -p incontrol`、`cargo test -p client` 通过。
- [x] 6.4 提交前自查（同 2.4 的三项；稳定性能必查项：没有处理器时 `dig` 只多不出任何调用；`dig_replaced` 不内联）。验证：查出的问题已改掉。
- [x] 6.5 这一组提交后量一次（design.md D11）：`bench_hooks` 挖方块（none、empty、ten 三种），cgu1 + fat LTO，和第 2 组留下的 exe 比。验证：`bench.md` 里有这一组的数字，在线内；没过线的已经在这一组处理，或者连续 3 次改动都看不出差别后报告了用户。
- [x] 6.6 源码对照：对照 design.md D7 列的源文件。验证：`review.md` 里有这一组的对照意见和处理。

## 7. 放置事件（能力 `mod-events` 的「放置事件」）

- [x] 7.1 先 grep 出断言旧顺序的测试，列进本任务下面：`crates/sim/src/hooks/mod.rs` 的 `break_and_place_cmds_run_after`（放的那一半）；`crates/client/src/scenario_mod_events.rs` 的 `cancel_place`、`place_cancel_keeps_block_reaction`；`mods/incontrol/tests/scenario_incontrol_rules.rs` 的 `place_rule`；`crates/sim/tests/scenario_block_behavior.rs` 的「放置事件看到的状态」（只看 `ev.state`，预计不用改，核对一下）。验证：清单写在本任务下面，每条写明要不要改、谁改。
  清单（2026-12-24 读过这几个测试）：
  - `crates/sim/src/hooks/mod.rs` 的 `break_and_place_cmds_run_after` 放的那一半：没取消、命令把主格换成金块，新做法下主格不动（金块留下），断言照样成立，不改；注释里"放下以后执行"按新做法改写（主代理，7.3）。
  - `crates/client/src/scenario_mod_events.rs` 的 `cancel_place`：取消后那一格还原成空气、手里数量不变，新做法下照样成立，不改。
  - `place_cancel_keeps_block_reaction`：右键箱子打开界面，不经过放置，不改。
  - `mods/incontrol/tests/scenario_incontrol_rules.rs` 的 `place_rule`：拒绝时返回 None、那一格是空气，不改。
  - `crates/sim/tests/scenario_block_behavior.rs` 的 `放置事件看到的状态`：只看 `ev.state`，不改。
- [x] 7.2 派子代理写场景测试：`crates/sim/tests/scenario_mod_events.rs` 加「放置事件」新增的 6 个场景（处理器看到放下的方块、取消时命令换上的被盖掉、没取消时留着命令换上的、取消时方块自己的放下反应没有发生、放行以后才做放下反应、两格方块只触发一次取消时两格都还原）；测试模组的方块 `rmc_test_a:marker` 在测试文件里定义（`on_place` 把上面一格换成金块），照 `crates/sim/tests/scenario_block_behavior.rs` 的写法注册。`mods/incontrol/tests/scenario_incontrol_rules.rs` 加"放置被拒绝时换上的方块被盖掉"。手里物品数量的断言要走 client 的放置流程的，放 `crates/client/src/scenario_mod_events.rs`，在任务回报里写明哪几个场景拆在了两层。验证：测试能编译；新场景因为还没实现而失败。
- [x] 7.3 实现（design.md D8）：`put_placed` 里床、门、双格植物另一半的位置和状态提成一个函数；`Edits::place_as` 的四步。单元测试：没有处理器时 `place_as` 和 `place` 的结果逐格一样；取消时对着这一格的侦测器收到一次形状更新；主格被命令换掉、门的上半还在时，上半按形状更新自己消失。按 7.1 的清单改单元测试。验证：`cargo test -p sim --lib --test scenario_mod_events` 通过，`cargo test -p incontrol --test scenario_incontrol_rules` 通过；提交前 `cargo test -p sim`、`cargo test -p incontrol`、`cargo test -p client`、`cargo test -p mcwwindows` 通过。
- [x] 7.4 提交前自查（同 2.4 的三项）。验证：查出的问题已改掉。
- [x] 7.5 源码对照：对照 design.md D8 列的源文件。验证：`review.md` 里有这一组的对照意见和处理。

## 8. 右键方块事件的 Carry On 例外（能力 `mod-events` 的「右键方块事件」；只补测试，不改实现）

- [x] 8.1 派子代理在 `crates/client/src/scenario_mod_events.rs` 加"Carry On 搬起时不触发"。实现本来就是这样（design.md D10），测试应该直接通过。验证：`cargo test -p client --bins scenario_mod_events` 通过；测试不通过时不改实现去迁就，停下报告用户（说明现有行为和规格写的例外对不上在哪）。
- [x] 8.2 提交前自查：「右键方块事件」的 3 个场景都有测试。验证：`cargo test -p client` 通过。

## 9. 模型分层（能力 `mod-resources` 的「方块状态和模型的写法」）

- [x] 9.1 改之前导出对照数据（design.md D12）：用一次性的测试代码（不提交）把窗户 jar 里每个方块状态用到的模型、每个面的层（实心、镂空、半透明）写到系统临时目录下 `rmc-test-vp-layers-before.tsv`。再 grep 出断言旧行为的测试，列进本任务下面：`crates/assets/tests/scenario_mod_resources.rs` 的 `translucent_model_goes_to_translucent_layer`；`mods/mcwwindows/tests/jar_coverage.rs` 里检查 `render_type` 取值的那一段。验证：导出文件的行数大于 0；清单写在本任务下面。
  导出：一次性测试 `crates/assets/tests/rmc_tmp_layers.rs`（不提交，9.4 用完删），每行是模型、x、y、uvlock、朝向、贴图、四个角、层；改之前 163370 行（2026-12-24）。
  清单（grep `render_type`）：
  - `crates/assets/tests/scenario_mod_resources.rs` 的 `translucent_model_goes_to_translucent_layer`：断言"写了 render_type 就按它分层"，随需求改写，9.2 的子代理改。
  - `mods/mcwwindows/tests/jar_coverage.rs` 181～185 行检查 `render_type` 取值认不认识的那一段和 `RENDER_TYPES`：26.3 不读这个键，删掉，主代理在 9.3 删、提交说明里写明；`MODEL_KEYS` 里的 `"render_type"` 留着（jar 里确实有这个键，只是不读）。
- [x] 9.2 派子代理改 `crates/assets/tests/scenario_mod_resources.rs`："半透明的模型画在半透明层"的测试按新内容改（模型不写 `render_type`，贴图透明度 128），再加 3 个新场景（写了 render_type 也按贴图分层、一个模型里的面各算各的、force_translucent），"变体旋转"不动。测试模组的 jar 用文件里现有的 `write_jar` 现场拼，贴图用代码生成 PNG（16×16，按场景写的透明度）。验证：测试能编译；"写了 render_type 也按贴图分层"因为还没实现而失败。
- [x] 9.3 实现（design.md D9）：删掉读 `render_type` 的代码；`Tex::transparency` 的取整照 `SpriteContents.computeTransparency`。单元测试：uv 不在像素边界上时下界取 floor、上界取 ceil；uv 左右颠倒（u0 大于 u1）时取最小最大；动画贴图只有第二帧有透明像素时也算。`jar_coverage.rs` 里检查 `render_type` 取值的那一段删掉（26.3 不读这个键），提交说明里写明。验证：`cargo test -p assets --lib --test scenario_mod_resources` 通过；提交前 `cargo test -p assets`、`cargo test -p mcwwindows`、`cargo test -p client` 通过。
- [x] 9.4 改之后再导出一次（`rmc-test-vp-layers-after.tsv`），和 9.1 的比，把换了层的面按模型列进 `review.md`（哪个模型、哪个面、从哪层到哪层），测完删掉两个临时文件。验证：`review.md` 里有这张表（没有换层的也写明"没有"）。
- [x] 9.5 提交前自查（同 2.4 的三项）。验证：查出的问题已改掉。
- [ ] 9.6 这一组提交后量一次（design.md D11）：先 `cargo build --release -p client`，看 `client.exe` 的修改时间是刚才；客户端启动、进世界、平均帧时间、1% 低帧，和 main 比，按 1.3 定的判法。验证：`bench.md` 里有这一组的数字，在线内；没过线的已经在这一组处理，或者连续 3 次改动都看不出差别后报告了用户。
  冲刺：只跑了一批产品配置（数字记在 `bench.md` 第 5 节），fat 对照不做，记在 `debt.md`「性能验收」。
- [x] 9.7 源码对照：对照 design.md D9 列的源文件。验证：`review.md` 里有这一组的对照意见和处理。

## 10. 收尾

- [x] 10.1 文档（单独提交）：`docs/待办.md` 删掉第 4 节和第 9 节，Carry On 的两件事（右键方块事件的例外在迁 Carry On 时去掉；Carry On 自己发破坏、放置事件）并成一小节留下，第 10 节留着；`docs/总纲/计划.md`「进度」记一笔。验证：`git show --stat HEAD` 只有这两个文件。
- [x] 10.2 不新写端到端测试：本变更的场景都能在集成层验证，没有要真实 GPU 才看得到的（design.md D12）。端到端用已有的窗户截图检查、窗户试玩视图和跑分。验证：本任务勾上时，`review.md` 的场景对照表里每个场景都有集成层或单元层的测试。
- [x] 10.3 统一审查（冲刺：照 `docs/冲刺.md` 临时例外 2 改成主代理自查一次，记在 `review.md`「收尾自查」，欠的统一审查记在 `debt.md`）：送审前把本变更三份规格的全部场景逐个写上对应的测试文件和测试名，写进 `review.md` 开头。按 `docs/review-and-testing.md`「审查循环」派功能审查和稳定性能审查，改动从提案提交算起（`git diff <提案提交>..HEAD`），按模块拆：sim（派发、挖、放）、client（玩家每刻、死亡和重生、命令执行）、`mods/incontrol`、assets。稳定性能审查重点：没有处理器时 `dig`、`place_as`、`Hooks::fire` 有没有多做事；`settle_death` 会不会掉两次或漏掉；规则 json 里离谱的数量会不会卡住或崩；每刻的 `SetData` 之外有没有新的分配。功能审查重点：每个场景都有测试、测试没被削弱；各组的源码对照意见都处理了；抽查和 design.md 列的源码对不对得上。验证：本轮没有采纳的意见，或者采纳的都不改实现。
- [x] 10.4 用 merge 把最新的 main 合进分支，跑全量测试：推分支，CI 跑 release 编译和 `tools/ci/test.ps1 -Ci`（按刚推的提交的完整哈希找运行，后台 `gh run watch`）；等 CI 的时候本机跑 `pwsh tools/ci/test.ps1 -Local`。看一次各测试程序的 `finished in`，最慢的几个里超预算又没写理由的记进 `review.md`。验证：两半在同一个提交上都通过。
- [x] 10.5 端到端（冲刺：跑分只和 main 对照一次、到 1.5 倍才处理，线的验收记在 `debt.md`）：本机 `cargo build --release --workspace`，有 `Compiling client` 的看 `client.exe` 的修改时间。跑 `tools/模组接口/窗户截图检查.py`；跑 `--ui-test windows-play:place`、`use`、`dig` 三步，看截图和退出码；用 main 的 exe 和本分支的 exe 各截一张 `--ui-test windows`，对着 9.4 的表看换了层的面。跑分：`bench_hooks` 四项和客户端各项，对 main，各按 1.3 定的判法（main 的 exe 用 1.2 留下的；main 有了新提交就重编）。验证：截图检查通过、三步试玩退出码为 0、截图和规格对得上；`bench.md` 里各项都在 `mod-loading`「不装新模组时不变慢」的线内；窗户截图的差别和 9.4 的表对得上，写进收尾报告。
- [x] 10.6 清理：删掉 `rmc-test-vp-*` 的 target 目录和临时文件；`..\rust-mc-wt\main` 留着。验证：系统临时目录下没有 `rmc-test-vp-*`。
- [x] 10.7 收尾说明（冲刺：合回 main 以后发，不等确认）：向用户报告完成的功能、全量测试和端到端的结果（含 `bench.md` 的数字）、审查记录的位置、窗户画面的变化（附截图路径）、design.md「有意不照搬」和 Open Questions 里的几条。验证：报告已发给用户。

## Workflow follow-up

- 用户确认后，在分支上归档本变更（`/openspec-archive-change`），再用 `git merge --no-ff` 合回 main。合并提交写明变更名、包含的功能、全量测试和端到端测试的结果（含跑分数字）、审查记录的位置。
- 合并后推 main，删掉本地和远端的 `change/vanilla-parity` 分支。
