# 性能数字

2026-12-26 03:30 量，i5-14600KF、Windows 11，release，持有 `e2e.lock`，跑前跑后 `rustc` 都是 0 个。只量一次，不设线。

重跑：`cargo run --release -p protocol --bin protocol_bench -- packets`。每种包取 `game::samples` 的第一个例子，每格 20 毫秒，编码是编成一个新的 `Vec`。

89 种包：平均 190 字节，编码平均 123 ns、解码平均 106 ns。最慢最大的都是 `level_chunk_with_light`（例子 9.5 KB：编码 1116 ns、解码 1147 ns）。和 `net-protocol` 当时拿假包量的同一量级（方块改动 157/75 ns、实体移动 175/94 ns）。

| 方向 | 包 | 字节 | 编码 ns | 解码 ns |
|---|---|---|---|---|
| clientbound | login | 120 | 308 | 412 |
| clientbound | respawn | 58 | 219 | 239 |
| clientbound | set_default_spawn_position | 37 | 130 | 91 |
| clientbound | set_simulation_distance | 2 | 43 | 39 |
| serverbound | client_command | 2 | 44 | 39 |
| serverbound | player_loaded | 1 | 44 | 36 |
| clientbound | level_chunk_with_light | 9531 | 1116 | 1147 |
| clientbound | forget_level_chunk | 9 | 76 | 37 |
| clientbound | set_chunk_cache_center | 7 | 44 | 43 |
| clientbound | set_chunk_cache_radius | 2 | 44 | 38 |
| clientbound | block_update | 11 | 78 | 40 |
| clientbound | section_blocks_update | 24 | 121 | 117 |
| clientbound | block_entity_data | 15 | 78 | 77 |
| clientbound | block_event | 13 | 78 | 43 |
| clientbound | block_changed_ack | 2 | 44 | 38 |
| clientbound | open_sign_editor | 10 | 77 | 43 |
| serverbound | sign_update | 411 | 190 | 163 |
| clientbound | add_entity | 89 | 188 | 60 |
| clientbound | remove_entities | 18 | 143 | 122 |
| clientbound | move_entity_pos | 27 | 111 | 44 |
| clientbound | move_entity_pos_rot | 36 | 144 | 51 |
| clientbound | move_entity_rot | 11 | 81 | 45 |
| clientbound | teleport_entity | 63 | 144 | 58 |
| clientbound | entity_position_sync | 36 | 144 | 60 |
| clientbound | set_entity_data | 23 | 152 | 185 |
| clientbound | set_entity_motion | 26 | 112 | 42 |
| clientbound | set_equipment | 18 | 148 | 165 |
| clientbound | rotate_head | 6 | 43 | 40 |
| clientbound | entity_event | 7 | 46 | 42 |
| clientbound | hurt_animation | 6 | 44 | 41 |
| clientbound | damage_event | 12 | 185 | 167 |
| clientbound | set_entity_link | 3 | 43 | 41 |
| clientbound | set_passengers | 10 | 109 | 117 |
| clientbound | take_item_entity | 4 | 45 | 43 |
| clientbound | update_mob_effect | 11 | 81 | 52 |
| clientbound | remove_mob_effect | 3 | 43 | 41 |
| clientbound | player_position | 66 | 176 | 60 |
| clientbound | set_health | 10 | 79 | 44 |
| clientbound | player_abilities | 10 | 78 | 43 |
| clientbound | set_held_slot | 2 | 43 | 39 |
| clientbound | player_combat_kill | 31 | 81 | 81 |
| serverbound | accept_teleportation | 34 | 143 | 47 |
| serverbound | move_player_pos | 26 | 111 | 45 |
| serverbound | move_player_pos_rot | 34 | 142 | 48 |
| serverbound | move_player_rot | 10 | 77 | 44 |
| serverbound | move_player_status_only | 2 | 43 | 38 |
| serverbound | move_vehicle | 34 | 143 | 56 |
| serverbound | player_input | 2 | 44 | 46 |
| serverbound | attack | 6 | 49 | 41 |
| serverbound | interact | 28 | 116 | 53 |
| serverbound | punch | 1 | 43 | 39 |
| serverbound | pick_item_from_block | 10 | 76 | 39 |
| serverbound | pick_item_from_entity | 3 | 44 | 39 |
| serverbound | player_abilities | 2 | 44 | 38 |
| serverbound | player_action | 12 | 78 | 46 |
| serverbound | player_command | 4 | 43 | 48 |
| serverbound | set_carried_item | 3 | 44 | 38 |
| serverbound | use_item_on | 42 | 143 | 62 |
| serverbound | use_item | 11 | 81 | 46 |
| clientbound | open_screen | 21 | 113 | 97 |
| clientbound | container_close | 2 | 43 | 38 |
| clientbound | container_set_content | 76 | 238 | 371 |
| clientbound | container_set_data | 6 | 43 | 41 |
| clientbound | container_set_slot | 65 | 189 | 241 |
| clientbound | set_cursor_item | 4 | 43 | 55 |
| clientbound | set_player_inventory | 58 | 155 | 228 |
| serverbound | container_button_click | 7 | 43 | 43 |
| serverbound | container_click | 77 | 274 | 383 |
| serverbound | container_close | 2 | 43 | 38 |
| serverbound | place_recipe | 8 | 44 | 45 |
| serverbound | rename_item | 15 | 78 | 64 |
| serverbound | set_creative_mode_slot | 59 | 161 | 205 |
| clientbound | system_chat | 37 | 114 | 89 |
| clientbound | player_info_update | 111 | 290 | 302 |
| clientbound | player_info_remove | 50 | 174 | 105 |
| serverbound | chat | 779 | 395 | 616 |
| serverbound | chat_command | 30 | 80 | 66 |
| clientbound | set_time | 46 | 153 | 106 |
| clientbound | game_event | 6 | 44 | 42 |
| clientbound | sound | 44 | 146 | 54 |
| clientbound | level_particles | 67 | 187 | 97 |
| clientbound | level_event | 18 | 111 | 40 |
| clientbound | explode | 4189 | 431 | 276 |
| clientbound | set_action_bar_text | 22 | 79 | 72 |
| clientbound | set_subtitle_text | 3 | 43 | 49 |
| clientbound | set_title_text | 32 | 116 | 150 |
| clientbound | set_titles_animation | 13 | 79 | 53 |
| clientbound | clear_titles | 2 | 45 | 38 |
| clientbound | map_item_data | 40 | 308 | 327 |

移动包不压缩差值（design.md D3）：`move_entity_pos` 27 字节，原版约 9 字节；`move_player_pos_rot` 34 字节，原版 35 字节。

单人走内存通道不编码，没有这笔开销；客户端 `--bench` 的对照在合回后补跑。
