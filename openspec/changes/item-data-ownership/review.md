# 自查和审查记录

## 场景对照

`sim`、`game`、`server` 指 `crates/<名字>/tests/scenario/`，`client` 指 `crates/client/src/`，`桥` 指 `crates/jvmbridge/tests/scenario_compat_bridge_menus.rs`。

| 能力 | 需求 | 场景 | 测试 |
|---|---|---|---|
| item-data | 读写物品的数据走方法 | 搜代码 | `sim/item_data.rs` `别处不碰编号` |
| item-data | 读写物品的数据走方法 | 写进去读出来一样 | `sim/item_data.rs` `写进去读出来一样` |
| item-data | 物品的数据跟着物品 | 一样的内容叠得到一起 | `sim/item_data.rs` `一样的内容叠得到一起` |
| item-data | 物品的数据跟着物品 | 不一样的叠不到一起 | `sim/item_data.rs` `不一样的叠不到一起` |
| item-data | 物品的数据跟着物品 | 普通物品 | `sim/item_data.rs` `普通物品` |
| item-data | 没有物品拿着就释放 | 造了又丢 | `sim/item_data.rs` `造了又丢` |
| item-data | 没有物品拿着就释放 | 客户端看过又没了 | `client/scenario_net_id_tables.rs` `客户端看过又没了` |
| item-data | 没有物品拿着就释放 | 几个线程同时造和丢 | `sim/item_data.rs` `几个线程同时造和丢` |
| item-data | 没有物品拿着就释放 | 改名只留新的 | `game/item_data.rs` `改名只留新的` |
| item-data | 容器里的东西存在物品上 | 存了再读 | `server/dedicated_world.rs` `箱子里的潜影盒存了再读` |
| item-data | 容器里的东西存在物品上 | 套得很深的存了再读 | `server/dedicated_world.rs` `套得很深的存了再读` |
| item-data | 兼容桥不留数据 | 从 Java 走一圈 | 桥 `named_item_keeps_its_name_when_moved`、`shift_click_keeps_item_data` |
| item-data | 兼容桥不留数据 | Java 不用了就释放 | 桥 `java_lets_go_of_item_data` |
| net-id-tables | 装着东西的物品把里面的写在自己身上 | 潜影盒的提示框 | `client/scenario_net_id_tables.rs` `潜影盒的提示框` |
| net-id-tables | 装着东西的物品把里面的写在自己身上 | 盒子里的盒子 | `server/net_id_tables.rs` `盒子里的盒子` |
| net-id-tables | 装着东西的物品把里面的写在自己身上 | 很多个装着东西的盒子 | `server/net_id_tables.rs` `很多个装着东西的盒子` |
| net-id-tables | 装着东西的物品把里面的写在自己身上 | 创造模式放进来的 | `server/net_inventory.rs` `创造模式放进来的潜影盒` |
| net-id-tables | 装着的东西的上限照原版 | 格数、层数、套得非常深 | `server/net_id_tables.rs` 同名的三个 |
| net-id-tables | 装着的东西的上限照原版 | 消息太大 | `crates/net/tests/scenario_net_limits.rs` `over_8_mib_by_modified_client` |

## 原来调用 `Level::pack` 的地方

`Level::packs` 去掉以后，每个原来往里写的地方对应的测试：

| 地方 | 测试 |
|---|---|
| `sim/src/level.rs` 潜影盒挖下来 | `sim/item_data.rs` `挖下来再放下去` |
| `sim/src/tech/mek/storage.rs` 机器挖下来 | `sim/item_data.rs` `挖下来再放下去` |
| `sim/src/tech/bpshelf.rs` 蓝图架 | `blueprint_shelf_slots` |
| `sim/src/tech/crates.rs` 板条箱挖下来 | `crate_seals` |
| `sim/src/tech/crates.rs` 货架收放、漏斗 | `shelf_takes_crates_and_hoppers` |
| `sim/src/tech/toolbox.rs` 工具箱收起来 | `toolbox_place_open_pickup` |
| `game/src/menu/act.rs` 关界面写回工具箱 | `client/scenario_mod_gaps.rs` 工具箱的那个 |
| `game/src/menu/mod.rs` 右键塞进工具箱 | `game/item_data.rs` `右键塞进工具箱` |
| `server/src/stack.rs` 收包 | 它自己的单元测试和 `server/net_id_tables.rs` |
| `client/src/main.rs` 两处截图用的摆设 | 没有测试，只在截图命令里用 |

## 改了断言的测试

- 需求去掉了、跟着换掉的三个：`内容太多`、`写的时候最多_64_份`（64 份的上限没有了，换成 `格数`、`层数`、`套得非常深` 和 `很多个装着东西的盒子`），客户端的「内容的编号太大」（没有编号了）。
- 断言编号的（`tag` 等于 2、不是 0，两边的编号一样或不一样，`replica.items.packs` 的长度），改成直接比物品里的内容。
- `net_id_tables.rs` 里「两个进程的表不一样」的测试：编号没有了，改成本进程写、没见过这些内容的子进程读，比内容。
- 比 `read(..).stack` 等于 `Some(s)` 的，`read` 直接返回物品以后改成比返回值，比的内容一样。
- `scenario_menu_actions_trace.rs` 的记录里 `packed` 的个数变了：原来数的是内容表的条数。

## 变异检查（2.3）

在 `634e156b8` 上单独的检出里做，跑 `cargo test -p sim --lib --test scenario -- shared:: item_data`。没改时 2 个单元测试、7 个场景都通过。

| 改动 | 失败的测试 |
|---|---|
| `Node` 释放时不比指针，谁都删 | `dying_node_leaves_the_new_one`、`几个线程同时造和丢` |
| 查找时在锁里丢掉不是的那份 | `last_one_found_while_looking_is_dropped_after_unlocking`（卡死，20 秒后判失败） |
| `Node` 释放时不删表里的 | 没跑完 |
| `with_hash` 散列一样就当同一份 | 没跑 |
| `Parts::same` 总是不同 | 没跑 |
