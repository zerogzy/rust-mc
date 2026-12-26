# 自查

## 场景对照表

需求都是「其余的游戏包」，测试都在 `crates/protocol/tests/scenario_protocol_packets_more.rs`。

| 场景 | 测试 |
|---|---|
| 这些包都在 | `the_rest_of_the_packets_are_registered` |
| 编号越界 | `operation_out_of_range_fails` |
| 命令树往返 | `command_tree_round_trips` |
| 命令树的下标越界 | `command_tree_index_out_of_range_fails` |
| 命令树成环 | `command_tree_cycles_fail` |
| 命令树重定向回祖先 | `command_tree_redirect_to_ancestor_is_fine` |
| 命令树的根不是根节点 | `command_tree_bad_kinds_fail` |
| 大命令树查得快 | `big_command_tree_is_checked_quickly` |
| 命令补全的长度 | `command_suggestion_length_limit` |
| 大包给出大小 | `big_packets_give_their_size` |
| 和实体有先后的走实体通道 | `packets_about_entities_use_the_entity_channel` |

规格场景之外的：

| 查什么 | 测试 |
|---|---|
| design.md D3：子节点一共最多 1048576 个 | `command_tree_edge_limit` |
| 原版写明的上限：`custom_click_action`、`update_attributes`、`player_chat`、`chunks_biomes` | `vanilla_limits` |
| design.md D4：其余的通道 | `other_packets_use_the_designed_channels` |

新包的往返、截短、多出字节、改坏字节，由 `scenario_protocol_packets.rs` 照 `game::samples()` 的例子跑。

## 变异检查

2026-12-26 17:09，一次只改一处，跑 `scenario_protocol_packets_more`（14 条），每次都只有守着它的那一条失败：

| 改坏的地方 | 失败的测试 |
|---|---|
| 不查重定向成环 | `command_tree_cycles_fail` |
| 不查下标越界 | `command_tree_index_out_of_range_fails` |
| 不查根的种类 | `command_tree_bad_kinds_fail` |
| 裂纹走区块通道 | `other_packets_use_the_designed_channels` |

## 自查时改的

- 裂纹原来定在 `Chunk`。`chunk-wire` 合回后方块改动走 `World`，裂纹跟过去，否则挖完以后可能又画出裂纹。先改 design.md D4，再改断言。
- 加了包，`PROTOCOL_VERSION`、`HANDSHAKE_VERSION` 加到 3。
