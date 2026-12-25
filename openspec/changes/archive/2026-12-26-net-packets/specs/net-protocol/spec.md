## ADDED Requirements

### Requirement: 游戏阶段的包表

`Protocols::game` SHALL 建出带全部游戏阶段包的包表，两端用它建出的表一样。包的名字照原版 26.3（`minecraft:` 加 `GamePacketTypes`、`CommonPacketTypes` 里的名字）。`game::samples` SHALL 对每种在 `game` 模块里登记的包至少给一个例子。

#### Scenario: 两次建出的表一样

- **WHEN** 调两次 `Protocols::game`
- **THEN** 两个方向的包表列出的（包号、名字、通道、是否栅栏）逐项相同，同一方向里名字不重复

#### Scenario: 第一步必须的包都在

- **WHEN** 列出游戏阶段两个方向的包表
- **THEN** 下行有 `add_entity`、`block_entity_data`、`block_event`、`block_update`、`clear_titles`、`container_close`、`container_set_content`、`container_set_data`、`container_set_slot`、`damage_event`、`entity_event`、`entity_position_sync`、`explode`、`forget_level_chunk`、`game_event`、`hurt_animation`、`level_chunk_with_light`、`level_event`、`level_particles`、`login`、`map_item_data`、`move_entity_pos`、`move_entity_pos_rot`、`move_entity_rot`、`open_screen`、`open_sign_editor`、`player_abilities`、`player_combat_kill`、`player_position`、`remove_entities`、`remove_mob_effect`、`respawn`、`rotate_head`、`section_blocks_update`、`set_action_bar_text`、`set_chunk_cache_center`、`set_chunk_cache_radius`、`set_cursor_item`、`set_entity_data`、`set_entity_link`、`set_entity_motion`、`set_equipment`、`set_health`、`set_held_slot`、`set_passengers`、`set_player_inventory`、`set_subtitle_text`、`set_time`、`set_title_text`、`set_titles_animation`、`sound`、`system_chat`、`take_item_entity`、`teleport_entity`、`update_mob_effect`、`custom_payload`、`disconnect`
- **AND** 上行有 `accept_teleportation`、`attack`、`chat_command`、`chat`、`client_command`、`container_button_click`、`container_click`、`container_close`、`interact`、`move_player_pos`、`move_player_pos_rot`、`move_player_rot`、`move_player_status_only`、`move_vehicle`、`pick_item_from_block`、`pick_item_from_entity`、`place_recipe`、`player_abilities`、`player_action`、`player_command`、`player_input`、`rename_item`、`set_carried_item`、`set_creative_mode_slot`、`sign_update`、`use_item_on`、`use_item`、`client_information`、`custom_payload`

#### Scenario: 登记了的包都有例子

- **WHEN** 把 `game::samples` 的例子按方向编码，取出各自的包号
- **THEN** 游戏阶段包表里除了框架自己的包（成包、自定义负载、保活、断开、`ping`、`pong`、`start_configuration`、`configuration_acknowledged`、`client_information`、`neoforge:config_file`）以外，每个包号至少出现一次

### Requirement: 游戏包的编码

游戏阶段的每种包 SHALL 能编成字节再解回一样的值。坏数据 SHALL 报错而不是 panic，也不照着对端给的数量分配内存。

#### Scenario: 往返

- **WHEN** 把 `game::samples` 的每个例子用它那个方向的包表编码再解码
- **THEN** 解出的包和例子是同一种、内容相等

#### Scenario: 截短

- **WHEN** 把每个例子编码后的字节截到任何一个更短的长度再解码
- **THEN** 都报错

#### Scenario: 多出字节

- **WHEN** 在每个例子编码后的字节后面加一个字节再解码
- **THEN** 报错

#### Scenario: 改坏字节

- **WHEN** 把每个例子编码后的每一个字节依次改成 0、1、0x7f、0x80、0xff 再解码
- **THEN** 不 panic；解得出来的，再编码也不 panic

#### Scenario: 枚举越界

- **WHEN** 解一个 `client_command` 包，动作的编号是 3 或 -1
- **THEN** 报错

#### Scenario: 空物品只有一种写法

- **WHEN** 编码一个数量是 0、但物品编号和组件不为空的物品堆，再解码
- **THEN** 解出的是空物品堆（编号 0、没有组件）；数量是负数的字节解码报错

#### Scenario: 数量不照着分配

- **WHEN** 解一个 `login` 包，其中维度表的数量写成 0x7fffffff，后面没有内容
- **THEN** 报错，进程占的内存没有因此多出 1 MiB 以上

### Requirement: 游戏包的通道

游戏阶段的包 SHALL 按内容走对应的通道：换世界的包是栅栏包，可以被后一个盖掉的移动包走不可靠通道，纠正位置的包走可靠通道。

#### Scenario: 换世界的包是栅栏包

- **WHEN** 看下行包表里 `login`、`respawn` 的登记
- **THEN** 都在 `Control` 通道，都是栅栏包

#### Scenario: 移动走不可靠通道

- **WHEN** 看下行 `move_entity_pos`、`move_entity_pos_rot`、`move_entity_rot`、`rotate_head`、`set_entity_motion` 和上行 `move_player_pos`、`move_player_pos_rot`、`move_player_rot`、`move_player_status_only`、`move_vehicle`、`player_input` 的登记
- **THEN** 都在 `Unreliable` 通道

#### Scenario: 纠正位置走可靠通道

- **WHEN** 看下行 `player_position`、`teleport_entity`、`entity_position_sync` 和上行 `accept_teleportation` 的登记
- **THEN** 都不在 `Unreliable` 通道

#### Scenario: 一起用的包在同一条通道

- **WHEN** 看下行 `add_entity`、`set_entity_data`、`set_equipment`、`remove_entities`、`set_passengers` 的登记，和下行 `open_screen`、`container_set_content`、`container_set_slot`、`container_close` 的登记
- **THEN** 前一组都在 `Entity` 通道，后一组都在 `PlayerAction` 通道

#### Scenario: 区块给出大小

- **WHEN** 造一个带 100 KiB 数据的 `level_chunk_with_light`，问包表它大约多少字节
- **THEN** 给出的数不小于 100 KiB
