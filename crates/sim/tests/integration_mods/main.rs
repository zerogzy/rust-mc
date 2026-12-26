//! 场景测试以外的集成测试，用装了测试模组的注册表（`modtest::install_test_mods`），编成一个程序：
//! 跑其中一个文件用 `cargo test -p sim --test integration_mods -- <文件名>::`。不装模组的放 `integration/`。

mod attach_edges;
mod bee_hives;
mod behavior_dispatch;
mod fluid_baseline;
mod item_tags;
mod jar_advancements;
mod jar_factory_mechanics;
mod jar_loot_tables;
mod jar_vanilla_providers;
