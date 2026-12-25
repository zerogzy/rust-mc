# 审查记录：compat-bridge-3

照 `docs/冲刺.md`「2026-12-25 当天的做法」，没有派审查子代理，主代理自查一次。场景测试由子代理照规格写。写的时候有两个子代理为了找函数签名看过实现的几行（`menu.rs`、`seat.rs`），期望值照规格，没取自那里。

## 场景对照表

文件简写：me = `crates/jvmbridge/tests/scenario_compat_bridge_menus.rs`（CI 和本机都跑），seat = `crates/client/src/scenario_bridge_seat.rs`（同上），fu = `crates/jvmbridge/tests/jar_compat_bridge_furniture.rs`（只在本机跑，要家具 jar）。

### compat-bridge-block-entities

| 需求 | 场景 | 测试 |
|---|---|---|
| 方块实体类型 | 注册上 | me `bin_type_is_registered` |
| | 列在类型里但不带 | me `listed_block_without_entity` |
| | 类型没有列出方块 | me `unlisted_block_skips_the_mod` |
| 格子和引擎是同一份 | Java 读到界面放进去的 | me `java_reads_what_the_screen_put` |
| | Java 写的引擎看得到 | me `engine_sees_what_java_wrote` |
| | 起过名字的物品挪一格 | me `named_item_keeps_its_name_when_moved` |
| | 先撒东西再拆方块不会多出来 | me `drop_contents_then_break_drops_once` |
| 自己的数据和存档 | 存了再读 | me `data_survives_save_and_load` |
| | 没存的字段接着用 | me `unsaved_field_lives_with_the_block` |
| | 挖掉重放 | me `replaced_block_starts_fresh` |
| 每刻回调 | 每刻一次 | me `ticker_runs_once_per_tick` |
| | 没有回调的不进 | me `block_without_ticker_stays_out_of_jvm` |
| 物品能力 | 漏斗放进去 | me `hopper_moves_items` |
| | 不认得的处理器 | me `unknown_handler_warns` |
| 比较器 | 读数来自 Java | me `comparator_reads_java` |
| | 旧写法读到 0 | me `old_comparator_signature_reads_zero` |
| 方块实体出错 | 每刻都抛 | me `throwing_ticker_logs_once_and_keeps_items` |

### compat-bridge-menus

| 需求 | 场景 | 测试 |
|---|---|---|
| 打开菜单 | 箱子菜单 | me `chest_menu_opens_the_engine_chest_screen` |
| | 自己的菜单 | me `own_menu_opens_with_its_slots` |
| | 返回 null | me `null_menu_opens_nothing` |
| | （正文：没登记界面） | me `menu_without_screen_warns` |
| 格子的规则跑 Java | 收不收 | me `may_place_is_decided_by_java` |
| | 每格上限 | me `max_stack_size_is_decided_by_java` |
| Shift 点击跑 Java | 容器搬到玩家 | me `quick_move_from_container_to_player` |
| | 先补满再放空格 | me `quick_move_fills_stacks_first` |
| | 搬不动 | me `quick_move_with_no_room_changes_nothing` |
| 还能不能开着 | 方块没了 | me `still_valid_fails_when_block_is_gone` |
| | 走远了 | me `still_valid_fails_when_player_is_far` |
| | 开关各一次 | me `open_and_close_are_counted_once` |
| 界面由 Java 画 | 画的内容对得上 | me `screen_is_painted_by_java` |
| | 透明的文字不画、没接的画法 | me `transparent_text_and_missing_calls_are_skipped` |
| 菜单和界面出错 | Shift 点击抛异常 | me `throwing_quick_move_changes_nothing` |
| | 画界面抛异常 | me `throwing_screen_keeps_what_was_painted` |

### compat-bridge-seats

| 需求 | 场景 | 测试 |
|---|---|---|
| 坐到 Java 的实体上 | 坐下 | me `right_click_rides_the_seat` |
| | 已经有人坐的不再加 | me `occupied_stool_adds_no_second_seat` |
| | （正文：生物加不进去） | me `living_entity_is_refused` |
| 每刻和消失 | 起来以后消失 | me `seat_disappears_after_getting_up` |
| | 方块没了 | me `seat_disappears_with_its_block` |
| | 没有实体不进 JVM | me `no_seats_no_upcalls` |
| | （正文：换世界清空） | me `seats_are_cleared_with_the_world` |
| 起来 | 潜行起来 | seat `潜行起来站在实体的位置上_告诉一次` |
| | 换了座位 | seat `换到另一个实体_只有原来的收到` |
| | （正文：实体没了、骑别的、睡觉、死亡、传送） | seat 其余 9 个 |
| 实体出错 | tick 抛异常 | me `throwing_seat_is_removed` |

