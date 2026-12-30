# 审查记录

## 第 1 组

- 实现写在场景测试前面（没有先看到测试失败）。补救：提交前做变异检查，逐处去掉「旧格式拒绝」「对得上的备份」「`level.json` 没写成就不写 `world.json`」「没写成的下次再写」，看守着它的测试各自失败，结果记在下面。
- 场景测试 `crates/server/tests/scenario/level_storage.rs` 由子代理照规格写，写的时候看过实现的函数体，不算完全不知道实现。
- 删掉的测试都对得上 REMOVED 的场景：`存档版本号不变`、`旧存档读得出来`（block-entity）、`读版本2的样本存档`、`旧存档再保存`（content-registry）、`旧存档读进来再存不变`（game-authority）。后两个里还要的部分留成了 `游戏里开了再存一样`、`存档里的掉落物`。

### 变异检查和自查

- 旧版本照样放行（`fe99c7a59`）：`单人不打开旧格式`、`专用服务器不打开旧格式`、`没写版本号`、`不拿备份充数` 失败。
- 没写成的下次不再写（`b9bfa661c`）：`一个维度的文件写不了` 失败。
- 只剩一半的存档不拿对得上的备份（`69a8852bd`）：`只写了维度的文件`、`half_saved_level_keeps_matching_backup` 失败。
- `level.json` 没写成照样写 `world.json`（`d6d39473f`）：`world_json_waits_for_level_json` 失败。
- 每一处都只有守着它的测试失败，别的都过；没去掉东西的那一份（`1b10adb93`）CI 两个任务全绿。
- 自查（1.5）发现：主世界的 `level.json` 整个不见时，世界照样打开，生物和箱子里的东西没了却没有提示。照旧打开，加一条警告，单元测试 `missing_level_json_warns`。

### 直接读写存档文件的测试（1.1 的清单）

- `crates/client/src/scenario_block_behavior.rs`
- `crates/client/src/scenario_block_entity.rs`
- `crates/client/src/scenario_commands_terrain_save.rs`
- `crates/client/src/scenario_content_registry.rs`
- `crates/client/src/scenario_earth_mod.rs`
- `crates/client/src/scenario_entity_types.rs`
- `crates/client/src/scenario_game_authority.rs`
- `crates/client/src/scenario_game_authority_save.rs`
- `crates/client/src/scenario_mcwfurnitures.rs`
- `crates/client/src/scenario_mod_attachments.rs`
- `crates/client/src/scenario_mod_block_entity.rs`
- `crates/client/src/scenario_mod_effects.rs`
- `crates/client/src/scenario_mod_entity_ai.rs`
- `crates/client/src/scenario_mod_entity_brain.rs`
- `crates/client/src/scenario_mod_events.rs`
- `crates/client/src/scenario_mod_fluids.rs`
- `crates/client/src/scenario_mod_poi.rs`
- `crates/client/src/scenario_mod_worldgen_save.rs`
- `crates/client/src/scenario_net_maps.rs`
- `crates/client/src/scenario_player_data.rs`
- `crates/client/src/scenario_vanilla_extra.rs`
- `crates/client/src/scenario_vanilla_features.rs`
- `crates/client/src/scenario_vanilla_spawn.rs`
- `crates/client/src/scenario_world_generator.rs`
- `crates/client/src/scenario_world_rules.rs`
- `crates/server/tests/scenario/dedicated_world.rs`
- `crates/server/tests/scenario/integrated_server/village_paused.rs`
- `crates/server/tests/scenario/main.rs`
- `mods/vanilla_extra/tests/scenario/banner_maps.rs`
- `mods/vanilla_extra/tests/scenario/banners.rs`
- `tools/模组接口/新世界存档检查.py`
- `crates/server/tests/scenario/level_storage.rs`
