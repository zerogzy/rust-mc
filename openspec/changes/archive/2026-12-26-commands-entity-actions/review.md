# commands-entity-actions 自查

## 场景对照表

没写前缀的在 sim 的 `commands_actions`，`riding::` 在 game，`stop_tests::` 在 audio。

| 需求 | 场景 → 测试 |
|---|---|
| damage 命令 | 打生物 `damage_mob`；打玩家 `damage_player`、`damage_player_spectating_or_cooling_down`；谁打的 `damage_by_player`；从哪里打来的 `damage_from_a_place`；打掉落物 `damage_item`；没有这个种类 `damage_unknown_type`；展示实体打不动 `damage_command_entities` |
| 伤害种类 | 护甲 `armor_and_bypass`；难度 `scaled_by_difficulty`；抗火和规则 `fire_resistance_and_rules`；数据包的种类 `type_from_data_pack`；其余标签和消耗 `other_tags_and_exhaustion`；同一刻里改了规则马上打 `rules_and_difficulty_apply_at_once` |
| 骑着的实体 | 骑上和下来 `mount_and_dismount`、`stacks_and_teleports`；展示实体 `display_rides_display`；骑不上 `mount_failures`；玩家骑着 `riding::玩家骑着牛`；坐骑没了 `vehicle_dies`；存和读 `riding_survives_save`、`riding::存了再读都还骑着` |
| Passengers | 一起召唤 `summon_with_passengers`、`marker_takes_no_passengers`；读出来 `read_passengers`；不认识的一项 `unknown_passengers_are_skipped`；别的边角 `passengers_key_edges` |
| rotate 命令 | 转到 `rotate_to`；朝着 `rotate_facing`；选了不止一个 `rotate_too_many` |
| swing 命令 | 玩家挥手 `player_swings`；不是活物 `only_living_swing`；写错的动作 `swing_bad_animation` |
| spectate 命令 | 附上和回来 `spectate_and_back`、`riding::旁观附着跟着猪`；附不上 `spectate_failures`；按潜行 `riding::按潜行回到自己`；目标没了 `riding::目标没了回到自己`；切走模式 `riding::不再旁观回到自己` |
| stopsound 命令（commands-core） | 停一个声音 `stop_one_sound`；不分类别 `stop_sound_in_any_category`；全停 `stop_all_sounds`；没有这个类别 `stop_unknown_category`；真的停了 `stop_tests::stops_by_category_and_name`、循环声音 `stop_tests::held_loop_goes_quiet`；`playsound` 的类别 `playsound_carries_its_category` |

没有单独测试的：

- 护甲两条把 `vitals.guard` 直接写成钻石全套的 20、8，没走穿上装备（引擎的护甲表里没有钻石甲）。
- 存和读走的是命令引擎的 `save`、`restore`，没走客户端的存档文件。
- 挥手时长、旁观的视角插值、停音乐在客户端里，没有单项测试；旁观的画面看截图。

## 测试和截图找到的，已改

- 同一刻里先改规则或难度再 `damage`，还照旧的算：玩家身上的规则每刻才抄一次。改成打之前当场抄。
- 从动物身上下来一律站在它头顶；原版的 `Animal` 先找旁边八格。规格、设计、代码一起改了。
- 规格两处拿 `marker` 当坐骑，原版的 `marker` 不收乘客。
- 旁观时镜头在猪的脑袋里，看到的是模型内侧：附着的那个实体第一人称不画。

## 数值抽查（对着 26.3）

- 乘客点（`EntityTypes` 的 `passengerAttachments`）：猪 0.86875、牛 1.36875、羊 1.2375；玩家坐骑点 0.6（`Avatar.DEFAULT_VEHICLE_ATTACHMENT`）。
- 伤害种类 51 种，由脚本从官方 jar 导出。
- 掉落物 5 点血；挥手 6 刻，`ticks <= duration / 2` 时不重来。

## 截图

- `commands:show`（release，`--preset 上次`）：羊背上驮着小南瓜，石头转了 45 度，前几个变更的内容照旧；标题挡住了一部分。
- `commands:spectate`：旁观附在猪身上，从猪的眼睛高度看见羊和它背上的南瓜；没有手和快捷栏，侧边栏照旧。

没做的和与原版不同的在 `debt.md`。
