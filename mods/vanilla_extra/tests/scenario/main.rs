//! 场景测试，编成一个程序：一种能力一个模块，跑一种能力用 `cargo test -p vanilla_extra --test scenario -- <能力>::`。
//! 新能力在这里加一行 `mod <能力>;`。确实不能和别的测试同一个进程的才单独留在 `tests/` 顶层，见 `test_layout.rs`。

#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

mod banner_look;
mod banner_maps;
mod banners;
mod banners_jar;
mod brewing;
mod cartography;
mod cartography_screen;
mod clouds;
mod dispensers;
mod effect_behaviour;
mod enchantment_bow_jar;
mod enchantment_effects_jar;
mod enchantment_ground_jar;
mod enchantment_loot_jar;
mod enchantment_spawn_jar;
mod enchantment_tables_jar;
mod enchantment_wear_jar;
mod enchantments;
mod enchantments_jar;
mod enderman;
mod exploration_maps;
mod exploration_maps_jar;
mod jar_villages;
mod loom;
mod loom_jar;
mod loom_screen;
mod magma_cube;
mod nether_wart;
mod official_recipe_folders;
mod player_bow;
mod polar_bear;
mod potions;
mod shield_blocking;
mod shields;
mod shields_jar;
mod slime_bat;
mod soul_soil;
mod thrown_potions;
mod tipped_arrows;
mod variants;
mod vanilla_extra;
mod vanilla_extra_jar;
mod villager;
mod villager_trading;
mod villager_day_jar;
mod villager_offers_jar;
mod villager_trades_jar;
mod villages_jar;
mod water_mobs;
mod workstations;
mod workstations_jar;
mod zombie_villager;
