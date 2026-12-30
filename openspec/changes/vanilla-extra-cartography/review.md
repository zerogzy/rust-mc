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

第 2 轮（`1b5ad1ee5..01bff5a1e`，含合进来的 main）：没有必改的，通过。F1、F3 确认改好，改了预期的两个测试确认没有变弱。

| 意见 | 处理 |
|---|---|
| O1：试玩脚本在容器上面又开了菜单页时，`close` 先关容器 | 不改：只有 `--ui-test script:` 用，再写一次 `close` 就关菜单页 |
| O2：附魔那个变更后合回的话协议版本要用 54 | 留言板上已经写了 |

## CI 上的失败

实现头一次跑（`fcdcb6a0e`，CI 52720029106）：新测试只有一个不过，旧测试一个不过，都是预期要改。

- `从工作台的结果格丢`：剩下的一块木板自己能合成橡木按钮，原版的循环因为不是同一种东西停下来，结果格里应当是按钮。
- `打开时带的数据读写一样`：拿 12 当"没有这种容器"，现在 12 是对着方块的菜单；改用 13，并把新菜单加进读写的清单。

去掉一处修复，看守着它的测试失败：

- 去掉 Ctrl 加丢弃键的循环（CI 52720028463）：`ctrl_drop_throws_until_the_inputs_run_out`、`从工作台的结果格丢` 失败，都只丢出一份。
- 去掉"记右键那一下点到的方块"（CI 52725207336）：只有 `打开之前方块就没了` 失败，方块没了还点得动。

## 截图

CI 编的 `01bff5a1e`（含 main `6a3a7e896`），`--preset 上次 --offscreen`，种子 12345 的平原，单机（服务端在自己的线程上）和专用服务端各走一遍同一套点法，各 21 张，逐张看过，两边一样。脚本不进仓库。

| 原版该是什么样（`CartographyTableScreen`、`MapId`） | 看到的 |
|---|---|
| 空的：标题比平常高 2，右边一张空纸 | 一样 |
| 只放地图：单张，有旗帜的标记，没有玩家的箭头 | 一样，图和手里的那张相同 |
| 加空地图：后面一张、前面一张叠着，结果 2 张，提示框是原来的编号 | 一样 |
| 加纸：虚线框里一张小的，结果的提示框没有编号；拿走以后两种原料各少 1，新图有新编号 | 一样（#1 变出 #2） |
| 加玻璃板：右下角一把锁，结果的提示框写"已锁定"、没有编号；拿走以后有编号和"已锁定" | 一样（#3） |
| 锁住的加纸、加玻璃板：箭头上画叉，没有结果；加空地图：能复制 | 一样 |
| 按 Esc 关掉：原料回到物品栏，合成格是空的 | 一样 |
| 开着时方块没了：界面关掉，东西都在 | 一样 |
| 锁住的拿在手里、挂在展示框里：画面不变，旗帜还在；放大的那张只有走过的一圈，比例小一半，没有旗帜 | 一样 |

声音截图看不出来，由 `sounds_once_per_tick` 守着。

## 不跑分的理由

锁住的地图少画；菜单只在开着时每刻查一次能不能开着，和现有的菜单一样。
