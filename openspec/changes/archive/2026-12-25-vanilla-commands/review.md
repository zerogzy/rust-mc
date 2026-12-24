# 自查记录：vanilla-commands

## 场景对照表

规格的全部 78 个场景，每个一个测试。sc、sd、sw、sf = `crates/sim/tests/scenario_commands_{core,data,world,functions}.rs`；cl = `crates/client/src/scenario_vanilla_commands.rs`；jf = `crates/sim/tests/jar_factory_mechanics.rs`（只在本机跑）。

| 需求 | 场景 → 测试 |
|---|---|
| 命令树 | 重定向 sc `redirect_tp_is_teleport`；不认识的命令 `unknown_command`；参数不对 `bad_argument`；权限不够 `no_permission`；补全 `suggestions` |
| execute 改执行者 | 分叉 sc `execute_as_forks`；as 不换位置 `execute_as_keeps_position`；位置、对齐 `execute_positioned_align`；朝向和局部坐标 `execute_rotation_and_local_coordinates`；一个都没选到 `execute_as_nobody` |
| execute 条件 | 当场看到上一条命令的改动 sc `condition_sees_previous_command`；方块状态和标签 `condition_block_state_and_tag`；分数 `condition_score`；行尾计数 `condition_count_at_end`；主手物品 `condition_mainhand_items` |
| execute store | 存进记分板 sc `store_into_score`；存进命令存储 `store_into_storage` |
| 目标选择器 | 距离、个数、次序 sc `selector_distance_limit_sort`；标签和取反 `selector_tags_and_negation`；体积 `selector_volume`；分数条件 `selector_scores`；模式 `selector_gamemode`；写错 `selector_errors` |
| 命令存储和 NBT 文字 | 数字后缀和转义 sd `snbt_suffixes_and_escapes`；路径改写 `path_modifications`；从别处取 `copy_from_other_storage`；读数 `get_returns_numbers`；没有改变 `unchanged_data_fails` |
| 记分板 | 建、改、读 sd `scoreboard_add_change_get`；运算 `scoreboard_operations`；没有这个记分项、没有分数 `scoreboard_unknown_objective_and_score`；实体的分数 `scoreboard_entity_scores` |
| 实体标签 | 加、减、列 sd `tag_add_remove_list`；召唤时带标签 `summon_with_tags` |
| 改世界的命令 | setblock sw `setblock`；fill 的几种方式 `fill_modes`；召唤和杀死 `summon_and_kill`；时间 `time`；天气 `weather`；随机数 `random` |
| 改玩家的命令 | 给和清 sw `give_and_clear`；相对传送和朝向 `relative_teleport_and_facing`；传送生物 `teleport_mob`；效果 `effects`；模式 `gamemode` |
| 输出的命令 | 文字组件 sw `text_components`；say `say`；标题 `titles`；声音和粒子 `sound_and_particles` |
| 引擎没有的内容 | 列为缺 sd `missing_content_is_listed`；执行时 `missing_content_when_executed`；原版也没有 `unknown_even_in_vanilla` |
| 聊天栏执行原版命令 | 从聊天栏执行 cl `chat_runs_vanilla_command`；模组指令优先 `mod_command_wins_over_vanilla`；补全含有原版命令 `completion_includes_vanilla_commands` |
| 命令数据随存档保存 | 存了再读 cl `saved::command_data_survives_reopen`；旧存档 `saved::old_save_without_command_data_opens` |
| 从哪里读 | 目录和 zip sf `directories_and_zips`；标签合并 `tags_merge_and_replace`；重新读 `reload_reads_changed_file` |
| 函数文件的写法 | 注释和续行 sf `comments_and_continuation`；有一行写错 `one_bad_line_drops_the_function` |
| 执行函数 | 次序 sf `nested_function_runs_in_order`；中间一行失败 `failing_line_does_not_stop_the_rest`；死循环 `endless_recursion_stops`；没有这个函数 `unknown_function_and_tag` |
| return | 提前结束 sf `return_value_ends_the_function`；return run `return_run_uses_the_command_result`；条件里的函数 `functions_as_conditions` |
| 宏 | 代入 sf `macro_substitution`；缺参数 `macro_missing_arguments` |
| 载入和每刻 | 每刻跑 sf `load_and_tick_tags`；游戏里每刻跑 cl `saved::datapack_functions_run_every_tick` |
| schedule | 到点执行 sf `schedule_runs_on_time`；替换和追加 `schedule_replace_and_append`；清掉 `schedule_clear` |
| 缺口清单 | 列出缺的 sf `gaps_are_listed_per_function`；Factory Mechanics jf |

## 改过断言的地方

场景测试写完后改过三条，都是先对着 26.3 源码确认规格写错了，先改规格再改断言：

- `fill … hollow` 的返回值 125 → 98：`FillCommand` 只数真的变了的格子，中间本来就是空气。
- `tellraw` 里 `nbt` 取到的字符串带引号：`TextComponentTagVisitor.visitString`。
- `function #没有的标签` 报 `commands.function.scheduled.no_functions`：`ServerFunctionLibrary.getTag` 给空列表，`tag.unknown` 走不到。

另一条是测试自己的错：`functions_as_conditions` 里写了翻译后的 `[Player] y`，测试宿主不翻译，改成语言键的样子。

## 通读找到的，已改

1. **会崩**：数据包里一行写几万段 `execute as @s as @s …`，或者 SNBT 套几百层，递归解析会撑爆主线程 1 MiB 的栈，整个游戏退出（实测 510 层要 512 KiB～1 MiB）。改成一条命令最多 256 段，客户端主线程的栈加到 8 MiB（`crates/client/build.rs`）。单元测试 `long_and_deep_input_is_an_error`。
2. **坏存档**：命令数据原来打算另写 `commands.json`，标签和分数记的是第几只生物，和 `world.json` 分两次写，中间断电就对错生物。改成放进 `world.json`（design.md D8）。种类没注册、读档时丢掉的生物会让后面的错位，`restore_mobs` 改成返回每只的新编号。
3. 每执行一行都把整条解析结果复制一遍，改成共用。

## 数值抽查（对着 26.3 源码）

`fill` 上限 32768、一次执行 65536 条命令和 65536 个分叉、宏缓存 8 组、NBT 512 层、实体标签 1024 个、标题时间 10/70/20、快捷栏上方的字 60 刻、天气 12000～180000 / 12000～24000 / 3600～15600、时间标记 1000/6000/13000/18000，都一致。

没做的和与原版不同的在 `debt.md`。
