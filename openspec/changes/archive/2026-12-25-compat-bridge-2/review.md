# 审查记录：compat-bridge-2

照 `docs/冲刺.md`「2026-12-25 当天的做法」，没有派审查子代理，主代理自查一次。场景测试由子代理照规格写，没看实现。

## 场景对照表（任务 8.1）

文件简写：ev = `crates/jvmbridge/tests/scenario_compat_bridge_events.rs`，it = `scenario_compat_bridge_items.rs`（这两个 CI 和本机都跑），food = `jar_compat_bridge_foods.rs`（只在本机跑，要 Spooky Foods 的 jar）。

### compat-bridge-events

| 需求 | 场景 | 测试 |
|---|---|---|
| 登记监听的写法 | 三种写法都收到 | ev `every_way_of_listening_is_called` |
| | 按优先级调 | ev `listeners_run_by_priority` |
| | 登记错了报错 | ev `registering_an_object_without_handlers_throws` |
| 事件对到引擎 | 取消破坏 | ev `cancelled_break_keeps_the_block` |
| | 取消放置 | ev `cancelled_place_leaves_air` |
| | 点击方块和物品 | ev `clicks_carry_position_face_hand_and_item` |
| | 点生物和打生物 | ev `interacting_with_and_attacking_a_pig` |
| | 改挖掘速度 | ev `break_speed_is_doubled` |
| | 改方块掉落 | ev `block_drops_gain_a_diamond` |
| | 捡起和丢出 | ev `pickup_and_toss` |
| | 受伤、死亡、重生 | ev `damage_death_and_clone` |
| | 生物受伤 | ev `hurt_pig_fires_damage` |
| | 世界打开、保存、关闭 | ev `level_load_save_unload` |
| | 事件里读写世界 | ev `listener_writes_and_reads_the_world` |
| 引擎没有的事件 | 没有对应的事件 | ev `unknown_event_warns_once_and_the_rest_works` |
| | 没人监听的不进 JVM | ev `unlistened_event_stays_out_of_the_jvm` |
| 监听出错 | 监听抛异常 | ev `throwing_listener_is_logged_once` |
| 启动阶段的事件 | 顺序和次数 | ev `startup_events_in_order` |
| 每刻和延后执行 | 每刻一次 | ev `ticks_fire_once_each` |
| | 延后执行 | ev `queued_work_runs_after_ten_ticks` |
| | 重生以后不作用 | ev `queued_work_does_not_touch_the_respawned_player` |
| 配置 | 生成默认文件 | ev `default_config_file` |
| | 读到文件里的值 | ev `config_values_come_from_the_file` |
| | 改正不合格的值 | ev `bad_config_values_are_corrected` |
| | 加载以前读 | ev `reading_config_too_early_throws` |

### compat-bridge-items

| 需求 | 场景 | 测试 |
|---|---|---|
| 食物属性 | 食物的数值 | it `snack_values` |
| | 默认的吃法 | it `default_consumable` |
| | 喝的 | it `drink_without_food` |
| | 吃完的效果 | it `consume_effects_apply` |
| 物品的方法回调到 Java | 吃完调 super 再做事 | it `finish_calls_super_then_glows` |
| | 吃完换掉返回的物品 | it `finish_replaces_stack` |
| | 对空使用 | it `use_transforms_held_item` |
| | use 里调 super | it `use_super_starts_eating` |
| | 右键方块 | it `use_on_stone` |
| | 右键生物 | it `interact_with_cow` |
| | 提示文字 | it `hover_text_lines` |
| | 没重写的不进 JVM | it `plain_food_stays_out_of_jvm` |
| 物品的方法出错 | 调过 super 以后抛异常 | it `throw_after_super_settles_once` |
| | 没调 super 就抛异常 | it `throw_before_super_still_settles` |
| Java 交出的命令 | 对玩家的命令 | it `player_commands_in_order` |
| | 点燃会清掉冻结 | it `ignite_clears_freeze` |
| | 对世界的命令 | it `world_commands` |
| | 引擎没有的效果 | it `unknown_effect_warns` |
| Spooky Foods 原 jar 和移植版一致 | 注册的内容一致 | food `foods_registry_matches_port` |
| | 吃完的效果一致 | food `foods_eaten_match_port` |
| | 岩浆曲奇延后加效果 | food `magma_cookie_fire_resistance_delayed` |
| | 不缺类和成员 | food `spooky_foods_jar_links` |
| | 试玩 | 测试视图 `bridge-play:eat`（6.1） |

开头的 46 个测试第一次跑就全过，没有为了通过改过断言。合并 `mod-entity-ai` 以后生物也发受伤事件：加了「生物受伤」一个场景，`interacting_with_and_attacking_a_pig` 的期望里多了空手打中那一下的受伤事件。写测试时发现、改了的：

- 测试模组里"引擎没有的效果"原来用霉运，引擎其实有，改成漂浮。
- 引擎的左键事件没有面，规格补了一句 `LeftClickBlock.getFace()` 是 `null`。

## 通读改动

看了吃完、用物品、事件三种回调里的借用（指针只在那次回调期间有效）、出错以后的结算（默认结算只做一次）、掉落表带回来的编号、配置的编号和校验函数，没有找到会崩、会坏存档的地方。走桥的物品和方块照旧按名字存。

测试没有覆盖的：点生物、打生物、挖掘速度、捡起、丢出、世界打开、保存、关闭在 `sim` 里没有公开入口，测试直接触发引擎事件；客户端调这些事件的地方由各自变更的测试管。
