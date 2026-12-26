# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| time-service / 模组决定时间走多快 | 按时刻定快慢、登记两次 | `game/tests/scenario_time_service.rs` 两条 |
| better-days / 睡觉时时间飞快地过 | 睡到早上 | `betterdays/tests/scenario_better_days.rs` `sleeps_through_the_night` |
| | 睡觉的比例凑不够 | 同上 `not_enough_sleepers` |
| better-days / 白天夜晚各自的快慢 | 夜里慢一半 | 同上 `slower_nights` |
| game-authority / 世界时间按刻推进 | 昼夜速度和倍速、睡到早上 | `client/src/scenario_game_authority.rs`（改成时间服务定快慢、睡够 100 刻才到早上） |
| | 其余五个场景 | 测试没变 |

另加：`sleep_feature_off`（配置里关掉睡觉加速就是原版的睡觉）。

## 改了的断言

底层以前断言的是这个模组的行为，照用户的方向改成原版的：

- `client/src/camera.rs` 的睡觉测试：82 刻飞快过夜改成睡够 100 刻时间直接到早上，没有“Tempus fugit!”。82 刻那半和提示搬到 `sleeps_through_the_night`。
- `game/tests/scenario_world_rules_damage.rs`：睡觉比例的分界，以前看倍率，改成真的睡 100 刻看到没到早上；`time rate 0.5` 和昼夜快慢相乘，以前用设置，改成测试模组的时间服务。
