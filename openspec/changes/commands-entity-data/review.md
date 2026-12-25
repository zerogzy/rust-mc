# 自查记录：commands-entity-data

## 场景对照表

se = `crates/sim/tests/scenario_commands_entities.rs`，sc、sd、sf = 同目录的 `scenario_commands_{core,data,functions}.rs`，cl = `crates/client/src/scenario_vanilla_commands.rs`，jf = `crates/sim/tests/jar_factory_mechanics.rs`（只在本机跑）。

| 需求 | 场景 → 测试 |
|---|---|
| 实体的 UUID | 玩家的 UUID se `player_uuid_is_offline_uuid`；用 UUID 选实体 `select_by_uuid`；分数记在 UUID 上 `scores_are_kept_under_uuid` |
| 掉落物和命令实体 | 召唤和选中掉落物 se `summon_and_select_item`、`existing_items_are_entities`、`kill_feedback_names_the_item`，cl `commands_reach_real_drops`；标记实体 `marker_entity`、`every_command_entity_kind`、`kill_feedback_names_the_command_entity`；随存档 `command_entities_survive_save`；没给物品 `item_without_stack_vanishes`；召唤失败 `summon_failures` |
| 实体的 NBT | 读 se `read_entity_nbt`、`read_mob_and_item_nbt`、`execute_if_data_entity`，cl `tellraw_shows_entity_nbt`；写生物 `write_mob_nbt`、`remove_wrong_type_and_uuid`、`write_item_nbt`；玩家改不了 `player_nbt_is_read_only`；召唤时带 `summon_with_nbt`；多出来的键 `unknown_keys_are_kept`；nbt 条件 `nbt_selector_option`；存进实体 `store_into_entity`；展示实体的键 `display_entity_keys`、`other_command_entity_keys` |
| 方块的 NBT | 箱子 se `setblock_chest_with_items`；改 `modify_block_nbt`、`furnace_and_hopper_keys`；不是方块实体 `block_without_block_entity`；条件 `block_predicate_with_nbt`、`fill_replace_filter_with_nbt`；告示牌 `sign_text` |
| execute on | 主人 se `on_owner`、`on_leasher_and_target`；骑着 `on_vehicle_passengers_controller`；没有关系 `on_without_relation` |
| 原版的实体类型标签 | 用标签 se `vanilla_entity_type_tag`、`datapack_tag_merges_with_vanilla`；没有成员 `vanilla_tag_without_members` |
| 展示实体的画面 | 要画的东西 cl `collects_block_and_text_displays`、`display_matrix_carries_entity_rotation`、`item_display_needs_an_item`；点 interaction `clicking_interaction_records_player_and_time`、`execute_on_selects_who_clicked`、`looking_away_does_not_record`、`response_decides_right_click_swing`、`nearer_block_shields_interaction`、`interaction_inside_partial_block_cell`、`interaction_reach`、`spectator_does_not_click_interaction`；存档 `saved::command_entities_survive_reopen`、`saved::world_without_command_entities_saves_no_entity_keys` |
| 引擎没有的内容、实体标签（commands-core） | sd 里原来的测试，跟着规格改 |
| 缺口清单（commands-functions） | sf `gaps_are_listed_per_function`；jf |

## 改过断言的地方

- se `kill_feedback_names_the_item`：期望从 `block.minecraft.stone` 改成 `minecraft:stone`。测试宿主的 `item_name` 不翻译，给的就是物品编号。
- jf：原来断言清单里有"实体 item_display"。它现在有了，改成断言 `item`、`loot` 两条命令仍列着、展示实体和掉落物和 NBT 不再列着。
- cl `saved::command_data_survives_reopen`：生物在记分板里的名字从"第几只"换成 UUID，跟着规格改；多断言一条读档前后 UUID 不变。

## 场景测试找到的，已改

1. `scoreboard players list` 列的是显示名，应是记分板里的名字（UUID）。
2. `kill` 命令实体时名字在去掉之后才取，反馈里是空的。
3. 掉落物的显示名应是物品名。
4. `fill … replace` 的方块条件没比 NBT。
5. 数据包里同名的实体类型标签把原版的整个盖掉，应当合并。
6. 左键点 `interaction` 时拿整格判断有没有被方块挡住，和台阶、火把同一格时点不到；改成和方块形状求交点。

## 通读找到的，已改

1. **坏画面**：`transformation` 的缩放是 0 或者数写得太大，矩阵里会算出 NaN，顶点整个坏掉。算出来不是有限数的跳过不画；`Rotation` 不是有限数的当没写。
2. **慢**：按编号找命令实体原来从头找，几千个展示实体时每条带 `@e` 的命令是平方的。编号只增不减，改成二分。
3. 存档：没有命令实体、没给过 UUID 时不写 `things`、`uuids`、`extra` 三个键，旧程序读得了。

## 数值抽查（对着 26.3 源码）

够得着实体的距离 3、创造多 2（`Player.DEFAULT_ENTITY_INTERACTION_RANGE`、`CREATIVE_ENTITY_INTERACTION_RANGE_MODIFIER_VALUE`）；`text_display` 默认底色 `(int)(0.25*255)<<24` = `0x3F000000`（原来写成 `0x40000000`，已改）；上一个打它的记 100 刻（`LivingEntity.getLastHurtByMob`）；离线玩家 `Player` 的 UUID `a01e3843-e521-3998-958a-f459800e4d11`。

## 截图

`commands:show`：看到朝着镜头的 `text_display`、地上的钻石、羊后面放大到 0.75 的石头，聊天栏"展示实体和掉落物 3 个；石头放大到 0.75f"。

没做的和与原版不同的在 `debt.md`。
