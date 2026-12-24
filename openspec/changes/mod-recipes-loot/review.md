# Review

## 场景对照表（7.1）

测试名前缀：`r:` 是 `crates/sim/tests/scenario_mod_recipes.rs`，`l:` 是 `scenario_mod_loot.rs`，`e:` 是 `scenario_mod_loot_entities.rs`，`m:` 是 `scenario_mod_loot_modifiers.rs`，`j:` 是 `jar_recipes_loot.rs`（读本机 jar），`c:` 是 `crates/client/src/scenario_mod_recipes.rs`。

### mod-recipes（17 个）

| 需求 | 场景 | 测试 |
|---|---|---|
| 注册配方类型和序列化器 | 自定义类型的配方能查到 | r:custom_type_is_found |
| 注册配方类型和序列化器 | 两条都对得上时取第一条 | r:first_match_wins |
| 注册配方类型和序列化器 | 序列化器重名 | r:duplicate_serializer_fails_startup |
| 注册配方类型和序列化器 | 解析出错的配方 | r:parse_error_skips_only_that_recipe |
| 注册配方类型和序列化器 | 没有登记的类型 | r:unregistered_type_is_skipped |
| 材料和产出的解析 | 标签和列表 | r:ingredient_tag_and_list |
| 材料和产出的解析 | 产出的数量越界 | r:result_count_out_of_range |
| 切石机配方 | 切石机里能选 | r:stonecutting_is_appended |
| 切石机配方 | 切石机界面 | c:stonecutter_screen_makes_mod_item |
| 切石机配方 | Macaw 的 960 条 | j:macaw_stonecutting |
| 炉子和营火的配方 | 熔炉烧模组的配方 | r:furnace_smelts_mod_recipe |
| 炉子和营火的配方 | 放不下整份就不烧 | r:furnace_waits_for_room_for_whole_result |
| 炉子和营火的配方 | 没有高炉和烟熏炉 | r:blasting_and_smoking_are_skipped、r:furnace_does_not_burn_blasting_or_smoking_recipe |
| 炉子和营火的配方 | 营火 | r:campfire_cooks_mod_recipe |
| 炉子和营火的配方 | 配方书和配方查看界面 | c:furnace_book_lists_smelting_only、c:recipe_viewer_lists_smelting_and_campfire |
| 炉子和营火的配方 | 缺时间 | r:missing_cookingtime_is_skipped |
| 炉子和营火的配方 | 没有机器的类型 | r:type_without_machine_is_skipped |

### mod-loot（32 个）

| 需求 | 场景 | 测试 |
|---|---|---|
| 池和条目 | 按权重抽 | l:weighted_entries |
| 池和条目 | 权重 0 抽不到 | l:zero_weight_never_picked |
| 池和条目 | 备选条目 | l:alternatives_take_first_match |
| 池和条目 | 顺序和成组 | l:sequence_stops_and_group_goes_on |
| 池和条目 | 标签和嵌套的表 | l:tag_and_nested_table |
| 池和条目 | 表绕回自己 | l:table_cycle_is_cut |
| 池和条目 | 超过一组的拆开 | l:oversized_stack_is_split |
| 函数和数值 | 双层台阶掉两个 | l:double_slab_drops_two |
| 函数和数值 | 均匀分布的数量 | l:uniform_count |
| 函数和数值 | 加数量再封顶 | l:add_count_then_limit |
| 函数和数值 | 三层的先后 | l:entry_then_pool_then_table |
| 函数和数值 | 烧过的 | l:furnace_smelt_cooks_the_stack |
| 函数和数值 | 没有附魔的加成 | l:enchanted_bonus_is_level_zero |
| 条件 | 组合条件 | l:combined_conditions |
| 条件 | 爆炸里存活 | l:survives_explosion_by_radius、l:decaying_explosion_drops_fewer_than_destroyed |
| 条件 | 爆炸衰减 | l:explosion_decay_by_radius |
| 条件 | TNT 不衰减 | l:tnt_does_not_decay |
| 条件 | 不支持的函数 | l:unsupported_function_drops_nothing |
| 旧键不起作用 | 旧写法的双层台阶掉一个 | l:old_style_double_slab_drops_one |
| 旧键不起作用 | 旧写法的爆炸条件 | l:old_style_survives_explosion_is_ignored |
| 旧键不起作用 | Macaw 的战利品表 | j:macaw_block_loot |
| 模组实体的战利品 | 杀掉掉东西 | e:killed_mob_drops_its_table |
| 模组实体的战利品 | 幼年的不掉 | e:baby_drops_nothing |
| 模组实体的战利品 | 要玩家打死 | e:killed_by_player_condition |
| 模组实体的战利品 | 登记了不掉落 | e:should_drop_loot_false_drops_nothing |
| 模组实体的战利品 | 老路径读不到 | e:old_path_is_not_read、e:types_with_a_table_do_not_warn |
| 全局战利品修改器 | 改一张表 | m:modifier_changes_one_table |
| 全局战利品修改器 | 先后 | m:higher_priority_goes_first、m:equal_priority_goes_by_id |
| 全局战利品修改器 | 加一张表 | m:add_table_adds_another_table、m:added_table_skips_modifiers |
| 全局战利品修改器 | 原有生物 | m:builtin_mob_loot_goes_through_modifiers |
| 全局战利品修改器 | 修改器出错 | m:panicking_modifier_is_skipped |
| 全局战利品修改器 | 没有登记的种类 | m:unregistered_type_is_skipped_with_warning |

