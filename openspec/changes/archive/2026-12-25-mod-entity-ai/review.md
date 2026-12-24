# 自查记录

冲刺例外第 2 条：不派审查子代理，主代理自查一次。只改会崩或卡死、坏存档或丢数据、展示看得出的三类，别的记 `debt.md`。

## 场景对照表

`mod-entity-ai` 46 个场景，`mod-damage-events` 23 个，每个场景一个测试。

### mod-entity-ai

sim 的在 `crates/sim/tests/scenario_mod_entity_ai.rs`（37 个）：

| 需求 | 场景 | 测试 |
|---|---|---|
| Goal 选择器 | 原有生物不受影响 | `builtin_mobs_unchanged` |
| | 优先级高的换下低的 | `higher_priority_replaces_lower` |
| | 低的换不下高的 | `lower_priority_cannot_replace` |
| | 不能打断的不被换下 | `uninterruptable_is_kept` |
| | 标志不同的同时跑 | `different_flags_run_together` |
| | 不能继续就停 | `stops_when_cannot_continue` |
| | 每刻更新的和隔刻更新的 | `every_tick_and_every_other_tick` |
| | 禁用标志 | `disabled_flag_stops_goal` |
| 模组自己写的 Goal | 走到指定的地方 | `custom_goal_walks_to_point` |
| | 交出命令 | `custom_goal_hands_out_command` |
| | 每只各有一份状态 | `each_mob_has_its_own_goal_state` |
| | 不认得的 Goal 写警告 | `unknown_goal_warns` |
| 目标选择 | 盯上附近的生存玩家 | `targets_survival_player` |
| | 不盯创造模式的玩家 | `ignores_creative_player` |
| | 太远看不上 | `ignores_far_player` |
| | 隔着墙看不见 | `wall_blocks_sight` |
| | 被打了还手 | `hurt_by_target` |
| | 忽略的种类不还手 | `hurt_by_ignored_kind` |
| | 叫上同类 | `alerts_others` |
| 近战攻击 | 追上来打玩家 | `chases_and_hits_player` |
| | 两下至少隔 20 刻 | `attack_interval` |
| | 打别的生物 | `hits_other_mob` |
| | 玩家变成创造模式就停手 | `stops_when_player_turns_creative` |
| 躲开和张望 | 躲开 | `avoids_stalker` |
| | 够远就不躲 | `far_enough_does_not_avoid` |
| | 看玩家 | `looks_at_player` |
| | 四处张望 | `looks_around` |
| 实体的字段 | 默认值 | `field_default_before_first_tick` |
| 生物上的附件 | 写了读得到 | `attachment_written_and_read` |
| | 生物不在时丢掉 | `attachment_for_missing_mob_dropped` |
| 属性和修饰符 | 三种算法的先后 | `modifier_operation_order` |
| | 夹进范围 | `value_clamped_to_range` |
| | 同一个 id 换掉 | `same_id_replaces` |
| | 攻击伤害加了打得更疼 | `boosted_attack_hits_harder` |
| | 护甲减伤 | `armor_reduces_damage` |
| | 击退抗性 | `knockback_resistance` |
| | 跟随范围 | `follow_range_modifier` |

client 的在 `crates/client/src/scenario_mod_entity_ai.rs`（5 个）：

| 需求 | 场景 | 测试 |
|---|---|---|
| 实体的字段 | 存档读回 | `字段存档读回` |
| | 旧存档能读 | `旧存档能读` |
| | 渲染状态读得到 | `渲染状态读得到` |
| 生物上的附件 | 随生物存档 | `附件随生物存档` |
| 属性和修饰符 | 永久的存、临时的不存 | `永久的存临时的不存` |

Waddles 的在 `mods/waddles/tests/scenario_waddles_ai.rs`（4 个）：

| 需求 | 场景 | 测试 |
|---|---|---|
| Waddles 企鹅接上 Goal 和字段 | 十条 Goal 都在 | `ten_goals_registered` |
| | 逃跑压过引诱 | `panic_beats_tempt` |
| | 鳍的字段照 jar 是 0 | `flipper_fields_stay_zero` |
| | 渲染状态取自字段 | `render_state_reads_field` |

### mod-damage-events

sim 的在 `crates/sim/tests/scenario_mod_damage_events.rs`（20 个）：

