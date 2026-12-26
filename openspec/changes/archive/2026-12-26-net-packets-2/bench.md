# 性能数字

2026-12-26 17:09 量，release。没有独占机器（另一个编译位子可能有人在用），所以只看量级，不和 `net-packets` 的数字比快慢。

重跑：`cargo run --release -p protocol --bin protocol_bench -- packets`。每种包取 `game::samples` 的第一个例子。下面是这次加的包。

| 方向 | 包 | 字节 | 编码 ns | 解码 ns |
|---|---|---|---|---|
| clientbound | set_objective | 18 | 237 | 267 |
| clientbound | set_display_objective | 9 | 181 | 189 |
| clientbound | set_score | 40 | 413 | 445 |
| clientbound | reset_score | 14 | 214 | 218 |
| clientbound | set_player_team | 39 | 360 | 546 |
| clientbound | boss_event | 57 | 242 | 159 |
| clientbound | initialize_border | 49 | 197 | 81 |
| clientbound | set_border_center | 17 | 161 | 50 |
| clientbound | set_border_lerp_size | 19 | 148 | 54 |
| clientbound | set_border_size | 9 | 94 | 42 |
| clientbound | set_border_warning_delay | 2 | 55 | 46 |
| clientbound | set_border_warning_distance | 6 | 60 | 53 |
| clientbound | tab_list | 11 | 110 | 96 |
| clientbound | waypoint | 53 | 286 | 241 |
| clientbound | commands | 110 | 494 | 1199 |
| clientbound | command_suggestions | 34 | 326 | 454 |
| clientbound | custom_chat_completions | 10 | 161 | 191 |
| clientbound | change_difficulty | 3 | 54 | 48 |
| clientbound | game_rule_values | 63 | 234 | 347 |
| clientbound | ticking_state | 6 | 54 | 43 |
| clientbound | ticking_step | 6 | 60 | 47 |
| clientbound | transfer | 23 | 140 | 91 |
| clientbound | show_dialog | 25 | 134 | 160 |
| clientbound | clear_dialog | 1 | 48 | 41 |
| clientbound | disguised_chat | 22 | 174 | 185 |
| clientbound | player_chat | 128 | 305 | 358 |
| serverbound | command_suggestion | 10 | 97 | 73 |
| serverbound | change_difficulty | 2 | 49 | 46 |
| serverbound | lock_difficulty | 2 | 56 | 41 |
| serverbound | set_game_rule | 33 | 179 | 210 |
| serverbound | change_game_mode | 2 | 54 | 41 |
| serverbound | custom_click_action | 22 | 161 | 169 |
| clientbound | update_tags | 56 | 170 | 398 |
| clientbound | update_recipes | 36 | 316 | 442 |
| clientbound | recipe_book_add | 24 | 318 | 361 |
| clientbound | recipe_book_remove | 8 | 87 | 127 |
| clientbound | recipe_book_settings | 9 | 80 | 51 |
| clientbound | place_ghost_recipe | 4 | 46 | 69 |
| clientbound | update_advancements | 428 | 1225 | 2131 |
| clientbound | select_advancements_tab | 23 | 112 | 136 |
| clientbound | award_stats | 9 | 140 | 113 |
| serverbound | recipe_book_change_settings | 4 | 44 | 49 |
| serverbound | recipe_book_seen_recipe | 2 | 45 | 39 |
| serverbound | seen_advancements | 23 | 84 | 109 |
| clientbound | animate | 7 | 49 | 48 |
| clientbound | swing_animation | 6 | 47 | 55 |
| clientbound | update_attributes | 110 | 297 | 386 |
| clientbound | projectile_power | 10 | 83 | 46 |
| clientbound | set_camera | 2 | 45 | 51 |
| clientbound | sound_entity | 21 | 120 | 106 |
| clientbound | set_experience | 11 | 79 | 49 |
| clientbound | cooldown | 24 | 113 | 104 |
| clientbound | player_look_at | 29 | 211 | 129 |
| clientbound | player_rotation | 11 | 89 | 49 |
| clientbound | move_vehicle | 33 | 182 | 52 |
| clientbound | mount_screen_open | 5 | 55 | 43 |
| clientbound | player_combat_end | 3 | 45 | 45 |
| clientbound | player_combat_enter | 1 | 51 | 38 |
| clientbound | block_destruction | 11 | 81 | 43 |
| clientbound | chunks_biomes | 24 | 200 | 241 |
| clientbound | light_update | 2081 | 462 | 457 |
| clientbound | stop_sound | 25 | 168 | 196 |
| clientbound | debug_sample | 35 | 233 | 162 |
| clientbound | server_data | 24 | 185 | 141 |
| clientbound | post_effects | 37 | 182 | 262 |
| serverbound | container_slot_state_changed | 4 | 54 | 44 |
| serverbound | spectator_action | 7 | 103 | 99 |
| serverbound | teleport_to_entity | 17 | 100 | 39 |
