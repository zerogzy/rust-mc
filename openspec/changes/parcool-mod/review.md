# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| player-extension / 扩展玩家的移动 | 没有扩展 | `client/src/scenario_player_extension.rs` `vanilla_speed_and_sprint_key` |
| | 取消跳跃 | 同上 `cancelled_jump` |
| | 登记两次 | 同上 `registered_twice` |
| player-extension / 模型的动作 | 换掉原版的姿势 | 同上 `replaced_pose` |
| player-extension / 按键照原版 | Ctrl 疾跑 | 同上 `vanilla_speed_and_sprint_key` |
| parcool / 跑酷动作 | 往左躲闪 | `mods/parcool/src/action.rs` `dodge_left_pushes_sideways_and_costs_stamina` |
| | 疾跑更快 | 同上 `fast_run_is_faster_than_sprint` |
| parcool / 体力 | 恢复 | 同上 `stamina_recovers_on_ground` |
| parcool / 土狼时间 | 浅水里走跳 | `mods/parcool/tests/scenario_parcool.rs` `shallow_water_walk_as_before`、`sim/tests/fluid_baseline.rs` |

另加：`mods/parcool/tests/scenario_parcool.rs` 查默认键位和体力条什么时候画。

## 搬走的断言

`sim/src/player/parkour.rs` 的三个测试原样搬进模组，只把"按着躲闪、疾跑键"从 `Keys` 的字段改成按模组的按键，数值没动。

## 测试抓到的

`crates/sim/tests/fluid_baseline.rs`「浅水」最后 8 刻变了：旧基准是带着 ParCool 的土狼时间算的（离地 3 刻内还能踩地跳）。底层的基准换成没有它的结果，流体那几段和别的三段走法一行没变；旧轨迹搬进 `mods/parcool/tests/scenario_parcool.rs` 的 `shallow_water_walk_as_before`，装上模组要逐刻相同。
