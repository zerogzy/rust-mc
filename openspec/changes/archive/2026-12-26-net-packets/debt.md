# 欠的

- **移动包不压缩**：`move_entity_*` 的差值是三个 `f64`、角度是 `f32`，一个 27 字节，原版约 9 字节。等联机乙的 `interest-management` 量出流量再决定压不压。
- **`move_entity_*` 没有分步差值**：26.3 的 `VecDelta` 有 `Stepped`（一刻里走几步），这里只有一个差值；`entity_position_sync` 的 `PositionPath.Stepped` 做了。服务端要发分步移动时这三个包要加字段。
- **物品组件、方块实体数据、实体同步数据项的值、粒子参数都是不定形的字节**：怎么编由 `game` 定，协议层不检查内容。两端对不上只能在用的那一侧发现。
- **`container_click` 不做 `HashedStack`**：直接带物品堆，包比原版大；服务端直接比物品堆。
- **聊天不带签名**：`chat` 只有内容和时间；`player_info_update` 的 `INITIALIZE_CHAT` 只能是"没有"。`player_chat`、`disguised_chat` 在下一个变更。
- **`GameProfile` 没有皮肤属性**：`player_info_update` 的 `ADD_PLAYER` 只有名字。
- **`Component` 只有原文和翻译键**，没有样式；标题、系统消息的颜色发不过去。
- **上限里自己取的数**：一个包的实体编号 65536、同步数据 256 项、容器 4096 格、玩家列表 4096 项、世界时钟 64 个、爆炸的方块粒子 64 种、地图装饰 256 个、一个区块的方块实体 16×16×4064。原版这些没有上限。
- **标志字节多余的位报错**（原版忽略）、**枚举越界报错**（原版有的取 0）：比原版严，线上格式是自己的，不影响互通。
- **问包表"这个包大约多少字节"没有公开接口**：`ProtocolInfo::size_hint` 是 `pub(crate)`，场景测试问的是 `GamePacket::size_hint`（登记时传进包表的就是它）。
- **地图补丁多查了范围**（宽高至少 1、不超出 128、颜色个数等于宽乘高），原版不查。

## 没做的包

下一个变更 `net-packets-2` 做（清单里"有""部分"、不是第一步必须的）：

- 下行：`animate`、`block_destruction`、`chunks_biomes`、`command_suggestions`、`commands`、`debug_sample`、`disguised_chat`、`light_update`、`move_vehicle`、`place_ghost_recipe`、`player_chat`、`player_rotation`、`recipe_book_settings`、`reset_score`、`set_default_spawn_position`、`set_display_objective`、`set_objective`、`set_score`、`set_simulation_distance`、`sound_entity`、`swing_animation`、`ticking_state`、`update_attributes`、`update_recipes`、`projectile_power`、`keep_alive`、`post_effects`、`update_tags`、`pong_response`
- 上行：`change_game_mode`、`command_suggestion`、`container_slot_state_changed`、`player_loaded`、`punch`、`recipe_book_change_settings`、`keep_alive`、`ping_request`

其中框架已经有的（`keep_alive`）不用再做；`swing_animation` 26.3 里没有这个名字，对着源码再看。

引擎没有对应功能、不做的（清单里"没有"）：

- 下行：`award_stats`、`block_changed_ack`、`boss_event`、`bundle`、`bundle_delimiter`、`change_difficulty`、`chunk_batch_finished`、`chunk_batch_start`、`cooldown`、`custom_chat_completions`、`debug_block_value`、`debug_chunk_value`、`debug_entity_value`、`debug_event`、`delete_chat`、`add_transient_block`、`game_rule_values`、`game_test_highlight_pos`、`mount_screen_open`、`initialize_border`、`low_disk_space_warning`、`merchant_offers`、`move_minecart_along_track`、`open_book`、`player_combat_end`、`player_combat_enter`、`player_info_remove`、`player_info_update`、`player_look_at`、`recipe_book_add`、`recipe_book_remove`、`select_advancements_tab`、`server_data`、`set_border_center`、`set_border_lerp_size`、`set_border_size`、`set_border_warning_delay`、`set_border_warning_distance`、`set_camera`、`set_experience`、`set_player_team`、`start_configuration`、`stop_sound`、`tab_list`、`tag_query`、`test_instance_block_status`、`ticking_step`、`update_advancements`、`waypoint`、`ping`、`resource_pack_pop`、`resource_pack_push`、`store_cookie`、`transfer`、`custom_report_details`、`server_links`、`clear_dialog`、`show_dialog`、`cookie_request`
- 上行：`block_entity_tag_query`、`bundle_item_selected`、`change_difficulty`、`chat_ack`、`chat_command_signed`、`chat_session_update`、`chunk_batch_received`、`client_tick_end`、`configuration_acknowledged`、`debug_subscription_request`、`edit_book`、`entity_tag_query`、`jigsaw_generate`、`lock_difficulty`、`paddle_boat`、`recipe_book_seen_recipe`、`seen_advancements`、`select_trade`、`set_beacon`、`set_command_block`、`set_command_minecart`、`set_game_rule`、`set_jigsaw_block`、`set_structure_block`、`set_test_block`、`spectator_action`、`teleport_to_entity`、`test_instance_block_action`、`pong`、`resource_pack`、`custom_click_action`、`cookie_response`

其中 `block_changed_ack`、`player_info_update`、`player_info_remove` 这次做了（联机的假设要挖放带序号、互相看得见名字）。
