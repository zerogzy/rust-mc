# net-protocol 规格增量

## ADDED Requirements

### Requirement: 其余的游戏包

包表 SHALL 还有记分板、队伍、boss 条、世界边界、路径点、命令树和补全、难度、游戏规则、刻速、转服、对话框、配方书、进度、统计和其余实体、声音、光照的包，名字照原版 26.3。原版里"编号决定有哪些字段"的包，字段和编号对不上的字节 SHALL 报错。

#### Scenario: 这些包都在

- **WHEN** 列出游戏阶段两个方向的包表
- **THEN** 下行有 `animate`、`award_stats`、`block_destruction`、`boss_event`、`change_difficulty`、`chunks_biomes`、`command_suggestions`、`commands`、`cooldown`、`custom_chat_completions`、`debug_sample`、`disguised_chat`、`initialize_border`、`light_update`、`mount_screen_open`、`move_vehicle`、`place_ghost_recipe`、`game_rule_values`、`player_chat`、`player_combat_end`、`player_combat_enter`、`player_look_at`、`player_rotation`、`recipe_book_add`、`recipe_book_remove`、`recipe_book_settings`、`select_advancements_tab`、`server_data`、`set_border_center`、`set_border_lerp_size`、`set_border_size`、`set_border_warning_delay`、`set_border_warning_distance`、`set_camera`、`set_display_objective`、`set_experience`、`set_objective`、`set_player_team`、`set_score`、`reset_score`、`sound_entity`、`stop_sound`、`swing_animation`、`tab_list`、`ticking_state`、`ticking_step`、`update_advancements`、`update_attributes`、`update_recipes`、`update_tags`、`projectile_power`、`waypoint`、`transfer`、`show_dialog`、`clear_dialog`、`post_effects`
- **AND** 上行有 `change_difficulty`、`change_game_mode`、`command_suggestion`、`container_slot_state_changed`、`lock_difficulty`、`recipe_book_change_settings`、`recipe_book_seen_recipe`、`seen_advancements`、`set_game_rule`、`spectator_action`、`teleport_to_entity`、`custom_click_action`

#### Scenario: 编号越界

- **WHEN** 解 `boss_event`、`set_objective`、`set_player_team`、`waypoint`，其中的操作编号比最大的大 1
- **THEN** 都报错

#### Scenario: 命令树往返

- **WHEN** 编码一棵命令树再解码：根下有 `tp`（重定向到 `teleport`）和 `teleport`，`teleport` 下有一个能执行、带补全来源的参数
- **THEN** 解出来的树和原来相等

#### Scenario: 命令树的下标越界

- **WHEN** 解一棵命令树，根、子节点或重定向的下标等于节点的个数
- **THEN** 三种都报错

#### Scenario: 命令树成环

- **WHEN** 解一棵命令树，两个节点互为子节点，或者两个节点互相重定向
- **THEN** 两种都报错

#### Scenario: 命令树重定向回祖先

- **WHEN** 解一棵命令树，根下有 `execute`，`execute` 下有 `run`，`run` 重定向回根
- **THEN** 解得出来

#### Scenario: 命令树的根不是根节点

- **WHEN** 解一棵命令树，根的下标指着一个字面量节点
- **THEN** 报错

#### Scenario: 大命令树查得快

- **WHEN** 解一棵有 65536 个节点的命令树，每个节点是下一个节点的父亲
- **THEN** 解得出来，用时不到 1 秒

#### Scenario: 命令补全的长度

- **WHEN** 编码一个 `command_suggestion`，命令有 32500 个字符或者 32501 个字符
- **THEN** 前一个编得出来，后一个报错

#### Scenario: 大包给出大小

- **WHEN** 造一个带 100 KiB 数据的 `chunks_biomes` 和一个带 100 KiB 光照的 `light_update`，问它们大约多少字节
- **THEN** 给出的数都不小于 100 KiB

#### Scenario: 和实体有先后的走实体通道

- **WHEN** 看下行 `animate`、`swing_animation`、`update_attributes`、`projectile_power`、`set_camera`、`sound_entity` 的登记
- **THEN** 都在 `Entity` 通道
