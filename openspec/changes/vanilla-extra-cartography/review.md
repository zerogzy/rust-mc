# 审查记录

## 场景对照

`block_menu` 是 `crates/client/src/scenario_block_menu.rs`，`net_maps` 是 `crates/server/tests/scenario/net_maps.rs`，`client net_maps` 是 `crates/client/src/scenario_net_maps.rs`，`carto`、`screen` 是 `mods/vanilla_extra/tests/scenario/` 下的 `cartography.rs`、`cartography_screen.rs`。

| 规格 | 场景 | 测试 |
|---|---|---|
| mod-menus | 放原料出结果、两个人各开各的、按钮、专用服务器上的玩家、方块被挖了、打开之前方块就没了、走远了、退出时 | `block_menu` 里同名的八个；另有 `换了状态还开着`、`规则不收的放不进去`、`放不下的掉在玩家那里`、`走远的界线`、`换成别的界面` |
| map-sync | 锁住以后不画、原来那张照画 | `net_maps` 里同名的两个；另有 `锁住的旗帜不检查展示框照常` |
| map-sync | 存盘再开 | `client net_maps::锁没锁随存档` |
| map-sync | 提示框 | `client net_maps::提示框里写着锁没锁` |
| vanilla-extra-cartography | 格子收什么 | `carto::what_the_slots_accept` |
| | 关上还东西 | `carto::closing_gives_the_inputs_back` |
| | Shift 点击 | `carto::shift_clicks` |
| | Shift 一次拿好几张 | `carto::shift_takes_a_new_map_each_time` |
| | 放大、放大到头 | `carto::paper_zooms_out`、`level_four_is_the_end` |
| | 锁住、锁住的只能复制 | `carto::glass_pane_locks`、`locked_maps_can_only_be_copied` |
| | 复制 | `carto::empty_map_copies` |
| | 放着不拿 | `carto::looking_at_the_result_makes_no_map` |
| | 直接从结果格丢出去 | `carto::thrown_results_are_already_new` |
| | 按着 Ctrl 丢结果 | `carto::ctrl_drop_throws_until_the_inputs_run_out`；工作台是 `crates/game/tests/scenario/menu_actions.rs` 的 `从工作台的结果格丢` |
| | 专用服务器 | `crates/client/src/scenario_cartography.rs` 的 `专用服务器` |
| | 四种样子、画叉 | `screen::four_looks`、`error_cross` |
| | 需求里的其他话 | `carto::opens_with_a_block_in_hand`、`every_way_of_taking_makes_the_new_map_at_once`、`sounds_once_per_tick`，`screen::background_and_labels`，`client net_maps::原料格里地图的图交给界面` |
| vanilla-extra-workstations | 右键 | `workstations.rs` 的 `right_click_without_a_screen` |

没有实现的提交 `aff499566` 上（CI 52713411304）失败的正好是这些新测试（34 个，Ctrl 那两个当时还没写），原因都是菜单没登记、打不开、没锁上；别的测试全过。`right_click_without_a_screen` 本来就该过。

## 源码对照（任务 2.5）

只读子代理对照 design.md 列的 26.3 类，只看源码，没有运行。核心行为（拿结果的各种点法、关闭、锁住的地图、声音、画面的位置和大小）一致。不一样的：

| 不一样的 | 处理 |
|---|---|
| 结果格上按 Ctrl+Q：原版一直丢到原料用完（`AbstractContainerMenu.java:529-539`），我们只丢一份 | 改。早就有的，工作台等共用同一处 |
| 锁住的抄本：原版连当时别人的箭头、展示框的标记一起抄，停在原处，重开世界就没了 | 不改，记在 `debt.md` |
| 没有空格子时 Shift 点放大、锁住的结果：原版先建了新图、用掉一个编号，再搬不动 | 不改：只差提示框多一行编号，记在 `debt.md` |
| 掉线：原版先存盘，原料掉在地上；我们先关菜单，还进物品栏 | 不改：规格「退出时」写明还给玩家，别的菜单也这样 |
| 地图的数据没了时，原版留着上次的结果，我们清掉 | 不改：只有用指令造的地图才碰得到 |
| 早就有的：地图提示框的写法、编号从 1 起、没有比例两行，死亡时界面立刻关，旁观者打不开 | 不改，记在 `debt.md` |

## 统一审查

第 1 轮（`ee26d15d1..1b5ad1ee5`，功能和稳定性能）：没有查到复制或丢东西、存档问题、改弱的测试。

| 意见 | 处理 |
|---|---|
| F1 必改：右键以后、界面打开以前方块没了，记下的是空气，之后一直当成"还是那种方块"，界面开着不关 | 改：`Menu::Block` 带上右键那一下点到的方块；加测试 |
| F2：规则的 `take` 什么都不用掉时，Ctrl 加丢弃键停不下来 | 原版一样，现在也没有这样的规则和配方；接口的说明写明一定要用掉 |
| F3：没有测试把真的地图接到制图台界面 | 加测试，截图也看 |
| F4、F5：工作台里放大到头的地图白用纸；合成器出来的地图带着标记 | 早就有的，记在 `debt.md` |

## 不跑分的理由

锁住的地图少画；菜单只在开着时每刻查一次能不能开着，和现有的菜单一样。
