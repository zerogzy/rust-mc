//! 场景测试，编成一个程序：一种能力一个模块，跑一种能力用 `cargo test -p game --test scenario -- <能力>::`。
//! 新能力在这里加一行 `mod <能力>;`。确实不能和别的测试同一个进程的才单独留在 `tests/` 顶层，见 `test_layout.rs`。

#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

mod advancement_triggers;
mod experience_orbs;
mod cauldrons;
mod extra_slots;
mod combat_numbers;
mod commands_bossbar;
mod commands_dialog;
mod commands_online;
mod commands_posteffect;
mod commands_waypoint;
mod commands_world_rules;
mod container_rules;
mod game_authority;
mod game_mods;
mod game_tick;
mod global_state;
mod item_cooldowns;
mod item_data;
mod level_commands;
mod level_set;
mod levels;
mod limited_crafting;
mod menu_actions;
mod time_service;
mod riding;
mod mod_edit;
mod mod_pickup;
mod mod_server_commands;
mod multi_player;
mod open_to_lan;
mod parallel_tick;
mod player_attributes;
mod player_data;
mod net_mounts;
mod player_movement;
mod player_experience;
mod vanilla_spawn;
mod village_blocks;
mod world_border;
mod world_options;
mod world_rules_damage;
mod world_void;
