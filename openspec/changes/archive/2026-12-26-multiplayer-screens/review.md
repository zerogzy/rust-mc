# 自查

照 `docs/冲刺.md` 的做法，没有派审查子代理；测试由子代理写，写的时候对照了原版源码。

## 场景对照表

不带界面的在 `crates/client/src/scenario_multiplayer.rs`（甲），带界面的在 `crates/client/src/gui/menu/scenario_multiplayer_screens.rs`（乙）。

| 需求 | 场景 | 测试 |
|---|---|---|
| 服务器列表 | 重开还在 | 甲 `list_survives_reopening`、`edits_and_removals_survive_reopening`、`list_file_layout`；乙 `add_edit_and_delete_through_the_screens` |
| | 隐藏条目有上限 | 甲 `hidden_entries_are_limited` |
| | 添加隐藏过的地址 | 甲 `adding_a_hidden_address_shows_it` |
| | 文件坏了 | 甲 `broken_file_is_kept_aside` |
| 服务器状态 | 查到了 | 甲 `status_of_a_running_server` |
| | 连不上 | 甲 `unreachable_server_does_not_affect_others` |
| | 版本不同 | 甲 `incompatible_at_the_handshake`、`incompatible_by_the_status` |
| | 关掉列表页 | 甲 `late_result_does_not_change_the_list`、`closing_drops_the_queries_not_started`；乙 `leaving_the_list_stops_the_queries` |
| 连接服务器 | 走完登录 | 甲 `login_goes_all_the_way`；乙 `login_through_the_screens` |
| | 只开了 WebSocket | 甲 `falls_back_to_websocket` |
| | 取消 | 甲 `cancelling_leaves_no_player_behind`；乙 `cancelling_goes_back_to_the_list` |
| | 被拒绝 | 甲 `refusal_shows_the_reason_from_the_server`；乙 `refusal_is_shown_on_the_disconnected_page` |
| | 服务器关闭 | 甲 `shutdown_shows_the_reason`；`protocol` 的单元测试 `close_text_keeps_the_key` |
| | 证书变了 | 甲 `changed_certificate_is_refused_until_forgotten`；乙 `forgetting_the_old_fingerprint_lets_the_player_in` |
| 状态查询（`net-protocol`） | 带图标 | `protocol` 的 `status_carries_the_icon` |
| 状态（`dedicated-server`） | 服务器图标、没有图标、图标不能用 | `server` 的 `status_carries_the_server_icon`、`no_icon_is_not_a_problem`、`unusable_icon_is_left_out_with_a_warning` |

视图：`--ui-test multiplayer:<add|list|delete|direct|connecting|joined|closed|refused>`，八张截图都看过。

## 自查和测试发现、已经改掉的

1. 服务端发完「配置完了」、还没等到确认时关服，断开页显示键名。断开包在这一段发不出去，关闭文字又丢了"这是翻译键"。视图里每次都碰到。
2. 换资源包会把服务器图标当普通贴图重读，读不到就没了。图标另存一份。
3. 和原版不一样的几处：名字空着没存默认名；离开直接连接页没记地址；点箭头挪动不选中那一行、不跟着滚；刷新后还留着选中和滚动；取消连接回来丢了选中和查到的状态；断开页偏高；图标上没有手形光标；状态里没带图标时把存着的清掉了。

## 和原版不一样、有意留着的

- 地址带空格这类解析不了的，按钮直接是灰的；原版能点，点了再报错。
- 指纹（design.md D4）、已连上页（D5）是原版没有的。

## 变异检查

一次一处，跑多人和菜单的测试，跑完还原：

| 改坏的地方 | 失败的测试 |
|---|---|
| 关掉列表页不停查询 | `leaving_the_list_drops_the_queued_queries`（原来没有测试抓到，补的） |
| 从连接页回来重新查一遍 | `coming_back_keeps_the_statuses_and_the_selection`（同上） |
| 忘掉指纹不写文件 | `forgetting_the_old_fingerprint_lets_the_player_in` |
| 离开直接连接页不记地址 | `leaving_direct_connect_remembers_the_address` 等 6 条 |
| 断开以后不换到断开页 | `refusal_is_shown_on_the_disconnected_page` 等 3 条 |
| 同时最多查 9 个 | `at_most_five_queries_at_once`、`closing_drops_the_queries_not_started` |

