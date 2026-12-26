# Design

## Context

规矩全部照 `net-packets` 的 design.md（归档在 `archive/2026-12-26-net-packets`）：名字和字段照原版，值的类型、上限、坏数据、例子的要求都一样。这里只写新的决定。

## Goals / Non-Goals

**Goals:** 引擎已经有或者这几天的命令变更会做出来的功能，要发给客户端的都有包。

**Non-Goals:**

1. 资源包、cookie、`server_links`、`custom_report_details`：没有这些功能。
2. 聊天签名：`chat_ack`、`chat_command_signed`、`chat_session_update`、`delete_chat`。`player_chat` 做，但是不带签名、`salt`、已读列表和过滤掩码。
3. 游戏测试和调试订阅：`game_test_highlight_pos`、`test_instance_*`、`set_test_block`、`debug/*`、`debug_subscription_request`。`debug_sample` 做（服务器的刻耗时图）。
4. 引擎没有的东西：村民交易、信标、命令方块、结构方块、拼图方块、划船、收纳袋、书、矿车沿轨道的分步移动、按标签查 NBT、临时方块（`add_transient_block`）。做那个功能时再加包。
5. `chunk_batch_*`：`chunk-wire` 已经做了。`low_disk_space_warning`、`client_tick_end`：没有用处。`bundle`、`start_configuration`、`ping`、`disconnect` 等框架已有。

## Decisions

### D1 原版用"方法编号加可空字段"的写成枚举

`boss_event`、`set_objective`、`set_player_team`、`waypoint`、`seen_advancements` 在原版里是一个编号加几个有时才有的字段。这里写成带数据的枚举，"编号是改名、但没带名字"这种坏状态表示不出来。编号照原版的次序。`set_player_team` 的"新建"和"修改"参数一样，只有新建带成员。`stop_sound`、`player_look_at` 的可空字段互不牵连，用 `Option`。

### D2 不定形的三样

协议层不懂的内容用 `DATA`（带长度的字节），由用的那一侧编：

- 配方怎么显示（`RecipeDisplay`、`Ingredient`）：引擎的配方类型在 `sim`。
- 对话框的定义：`Dialog::Inline`；注册过的用名字。
- 命令参数类型的参数（整数的上下限等）：`CommandNode` 里带参数类型的名字和一段字节。原版用编号，这里用名字：参数类型不在同步的注册表里。

### D3 命令树

`commands` 是一张节点表加根的下标，节点的种类、能不能执行、受不受限、重定向、子节点照原版。解码时照原版查一遍：子节点和重定向的下标都在表里，根节点存在，而且能建得出来（原版 `validateEntries` 的两遍：重定向不成环，子节点不成环）。查的做法是拓扑排序，一遍 O(节点加边)；原版是反复扫，最坏平方，对端可以拿它拖慢客户端。

上限：节点 65536 个，一个节点的子节点也是。全部的边合起来最多 1048576 条。

### D4 通道

- 实体的外观和属性走 `Entity`，和 `add_entity` 有先后。
- 改玩家自己的（经验、冷却、镜头、朝向、`move_vehicle` 纠正）走 `PlayerAction`，和 `player_position`、`set_health` 一条。
- 光照、群系走 `Chunk`。挖掘裂纹走 `World`，和方块改动一条（`chunk-wire` 把方块改动放在 `World`），挖完以后不会又画出裂纹。
- 命令补全、聊天类走 `Chat`；命令树走 `World`（大，不能挡住聊天）。
- 转服走 `Control`。
- 其余走 `World`。

`set_camera` 指向的实体可能还没到（`Entity` 和 `PlayerAction` 不保证先后），所以它走 `Entity`。