| 需求 | 场景 | 测试 |
|---|---|---|
| 受伤前事件 | 取消玩家的伤害 | `cancel_player_damage` |
| | 改玩家的伤害 | `change_player_damage` |
| | 改在护甲之前 | `change_applies_before_armor` |
| | 取消生物的伤害 | `cancel_mob_damage` |
| | 改生物的伤害 | `change_mob_damage` |
| | 无敌时间能改 | `change_invulnerability_ticks` |
| | 免疫的不触发 | `immune_does_not_fire` |
| | 处理器读得到世界 | `handler_reads_world` |
| | 处理器交出的命令执行 | `handler_command_runs` |
| 扣血前事件 | 看到减过护甲的伤害 | `pre_sees_damage_after_armor` |
| | 改了就按改过的扣 | `pre_changes_final_damage` |
| 受伤后事件对生物也触发 | 打牛一下 | `post_fires_for_cow` |
| | 生物打生物 | `post_fires_for_mob_hit_by_mob` |
| | 摔落 | `post_fires_for_fall` |
| | 无敌时间里挨打不触发 | `post_does_not_fire_while_invulnerable` |
| 死亡能取消 | 玩家不死 | `player_death_cancelled` |
| | 生物不死 | `mob_death_cancelled` |
| | 取消了没给血量的生物 | `mob_death_cancelled_without_health` |
| | 不取消照常死 | `deaths_not_cancelled` |
| | 不死以后还能再死 | `can_die_after_cancelled_death` |

Carry On 的在 `crates/client/src/scenario_carryon_hit.rs`（3 个）：

| 需求 | 场景 | 测试 |
|---|---|---|
| Carry On 受伤时放下 | 开着配置挨打就放下 | `drops_chest_when_hit_if_enabled` |
| | 默认不放下 | `keeps_chest_when_hit_by_default` |
| | 卡在墙里总是放下 | `always_drops_chest_when_in_wall` |

## 通读改动

第 3～5 组的实现已经通读（合 main 之前）：

- **崩溃、卡死**：没有发现。
  - 触发生物事件时先把那只拿出来、原处留空壳，处理器只拿得到只读的生物，改动只能走命令，不会在回调里又改到同一只。
  - 触发玩家事件时总线先拿出来再放回去，处理器里碰不到玩家的 `hurt_in`，不会递归。
  - 处理器给的伤害是 NaN 或无穷时换成最大的有限数，负数当 0；死亡事件给的血量要大于 0 才算活下来，并且不超过上限。
- **存档**：三个新字段空着不写、缺了当空的。
- **展示**：见最后一节的试玩截图。

第 2 组的上下文（`ai/ctx.rs`）和选择器（`ai/selector.rs`）也通读过：

- **崩溃、卡死**：没有发现。一条 Goal 占两个标志、被换下时会停两次，第二次因为已经不在跑，什么都不做。挑落脚点固定试 10 次，不会一直循环。
- **每刻的结果固定**：随机数只用 `Mobs` 那一路；找最近的实体时，一样远的取编号小的，和格子表的顺序无关。

第 2 组其余文件（`ai/goals.rs`、`attributes.rs`、`ext.rs`）看完改了一处：

- **坏存档**：模组给的永久修饰符数值是 NaN 或无穷时，存成 JSON 是 `null`，读档时整份存档解析失败。改成不存这样的，加了单元测试 `non_finite_modifiers_are_not_saved`。

合并 origin/main 时的改动看过：掉落改成读 jar 的表以后，仍排在死亡事件之后，取消了死亡就不掉。

## 全量

- 提交 `f82e3fb`（已合进 `007473a`）：CI 运行 51632948604 `success`；本机 `tools/ci/test.ps1 -Local` 全部通过（02:38）。
- 归档只移动文档，另外改了 `scenario_mod_entity_ai.rs` 文件头里的规格路径，照规矩在归档后的提交上又跑了一次两半，结果写在合并提交的说明里。
- 照 `docs/冲刺.md`「2026-12-25 当天的做法」，收尾不跑端到端和跑分。

## 试玩截图

release 客户端（02:57 编好，提交 `f82e3fb` 的代码），两个视图各跑一次，退出码都是 0，截图看过：

- `ai-play:chase`：`stalker` 68 刻后从 10 格外走到 1.6 格，打掉玩家 3 点血；玩家还手 92 刻后把它打死，截图里正倒着、发红。
- `ai-play:guard`：三剑各掉 1.920 点血（没护甲是 6），离原地 0 格。
- 没有崩溃、没有个人信息。日志里有四条测试模组的刷怪蛋没有物品模型的警告，画面里没有这些物品。
