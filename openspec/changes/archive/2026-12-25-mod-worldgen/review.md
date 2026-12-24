# 自查记录：mod-worldgen

## 场景对照表

规格的全部 36 个场景。每一格里的测试按规格里场景的先后列。文件简写：sw = `crates/sim/tests/scenario_mod_worldgen.rs`，ss = `crates/sim/tests/scenario_mod_worldgen_spawns.rs`，cs = `crates/client/src/scenario_mod_worldgen_save.rs`。

| 需求 | 场景数 | 测试 |
|---|---|---|
| 登记地物类型 | 4 | sw `custom_feature_stands_on_ground`、`custom_feature_reaches_neighbours`、`same_type_twice_is_an_error`、`unknown_type_warns` |
| 从 jar 读地物和放置 | 4 | sw `unknown_modifier_skips_only_that_file`、`unregistered_block_warns`、`old_directory_warns_and_is_ignored`、`inline_feature_in_placement` |
| 放置修饰器 | 5 | sw `count_and_horizontal_spread`、`uniform_height_range`、`trapezoid_height_range`、`low_ground_squeezes_heights`、`rarity_filter` |
| 矿石 | 4 | sw `ore_amount_and_height`、`ore_replaces_only_targets`、`ore_discarded_when_exposed`、`ore_goes_very_deep` |
| 地物的群系修改器 | 5 | sw `added_only_to_cold`、`removal_runs_after_all_additions`、`removal_limited_to_steps`、`removes_builtin_coal`、`biome_name_matches_no_band` |
| 生成项的群系修改器 | 4 | ss `add_spawns_without_code`、`remove_spawns_builtin_kind`、`emptied_band_spawns_nothing`；Waddles 的在 `mods/waddles/tests/jar_waddles.rs` 的 `cold_band_list_gains_penguin`（读本机 jar）。另有 2 个补充：`remove_spawns_by_entity_tag`、`removes_run_after_all_adds` |
| 结果确定 | 4 | sw `order_and_threads_do_not_matter`、`unearthing_in_steps_is_the_same`、`another_feature_leaves_the_rest_alone`；不装模组时不变在 world 的单元测试 `ore::tests::unchanged_without_mods`。另有 world 单元测试 `random_rules_do_not_depend_on_order` |
| 已生成的区块不动 | 4 | cs `后装的地物不进去过的区块`、`再存再开还是一样`、`旧存档`、`记录坏了` |
| 看得见模组的矿和地物 | 2 | 端到端：`--ui-test worldgen:ore`、`worldgen:pillar`（带 `testmods` 特性编） |

## 变异检查

每次只改一处，改回后再测。

| 改掉的 | 失败的测试 |
|---|---|
| 矿石每一格的随机数改成按顺序取 | `random_rules_do_not_depend_on_order` |
| 落在共用地底区段里的方块不记 | `unearthing_in_steps_is_the_same` |
| 读旧存档时不把改过的列算进去 | `旧存档`、`记录坏了` |
| 存档时不写 `generated.json` | `后装的地物不进去过的区块`、`再存再开还是一样`、`记录坏了` |

## Waddles 照 jar 核对

反编译 `PenguinSpawn$PenguinBiomeModifier`：`modify` 只在 `Phase.ADD`、群系在 `include` 里且不在 `exclude` 里时逐项 `addSpawn`。jar 里的 json 是企鹅、权重 10、一群 1～4 只，`include` 是 `#waddles:spawn_include`（里面是 `#c:is_snowy`），`exclude` 是 `#c:is_forest`、`#c:is_mountain`、`#c:is_nether`。`mods/waddles/src/spawn.rs` 和它一致，不用改。它登记的是自己的修改器类型，不走这次加的 `neoforge:` 自带类型。

## 自查时改掉的

- 高度锚点没照 26.3 限制在 −2032～2031，写了离谱的数时相减会溢出。改成超出就报错跳过那个文件，单元测试加一例。
- 自然生成名单被删空时原来的代码会 panic（对 0 取随机数）。改成不生成，`emptied_band_spawns_nothing` 守着。

## 看过、没有问题的

- 会坏存档的：存档版本号没变，区域文件和 `world.json` 的格式没动；`generated.json` 走同样的 `.tmp`、`.bak` 写法，坏了只写警告，不挡住开世界。写失败会重新标记，下次再写。
- 会崩、卡死的：json 里的个数、大小、概率都有上下限；标签互相引用到 16 层为止；`next_int` 的上界至少按 1 算。
- 测试没被削弱：改到的现有测试只有 `jar_waddles`（加了一条断言）。
- 没装带地物的模组时 `Planet::rules` 是 None，走原来的路。
