//! 场景测试，编成一个程序：一种能力一个模块，跑一种能力用 `cargo test -p world --test scenario -- <能力>::`。
//! 新能力在这里加一行 `mod <能力>;`。确实不能和别的测试同一个进程的才单独留在 `tests/` 顶层，见 `test_layout.rs`。

#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

mod chunk_store;
mod chunk_wire;
mod chunk_wire_vanilla;
mod content_registry;
mod far_roofs;
mod far_view;
mod growing_mask;
mod levels;
mod mod_resources;
mod multi_player;
mod reserved_chunks;
mod spread_loading;
mod structure_search;
mod vanilla_features;
mod vanilla_features_far;
mod vanilla_structures;
mod vanilla_structures_data;
mod vanilla_structures_save;
mod vanilla_terrain;
mod world_generator;
mod world_height;
mod world_seed;
