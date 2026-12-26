# 自查记录：commands-scoreboard

## 场景对照表

sb = `crates/sim/tests/scenario_commands_scoreboard.rs`，sc、sw、sf = 同目录的 `scenario_commands_{core,world,functions}.rs`，gd、gt = `crates/game/tests/scenario_{world_rules_damage,game_tick}.rs`。

| 需求 | 场景 → 测试 |
|---|---|
| 侧边栏 | 次序和隐藏的名字 sb `sidebar_order_and_hidden`、`sidebar_ties_ignore_case`；最多 15 行 `sidebar_at_most_15_lines`；队伍的侧边栏 `sidebar_of_team_color`；没有设 `sidebar_cleared`；摆在哪 `gui::sidebar` 的 `placed_like_vanilla` |
| 数字格式和显示名 | 记分项的格式 sb `objective_number_format`；分数自己的 `score_own_display_and_format`；跟着换显示名 `display_auto_update`、`display_auto_update_with_own_criteria`；旧存档 `old_save_plain_display_name` |
| 自己会变的准则 | 血 sb `criteria_health`、`criteria_food_air_armor`；击杀和死亡 `criteria_kills_and_deaths`、`criteria_teamkill`、`criteria_killed_by_team` |
| 队伍 | 建、加入、列 sb `team_add_join_list`、`team_join_many`、`team_remove_and_empty`；换队和离开 `team_switch_and_leave`；选项 `team_options`、`team_every_option`；权限 `team_needs_permission`；前后缀 `team_prefix_and_suffix`、`team_name_on_sidebar`；选择器 `team_selector`；碰撞 `team_collision_never`、`team_collision_rules`、`team_collision_with_player`、`team_collision_after_load`；同队不打 `teammates_are_not_targets`、`joining_ends_the_fight`；存档 `team_save_and_load`；死了离队 `dead_mob_leaves_team`；`Team` 键 `summon_with_team` |
| 队伍消息 | 发 sb `team_message`、`team_message_from_mob` |
| 触发器 | 用一次 sb `trigger_once`、`trigger_feedback_and_save`；准则不对 `trigger_wrong_criteria` |
| 选择器（commands-core） | 队伍条件 sc `selector_team_without_teams` |
| 改世界的命令（commands-core） | 停住和快慢 sw `time_pause_and_rate`、`time_pause_and_rate_saved`，gd `钟停住时时间不走`、`钟走得慢一半`、`钟停住时睡觉照样到早上`；末地的钟 sw `time_of_the_end`；随机序列和原版一样 sw `random_sequences_match_vanilla`、`random_sequence_defaults_match_vanilla`、`random_sequences_are_independent`、`random_sequences_from_old_save` |
| schedule（commands-functions） | 在一刻里的位置 sf `schedule_place_in_tick`、`schedule_waits_while_frozen`，gt `排期在时间推进之后方块之前` |

没有失败分支的子命令：`team list` 不带队名、`team leave`（只会因为选择器选不到而失败）、`prefix` 和 `suffix`（只会因为没有这个队而失败）。

## 场景测试找到的，已改

- `displayautoupdate` 开着时，`health` 这类准则改分数绕过了换显示名那一步。原版两条路都走 `ScoreAccess.set`，改成共用 `write_score`。

## 数值抽查（对着 26.3）

- 随机序列：从官方 jar 导出 180 组（5 个种子、3 个序列名、4 种盐和开关、3 种范围），每组 20 个数全部对上，抽到一半存档再读也对。
- 侧边栏：底边 `h/2 + 行数*9/3`，左边 `w - 最宽 - 3`，底色不透明度 0.3、标题 0.4，`Hud.displayScoreboardSidebar`。
- 时间标记和时间线的周期：`data/minecraft/timeline/*.json`。

## 截图

`commands:show`：右侧一块侧边栏，标题"记分板 侧边栏"金色和青色两段；三行依次是绿色的"羊毛"配黄色的 9、红色的"[红] Player"配红色的 4、"门票"配灰色的"售完"；分数 99 的 `#hidden` 没有出现。聊天栏最后一行是 `-> [红队] <[红] Player> 只有红队看得到`。

第一次拍没有最后那行：排期函数的执行者是服务器，没有实体，`teammsg` 照原版失败。改的是测试数据包，不是实现。

## 合 main 时动过的

`multi-player-sim` 也拆了 `Level::tick`：合成 `tick` → `tick_all(中心们)` → `begin_tick` 加 `tick_world(中心们)`。生物推玩家、打玩家时的队伍判断改成按那个玩家的编号查。引擎的队伍表现在只有本机玩家和生物。

没做的和与原版不同的在 `debt.md`。
