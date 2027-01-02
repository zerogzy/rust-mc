//! 场景测试，编成一个程序：一种能力一个模块，跑一种能力用 `cargo test -p server --test scenario -- <能力>::`。
//! 新能力在这里加一行 `mod <能力>;`。确实不能和别的测试同一个进程的才单独留在 `tests/` 顶层，见 `test_layout.rs`。

#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

mod commands_admin;
mod compat_bridge_threads;
mod dedicated_server;
mod dedicated_server_accounts;
mod dedicated_world;
#[cfg(feature = "embedded-accounts")]
mod embedded_accounts;
mod embedded_server;
mod entity_sync;
mod experience_orbs;
mod integrated_server;
mod lan_guests;
mod level_commands;
mod level_set;
mod level_set_jar;
mod level_storage;
mod net_block_effects;
mod net_commands;
mod net_effects;
mod net_hud;
mod net_id_tables;
mod net_inventory;
mod net_item_cooldowns;
mod net_maps;
mod net_view;
mod open_to_lan;
mod parallel_tick;
mod player_state;
mod player_sync;
mod remote_world;
mod server_mods;
mod server_transfer;
mod trusted_proxies;
mod village_blocks;
mod village_chests;
