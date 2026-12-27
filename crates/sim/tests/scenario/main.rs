//! 场景测试，编成一个程序：一种能力一个模块，跑一种能力用 `cargo test -p sim --test scenario -- <能力>::`。
//! 新能力在这里加一行 `mod <能力>;`。确实不能和别的测试同一个进程的才单独留在 `tests/` 顶层，见 `test_layout.rs`。

#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

mod advancements;
mod block_behavior;
mod block_entity;
mod chat_commands;
mod commands_actions;
mod commands_admin;
mod commands_attribute;
mod commands_core;
mod commands_data;
mod commands_entities;
mod commands_functions;
mod commands_items;
mod commands_scoreboard;
mod commands_structure;
mod commands_terrain;
mod commands_terrain_edit;
mod commands_world;
mod compute;
mod content_registry;
mod datapacks;
mod debug_commands;
mod farming_events;
mod global_state;
mod interaction_events;
mod item_behavior;
mod kaleidoscope_drops;
mod leaves_vanilla;
mod mod_attachments;
mod mod_block_entity;
mod mod_capabilities;
mod mod_commands;
mod mod_config;
mod mod_damage_events;
mod mod_effects;
mod mod_fluids;
mod mod_fluids_player;
mod mod_item_actions;
mod mod_menus;
mod mod_payloads;
mod mod_worldgen;
mod mod_worldgen_spawns;
mod player_experience;
mod vanilla_biomes;
mod vanilla_redstone;
mod vanilla_saplings;
mod world_access;
mod world_generator;
mod world_height;
mod world_rules_commands;
mod world_rules_player;
mod world_rules_table;
mod world_rules_world;
