# commands-items 自查

## 场景对照表

ci、cc、ce、cf = `crates/sim/tests/scenario_commands_{items,core,entities,functions}.rs`，jl = 同目录 `jar_loot_tables.rs`，gl = `crates/game/tests/scenario_limited_crafting.rs`，cv = `crates/client/src/scenario_vanilla_commands.rs`。

| 需求 | 场景 → 测试 |
|---|---|
| 物品组件 | 给带组件的物品 ci `give_with_components`；不同组件不叠 `different_components_do_not_stack`；最大堆叠数 `max_stack_size_splits`；不可破坏 `unbreakable_does_not_wear`；写错 `malformed_components`；存档 cv `saved::item_components_survive_reopen` |
| 物品条件 | 组件相等 ci `component_equality`；默认组件 `default_components_count`；或和取反 `alternatives_and_negation`；清掉带组件的 `clear_only_matching_components`；不认识的谓词 `unknown_predicate`；原版的物品标签 `vanilla_item_tag_without_engine_use` |
| 槽 | 末影箱 ci `ender_chest_slot`；生物的装备 `mob_equipment_slot`；槽来源 `slot_sources` |
| 战利品表、谓词、修饰器从哪里读 | 数据包的表 ci `table_from_datapack`；写在命令里 `table_in_command`；没有这张表 `no_such_table`；一个文件写错 `bad_file_is_skipped`；官方 jar 的表 jl `every_file_parses`、`official_table_drops_items` |
| 战利品表怎么掷 | 和原版一样 jl `same_seed_same_items`、`rolls_cover_the_hard_parts`；函数写组件 ci `functions_write_components`；条件看实体和工具 `conditions_see_entity_and_tool`；绕回自己 `table_loops_back` |
| item 命令 | 放进槽 ci `item_replace_with`、`item_replace_with_air`；从箱子复制 `item_copy_from_chest`；改物品 `item_modify`；不是容器 `item_not_a_container`；没有这个槽 `item_no_such_slot` |
| loot 命令 | 掉在地上 ci `loot_spawn`；挖 `loot_mine`；塞进箱子 `loot_insert`；换掉几格 `loot_replace_entity`；没有表 `loot_kill` |
| enchant 命令 | 没有这个附魔 ci `enchant_unknown`、`enchant_registered`；语法 `enchant_incomplete` |
| recipe 命令 | 学会和忘掉 ci `recipe_give_and_take`；全部 `recipe_give_all`；没有这个配方 `recipe_unknown`；只能合成学会的 gl `only_learned_recipes_craft`、`another_recipe_of_the_same_item_does_not_count`，cv `limited_crafting_needs_the_recipe` |
| 输出的命令（commands-core） | 粒子的参数 cc `particle_options`，画出来 cv `block_and_item_particles_are_stone_crumbs`、`dust_particle_takes_color_and_scale` |
| execute 的条件（commands-core） | 箱子里的东西 cc `condition_chest_items`；谓词 `condition_predicate` |
| 实体的 NBT（commands-entities） | 方块状态的写法 ce `block_state_forms` |
| 方块的 NBT（commands-entities） | 箱子的战利品表 ce `chest_loot_table`、`chest_with_unknown_loot_table`、`commands_unpack_chest_loot`、`breaking_unopened_loot_chest`、`hopper_unpacks_loot_chest`，cv `opening_loot_chest_fills_it_once`、`opening_double_chest_fills_both_halves`、`saved::unopened_loot_chest_survives_reopen`；换掉带东西的方块 ce `setblock_over_chest_drops_nothing` |
| 缺的内容（commands-functions） | 按函数列出 cf `gaps_are_listed_per_function` |

## 场景测试和对照数据找到的，已改

- 原版有、引擎规则表没用到的物品标签（`cluster_max_harvestables` 等）当成了空标签，`clear`、`execute if items` 和战利品表的条件都受影响。引入：`e14c6713`。
- `limited_crafting` 原来看产物，学会用竹子做木棍就能用木板做。改成按材料对具体的配方。
- 刚打开合成界面的那一刻，`limited_crafting` 没有起作用。
- `item … with air` 报"还没有这种物品"。原版的 `air` 是空的一叠，用来清空。
- `setblock`、`fill` 换掉箱子时里面的东西掉了出来，原版不掉（标志 256），只有 `destroy` 掉。
- `enchant` 反馈里的附魔名是拼出来的语言键，原版用附魔定义里的 `description`。

## 数值抽查（对着 26.3）

- 战利品：从官方 jar 导出 1297 张引擎能掷的表，7938 行（固定种子，空手、精准采集、时运三种工具，箱子的打散），共 9217 叠，和原版逐项相等。
- 配方：1739 个能学会的，303 个特殊的学不会，和 jar 里的文件数对得上。

## 截图

`commands:show`（release，`--preset 上次`）：快捷栏依次是磨损过的钻石剑、5 颗钻石、3 个面包、16 个火把（修饰器改的）；最左边的箱子记着战利品表，`execute if items` 数出 9 个，写在侧边栏"箱子里"那一行；地上有 `loot spawn` 掉的东西；左上一团红色大颗尘埃，右上一团石头碎屑往下落。前几个变更的羊毛、标题、展示实体、侧边栏照旧。

第一次拍没有粒子：测试数据包按自己数的第 185 刻才放，截图的第 200 刻却是连加载一起算的（`docs/lessons.md` 有同样的一条）。改成羊毛放满以后每刻都放，改的是测试数据包。

没做的和与原版不同的在 `debt.md`。

