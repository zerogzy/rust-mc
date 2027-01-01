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
| `Node` 释放时不删表里的 | `last_one_found_while_looking_is_dropped_after_unlocking`、`一样的内容叠得到一起`、`普通物品`、`造了又丢`、`几个线程同时造和丢`，清掉掉落物后仍多 1000 份数据和名字 |
| `with_hash` 散列一样就当同一份 | `last_one_found_while_looking_is_dropped_after_unlocking`，故意撞散列的第二份读到 1，应为 2 |
| `Parts::same` 总是不同 | `一样的内容叠得到一起`、`几个线程同时造和丢`，同样内容不相等 |

后三项在 `479233ebc` 的独立检出里逐项做，命令加 `--no-fail-fast`，没改时 2 个单元测试、8 个场景通过。每次只改一处，改回后工作树干净。

## 看图前的对照点

两条路径都看快捷栏、手里和物品栏悬停。按 26.3，改名的钻石剑显示「斩铁」、锋利 II，有紫色附魔光沿剑移动，旁边没附魔的物品不能沾光。蓝色药水只染液体，瓶口和玻璃仍能分辨。潜影盒提示逐行有石头 64、钻石 3、鸡蛋 16。白旗红圆，图案和底色分明。背包按模组看，名称和背包模型都应保留。日间和夜间看火箭升空、红橙大球散开、拖尾、渐变蓝和闪烁；连拍中相邻帧位置连续，不能跳变、错位或穿模。近处看手里和提示，正常距离看快捷栏和空中。

## 交接后的复查

- `a01534170` 的 CI 52880655160 只有「客户端看过又没了」失败。实测热身后还拿着一根「客户端看过 0」，随后所有项归零。独立测试作者改成热身和正式两批各自对热身前基线，见 `471adcacc`。本机交接的五条和相关场景共 15 条通过。
- `479233ebc` 工作区全部目标检查、CI 53127784050 两项通过。
- Point Blank 读枪后丢掉物品，`读过枪不留补丁` 先在补丁仍登记的断言处失败。`a500aa567` 修改缓存后，模组 32 条、全局变量 2 条通过。

## 统一审查第一轮

功能、稳定性能分别只读审查到 `895329848`，扣掉同时期主线的差异是 `f6ffe99b5..895329848`。功能审查的 21 个场景都有测试，没发现削弱断言。两人重复指出的前八项合在一起记。

|意见|处理|
|---|---|
|脚本辅助名撞上禁止旧入口的源码检查|采纳。CI 53149051894 也报了这条，`e8fac63a3` 改名，保留检查。|
|大物品的掉落、装备等实体数据受 2 MiB 限制|采纳。`79aeb2295` 为大物品单设序列化编号，拆分装备，普通数据上限不变。规划确认按协议小版本合入。|
|多个大物品同在物品栏时整包超过 8 MiB|采纳。`bdaf8f8d4` 先发带空位的整包，再按顺序补槽，不改传输帧。|
|写容器先攒齐所有叶子再限长，临时内存可能过大|采纳。`ffdbf13b8` 构建节点时累计并限制实际编码量和展开量。|
|货架上前箱多出的第 28 格挤进后箱|采纳。`ee5183362` 按目标宽度投影，写回保留原来不可见的尾部。|
|全量同步后清空物品仍有一份缓存|采纳。`bdaf8f8d4` 玩家格和附加格各留一份，清空后核对存活量。|
|能量立方放下时有内容但没有对应机器数据会丢格子|采纳。`ee5183362` 将内容恢复和能量类型解耦。|
|调用 Java 前同步或建数组失败泄漏句柄|采纳。`5ba0c566a` 用待交接对象持有，未交接时成批归还。|
|潜影盒只显示省略号，原测试没走提示框|采纳。`84ca098af` 按 26.3 的 ItemContainerContents 第 175～192 行显示前五项及剩余数，核对实际提示行。|
|默认 1600×900 下悬停坐标不对|不采纳。脚本验收命令明确传入 1280×720，两条路径实拍都依次命中六个格子。|
|句柄编号耗尽后重用旧编号|采纳。`5ba0c566a` 耗尽时报错，避免旧句柄指向新物品。|
|脚本失败直接退出导致专用服未析构|采纳。`e8fac63a3` 在退出前释放临时服务器。|

主线已有的机器重载丢格子、手持物品进 Java 缺数字标签已于 23:23 分别报给规划。试拍发现主线也缺附魔光、背包和火箭部分键未翻译，规划确认另交附魔和补缺会话。