### compat-bridge-furniture

| 需求 | 场景 | 测试 |
|---|---|---|
| 家具 jar 装得上 | 注册的内容 | fu `furniture_jar_registers` |
| | 链接检查 | `jar_compat_bridge.rs` `pilot_jars_link`（自查时发现没有自动测试，补上的） |
| 柜台和移植版一致 | 方块本身 | fu `furniture_counter_blocks_match_port` |
| | 放置 | fu `furniture_counter_placement_matches_port` |
| | 打开和存取 | fu `furniture_counter_use_matches_port` |
| | 存了再读 | fu `furniture_counter_save_reads_back` |
| | 挖掉 | fu `furniture_counter_drops_match_port` |
| 移植版没有的家具 | 别的储物家具 | fu `furniture_storage_opens_three_rows` |
| | 椅子和沙发 | fu `furniture_seats_heights` |
| | example_chest 的界面 | fu `furniture_example_chest_screen` |
| 试玩 | 柜台、坐、Java 画的界面 | 测试视图 `bridge-play:furniture`、`seat`、`chest-screen` |

## 测试查出来、改了的

- 从座位上起来以后 60 刻不能再坐：只抄了 `Entity.removePassenger` 的冷却，漏了 `Player.removeVehicle` 把它清成 0。由 `furniture_seats_heights` 查出，改掉。
- 桥里缺 `LivingEntity(EntityType, Level)` 这个构造函数，模组自己的生物会链接失败，补上。
- 测试模组的 `clock` 没有方块物品，`replaced_block_starts_fresh` 放不回去；补了物品，断言没改。
- 合并 main 后 `Game::body_tick` 少一个参数，座位测试的调用跟着改，断言没改。

## 通读改动

- 改了：回调结束写回格子时，模组的 `getItem` 抛异常，"这次碰过"的记录没清，紧接着的下一次回调会拿到旧格子，还可能把旧的写回去。加了 `throwing_write_back_does_not_freeze_the_copy`；去掉修正后它失败，别的测试都过。第一次写的测试去掉修正也能过（后面跟着的空手回调顺带清掉了记录），换成最后一次回调抛异常才守得住。
- 改了：关界面时没清"画到第几笔轮到格子"。
- 改了：读格子时整份复制模组的数据，每刻都做，换成只复制格子。
- 看过没问题：数据读不出来（`loadAdditional` 抛异常）时当没有方块实体，引擎里的数据留着，不会被空的盖掉；换世界时缓存、菜单、座位都清；Shift 点击动了锁着的或不存在的格子整个不算。

## 看截图

- 展示清单 16 个视图（`demo/run.ps1`，15:28～15:31，合 `terrain-features` 之前的代码）：退出码全是 0，逐张看过，窗户、面包提示、吃完的效果、柜台、搬运、企鹅都在，没有缺贴图、错位。手边没有同一时间 main 的截图，没有逐张比。
- 自己的三个视图：柜台界面三排、圆石 5 个还在；椅子和沙发坐得上、起得来；`example_chest` 的界面是 jar 的贴图，没有标题（jar 给的颜色透明度是 0，26.3 不画）。

## 用户定的

- 移植版 `mods/mcwfurnitures` 原来把 `example_chest` 的两行标题画了出来，和 jar 不一致。用户 2026-12-25 15:48 定："一切以原版为准"，改成不画（字节码两处都是 `ldc 4210752`；26.3 的 `GuiGraphicsExtractor.text` 在 `ARGB.alpha(color) == 0` 时不画）。原来没有测试断言画出标题，新加了 `两行标题照_jar_不画`。

## 没有测试守着的

- `camera.rs` 每刻调 `vehicle_before`、`vehicle_after` 的接线，和 `main.rs` 的 `check_menu`：靠试玩视图。
- 存了再读用测试自己拼的 json，照 `client/src/save.rs` 的写法，没有经过真的存档文件。
- 打开的声音：移植版在界面打开时放，走桥在右键时放，差在同一次右键里，测试合在一起比，分不出先后。
