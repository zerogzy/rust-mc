# commands-experience 自查

## 场景对照表

三个测试模块都叫 `player_experience`（client 的是 `scenario_player_experience`）。

| 需求 | 场景 → 测试 |
|---|---|
| 玩家的经验 | 加点数 `add_points`；减到上一级 `remove_points`；升级的声音 `level_up_sound`、`level_up_sound_edges`、game `重生后升级照样响`；重生 game `重生`、`旁观者重生`；存和读 client `save_and_load`、`old_save_has_no_experience`；正文 `same_as_java_step_by_step`、`add_and_remove_levels` |
| experience 命令 | 加和查 `command_add_and_query_levels`、`command_query_points`、`command_alias_and_units`；设 `command_set`；写错的 `command_malformed`；NBT `nbt`；按等级选 `select_by_level` |
| 经验条 | 生存 client `bar_numbers`、`survival_bar_by_layers`、`survival_bar_direct`；0 级和创造 `level_zero_has_only_background`、`creative_and_spectator_have_none`；和定位栏同一个位置 `shares_the_place_with_the_locator_bar`；要的点数溢出时不画 `no_bar_when_needed_points_overflow` |
| 死亡界面的分数 | 分数 client `death_screen_score`、`death_screen_draws_score` |
| 经验奖励（advancements） | 给经验 `advancement_reward` |
| 经验的准则（commands-scoreboard） | 跟着变 `criteria` |

没有单独测试的写在 `debt.md`。

## 测试找到的，已改

- 重生留着经验时连上次响升级声的刻数也搬了，新身体的刻数从 0 数，很久不响。搬的时候清零。
- 等级极大、要的点数溢出成负数时原版不画条，引擎照画。
- 规格里 `query points` 写成 4，是算错了：加等级不动进度，4/11 × 17 去掉小数是 6。规格和测试一起改了。
- 选择器的 `level=`、谓词的玩家等级原来写死 0 级，换成真的等级。

## 数值抽查（对着 26.3）

- `same_as_java_step_by_step`：从 0 级一点一点加到 40 级，再大幅加减，和测试里照 `Player.java` 另写的一份逐步比较，进度按位相等。

## 变异检查

挑了三处，都是规格里最要紧的规则，改坏以后各有测试失败：

- 减点数退一级时不算剩下的（算法的核心）：`remove_points`、`same_as_java_step_by_step` 等 4 个失败。
- `set points` 正好够升级时放过去（命令唯一的报错）：`command_set` 失败。
- 重生时 `keep_inventory` 开着也不留经验：`重生` 失败。

## 截图

- `commands:show`（debug 客户端，`--preset 上次`）：快捷栏上方有经验条，走到三分之二；上面居中一个绿色带黑边的 `12`；血条、饥饿条照旧。
- release 的走查由那一趟的最上层统一跑，视图和命令写在收尾说明里。