## 自查（7.2）

照 `docs/冲刺.md` 例外 2，主代理自查一次，没有派审查子代理。

**测试有没有削弱**：现有测试文件一个没改（`git diff --name-only` 在 `crates/*/tests`、`mods/` 下只有新文件）。改过断言的只有本变更自己还没提交的单元测试：`number_providers` 里二项分布掷出 0 个的期望写成了"掉 0 个"，改成"不掉"。

**通读 diff**（会崩、会卡死、会坏存档、展示时看得出来的）：

- jar 是不可信的数据：`rolls`、二项分布的 `n`、堆的数量都封在 10000；缺键、类型不对返回错误，整张表不掉；`weight` 是负数或巨大的数不溢出；表绕回自己有栈挡着。单元测试 `broken_tables` 守着。
- 熔炉产出格 `count` 用 u16 相加再比，不会溢出；放不下整份不烧、不耗燃料。
- 修改器 panic 接住，记错误，用它之前的列表接着做。
- 没有 jar 表也没有修改器时，挖方块多两次判空，熔炉、营火多一次查表。没碰存档。
- 原有生物只在登记了修改器时才把掉落收回来再掉，缰绳和鞍、屠宰刀那一段不经过修改器。

没有查出要返工的。实施中发现并改掉的一处规格错误：提案写了高炉、烟熏炉，游戏里没有这两种机器（`docs/总纲/内容取舍.md`），规格改成跳过并写警告。

**和 26.3 源码抽查**：键名（`condition`、`modifier`、`type`）、`cookingtime` 必填、`limit` 的 `min`/`max`、`explosion_decay` 用 `<=`、`random_chance` 用 `<`、修改器 `priority` 缺省 1000。门的 jar（1.1.5）的 294 张表写的就是新键，和源码一致；另外 7 个 jar 还是旧键。

## 合并、全量和端到端（7.5～7.7）

- 合进 main `59bd6d9`。按 jar 的表掷的方块不重复衰减：`Block` 方式的爆炸里 `survives_explosion` 的方块掉约四分之一（l:decaying_explosion_drops_fewer_than_destroyed），叠加两次会只剩约十六分之一。
- 全量两半都在 `7e4b64f` 上：CI 运行 51607155663，`test`、`release` 都成功（116 个测试程序，1408 过 0 失败）；本机 `tools/ci/test.ps1 -Local` 全部通过。
- 端到端：展示清单 16 个视图退出码都是 0，截图逐张看过，和之前一致。柜台挖掉时按 jar 的表掉出柜台，里面的 5 个圆石也掉出来。
- 兼容桥还没合回，试点模组的方块没有注册，切石机里拍不到它们的配方，这张截图没拍；切石机界面由 c:stonecutter_screen_makes_mod_item 守着。
- 性能见 `bench.md`，没有一项到 1.5 倍。
