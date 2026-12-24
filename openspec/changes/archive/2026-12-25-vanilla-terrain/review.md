# 自查记录：vanilla-terrain

没派审查子代理（`docs/冲刺.md`「临时例外」第 2 条），主代理任务做完后自查一次。

## 场景对照表

文件简写：wt = `world/tests/scenario_vanilla_terrain.rs`，sb = `sim/tests/scenario_vanilla_biomes.rs`，wg、sg、cg = `world/tests/`、`sim/tests/`、`client/src/` 的 `scenario_world_generator.rs`，wh、sh = `world/tests/`、`sim/tests/` 的 `scenario_world_height.rs`，tu = `world/tests/terrain_unchanged.rs`。

| 能力 | 场景 | 测试 |
|---|---|---|
| vanilla-terrain | 和直接算的一致 | wt `same_as_levelgen` |
| | 基岩底 | wt `bedrock_floor` |
| | 和生成次序无关 | wt `independent_of_order` |
| | 都对得上 | wt `every_block_is_known` |
| | 不认识的方块 | wt `unknown_block_becomes_stone` |
| | 查群系 | wt `biome_lookup` |
| | 执行条件 | sb `execute_if_biome` |
| | 几个群系 | wt `biome_colors` |
| | 沼泽的草 | wt `swamp_grass` |
| | 雨雪 | wt `rain_or_snow` |
| | 高处下雪 | wt `snow_up_high` |
| | 每个群系都有气候带 | sb `every_biome_has_a_band` |
| | 只加到一个群系 | sb `feature_added_to_one_biome` |
| | 按标签 | sb `feature_added_by_tag` |
| | 高度接得上 | wt `far_height_matches` |
| | 有画面 | wt `far_tiles_have_meshes` |
| world-generator | 自带的预设 | wg `builtin_presets` |
| | 模组加一个预设 | wg、sg `mod_adds_a_preset` |
| | 登记两次 | wg `registering_twice_is_an_error`，sg `registering_twice_fails_startup`、`registering_a_preset_twice_fails_startup` |
| | 没登记的生成器 | wg `preset_with_unknown_generator_is_an_error`，sg `preset_with_unknown_generator_fails_startup` |
| | 超平坦 | wg `flat_blocks` |
| | 真实地球的代码 | tu `earth_code_on_flat_ground` |
| | 轮换 | cg `map_type_cycles_presets` |
| | 按选的预设建 | cg `jar_create_with_chosen_preset` |
| | 存了再开 | cg `jar_normal_world_survives_reopen` |
| | 旧存档 | cg `old_saves_open_as_before`、`earth_and_flat_saves_have_no_generator` |
| | 缺生成器 | cg `missing_generator_refuses_to_open` |
| world-height | 原版世界的范围 | wh `overworld_range` |
| | 现有世界的范围 | wh `existing_worlds_range` |
| | 不对的高度 | wh `bad_heights_are_errors` |
| | 列里读写负高度 | wh `column_reads_and_writes_negative_heights` |
| | 范围外改不了 | wh `out_of_range_cannot_be_changed` |
| | 负高度的光 | wh `light_at_negative_height` |
| | 负高度的网格 | wh `mesh_at_negative_height` |
| | 存了再读 | cg `jar_negative_edits_survive_reopen` |
| | 现有世界的存档格式 | cg `flat_save_format_unchanged` |
| | 原版世界的边界 | sh `overworld_bounds`、`overworld_bounds_for_fill_and_conditions` |
| | 现有世界的边界 | sh `existing_world_bounds` |

## 核对出来、改掉的

| 现象 | 原因 | 怎么发现的 |
|---|---|---|
| 沙漠地下 165 格该是朱砂，得到石头 | 只算地表附近一段，段没盖住硫磺洞穴 | `same_as_levelgen` |
| 远景大步长取高度时一次分配十几 GB | 步长是插值格的整数倍时还逐方块展开 | 测试进程的内存 |
| 模组地物改不了没展开的地底 | 只读一段时没放开指定的区段 | sb `feature_added_to_one_biome` |
| y < 0 的地下全黑，火把照不亮 | 着色器把 y < 0 写死成实心 | 试玩的截图；光照的单元测试只查到 CPU 这头 |

## 变异检查

每次用 Edit 只改坏一处，看过差异再跑，跑完还原。没改坏时全部通过。

| 改坏的地方 | 结果 |
|---|---|
| 段以下不放基岩 | wt `bedrock_floor`、`same_as_levelgen` 失败 |
| 放开地底区段时不清标记 | 原来没有测试失败。补了单元测试 `opened_sections_are_not_buried`，再改坏一次，它失败 |
| 列里记的地表群系取错高度 | 没有测试失败：这个字段没有任何地方读，每列白算一次，删掉了。查群系直接问生成器，由 wt `biome_lookup` 守着 |

## 高度的收尾搜索

着色器那一条之后，又在 `world`、`sim`、`client`、`jvmbridge`、`gfx`、`mods` 里搜了一遍 `WORLD_HEIGHT`、2048 和 y 与 0 的比较。剩下的有两种：只有真实地球走到的（`world/src/ore.rs`、`terrain_gen.rs`），和比的不是世界高度的（相对树根、相对列底、速度）。着色器这一处没有自动测试守着，靠 `terrain-play:vanilla` 的截图。
