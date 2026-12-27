# 自查记录

照 `docs/冲刺.md`「临时例外」第 2 条，主代理自查一次，没派审查子代理；场景测试由子代理照规格和原版源码写。

## 场景对照

| 需求 | 测试 |
|---|---|
| 血条命令、秒表命令、画血条里给谁看的部分、两者随存档 | `crates/game/tests/scenario/commands_bossbar.rs`（28 条） |
| 路标命令、定位栏 | `crates/game/tests/scenario/commands_waypoint.rs`（27 条） |
| 对话框命令 | `crates/game/tests/scenario/commands_dialog.rs`（35 条） |
| 对话框界面 | `crates/client/src/scenario_dialog.rs`（52 条） |
| 后处理效果命令 | `crates/game/tests/scenario/commands_posteffect.rs`（11 条） |
| 后处理链 | `crates/gfx/src/post/chain.rs` 的单元测试（3 条） |

`cargo test -p sim -p game -p client` 在 `18ad1041` 上全过（client 886 条，game 场景 327 条，sim 场景 749 条）；gfx 在改参数名之前跑过，之后没动它。

## 画面

视图把命令逐字打进聊天栏，用 debug 客户端跑，退出码都是 0，截图看过：

- `commands:display`：两条血条，定位栏上红绿两个点。
- `commands:dialog`：对话框和各种控件，背景是模糊的。
- `commands:posteffect`（反色）、`-creeper`、`-spider`：准星和界面不受影响。
- 反色和苦力怕另外开着光影包 Derivative 各拍了一次，效果叠在光影包的画面上。

## 写测试时找出来、已改的

1. 正文里有能点的字时，回车会触发第一个。
2. 点过或用 Tab 选中的滑条，马上就能用左右键调。
3. 指着多行输入框滚滚轮，滚的是整页。
4. 单行输入框的长度按 UTF-16 算。
5. 输入框要去掉 `§`。

## 对源码

`BossBarCommands`、`StopwatchCommand`、`WaypointCommand`、`PostEffectCommand`、`DialogCommand`、`BossHealthOverlay`、`LocatorBar`、`WaypointTransmitter` 和原版自带的四个后处理 json 逐条对过。找出一处不同：`/waypoint modify … color hex` 的参数名原版也叫 `color`，已改，补了 `both_color_arguments_have_the_vanilla_name`。

## 拍图时找出来的旧错

选了光影包、手里拿着不是方块的物品时客户端会崩：`pack_scene` 拿物品编号去查方块状态（`d4f5b190` 引入）。在 `fix/shaderpack-held-item` 上单独修，补了测试「手里东西的亮度」。

## 变异检查

只挑最要紧的 3 处（`docs/冲刺.md` 续期第 12 条），加临时的环境变量开关，查完已还原。都不开时全过，三处都抓到：

| 改坏的地方 | 为什么挑它 | 失败的测试 |
|---|---|---|
| 要权限的命令不问就执行 | 对话框可以来自数据包，漏掉就会替玩家执行管理命令 | `elevated_command_asks_first` 等 3 条 |
| 秒表走过的时间不存 | 会丢存档数据 | `stopwatch_survives_save` |
| 正好在发送范围边上也算看得见 | 决定定位栏上有没有那个点 | `out_of_range_is_hidden` |
