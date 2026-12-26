## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate commands-scoreboard --strict` 通过，提交。

## 2. 队伍、触发器、带颜色的文字（sim）

- [x] 2.1 `Line`；`team.rs`、`cmd/team.rs`、`cmd/teammsg.rs`、`cmd/trigger.rs`；名字带前后缀；选择器 `team=`；存档。
- [x] 2.2 生物的碰撞和找目标看队伍。
- [x] 2.3 场景测试（子代理）：`crates/sim/tests/scenario_commands_scoreboard.rs` 里「队伍」「队伍消息」「触发器」。验证：`cargo test -p sim --test scenario_commands_scoreboard`。

## 3. 记分板（sim、client）

- [x] 3.1 数字格式、分数的显示名、自己会变的准则、只读准则。
- [x] 3.2 `Sidebar` 和 `client/src/gui/sidebar.rs`；视图 `commands:show` 加一个侧边栏，看截图。
- [x] 3.3 场景测试（子代理）：「侧边栏」「数字格式和显示名」「自己会变的准则」。验证：同上，加 `cargo test -p client --bin client -- scenario_vanilla_commands`。

## 4. 时间、随机序列、排期（sim、levelgen、client）

- [x] 4.1 `clock.rs`、`time` 的子命令。
- [x] 4.2 `levelgen` 的随机序列、`random`；`tools/命令导出/RandomDump.java` 和导出的数。
- [x] 4.3 排期函数的位置（联机甲的 `game-tick` 合回以后）。
- [x] 4.4 场景测试（子代理）：「改世界的命令」新增的三个场景、「schedule」新增的一个。验证：`cargo test -p sim --test scenario_commands_world --test scenario_commands_functions`。

## 5. 收尾

- [x] 5.1 自查一次，写 `review.md`、`debt.md`。
- [x] 5.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [x] 5.3 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。
