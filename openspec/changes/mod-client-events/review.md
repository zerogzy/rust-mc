# mod-client-events 自查

照 `docs/冲刺.md` 的例外，不派审查子代理，主代理自查一次。

## 场景对照

规格共 75 个场景（`mod-client-events` 51、`mod-screens` 24）：73 个各有一个测试，2 个菜单页截图的场景在端到端里验证。

| 场景 | 测试 |
|---|---|
| mod-client-events / 客户端事件的先后和取消 / 按优先级 | `scenario_mod_client_events` `handlers_run_by_priority_then_mod_order` |
| mod-client-events / 客户端事件的先后和取消 / 取消以后不再调 | `scenario_mod_client_events` `cancelled_event_stops_later_handlers` |
| mod-client-events / 打开和关闭界面的事件 / 打开暂停菜单 | `scenario_mod_client_events` `opening_pause_menu` |
| mod-client-events / 打开和关闭界面的事件 / 换一页 | `scenario_mod_client_events` `switching_menu_page` |
| mod-client-events / 打开和关闭界面的事件 / 关掉 | `scenario_mod_client_events` `closing_pause_menu_with_esc` |
| mod-client-events / 打开和关闭界面的事件 / 取消打开 | `scenario_mod_client_events` `cancelled_opening_keeps_old_screen` |
| mod-client-events / 打开和关闭界面的事件 / 换成模组界面 | `scenario_mod_client_events` `opening_replaced_by_mod_screen` |
| mod-client-events / 界面初始化的事件 / 往暂停菜单上加按钮 | `scenario_mod_client_events` `button_added_to_pause_menu` |
| mod-client-events / 界面初始化的事件 / 大小变了重来 | `scenario_mod_client_events` `resize_reinitializes_screen` |
| mod-client-events / 界面初始化的事件 / 取消初始化 | `scenario_mod_client_events` `cancelled_init_skips_mod_screen_init` |
| mod-client-events / 画界面的事件 / 先后 | `scenario_mod_client_events` `render_events_wrap_screen_content` |
| mod-client-events / 画界面的事件 / 取消以后不画 | `scenario_mod_client_events` `cancelled_render_draws_nothing` |
| mod-client-events / 界面里的按键和打字事件 / 取消按键 | `scenario_mod_client_events` `cancelled_esc_keeps_pause_menu` |
| mod-client-events / 界面里的按键和打字事件 / 模组界面用掉的键 | `scenario_mod_client_events` `key_used_by_mod_screen_has_no_post` |
| mod-client-events / 界面里的按键和打字事件 / 正在打字 | `scenario_mod_client_events` `typing_in_name_field_has_no_post` |
| mod-client-events / 界面里的按键和打字事件 / 松开 | `scenario_mod_client_events` `key_release_events` |
| mod-client-events / 所有界面的鼠标事件 / 暂停菜单也收到 | `scenario_mod_client_events` `pause_menu_mouse_press_events` |
| mod-client-events / 所有界面的鼠标事件 / 取消按下 | `scenario_mod_client_events` `cancelled_press_does_not_click_menu` |
| mod-client-events / 所有界面的鼠标事件 / 用掉没有 | `scenario_mod_client_events` `press_post_tells_handled` |
| mod-client-events / 所有界面的鼠标事件 / 拖动的位移 | `scenario_mod_client_events` `drag_carries_delta` |
| mod-client-events / 所有界面的鼠标事件 / 没按着不算拖动 | `scenario_mod_client_events` `move_without_button_is_not_drag` |
| mod-client-events / 所有界面的鼠标事件 / 容器界面里先后 | `scenario_mod_client_events` `container_press_new_event_first` |
| mod-client-events / 客户端每刻的两个事件 / 标题画面 | `scenario_mod_client_tick` `title_screen_ticks` |
| mod-client-events / 客户端每刻的两个事件 / 暂停 | `scenario_mod_client_tick` `paused_ticks` |
| mod-client-events / 客户端每刻的两个事件 / 世界里的先后 | `scenario_mod_client_tick` `world_tick_order` |
| mod-client-events / 原版的每一层都能当锚点 / 顺序表 | `scenario_mod_gui_layers` `full_layer_order` |
| mod-client-events / 原版的每一层都能当锚点 / 插在快捷栏上面 | `scenario_mod_gui_layers` `layer_above_hotbar` |
| mod-client-events / 原版的每一层都能当锚点 / 最上面和最下面 | `scenario_mod_gui_layers` `layers_at_both_ends` |
| mod-client-events / 原版的每一层都能当锚点 / 锚点不存在 | `scenario_mod_gui_layers` `missing_anchor_fails` |
| mod-client-events / HUD 层画之前和之后的事件 / 取消快捷栏 | `scenario_mod_gui_layers` `cancel_hotbar` |
| mod-client-events / HUD 层画之前和之后的事件 / 取消准星 | `scenario_mod_gui_layers` `cancel_crosshair` |
| mod-client-events / HUD 层画之前和之后的事件 / 每一层都发 | `scenario_mod_gui_layers` `events_for_every_layer` |
| mod-client-events / HUD 层画之前和之后的事件 / 隐藏界面 | `scenario_mod_gui_layers` `events_when_hidden` |
| mod-client-events / HUD 层画之前和之后的事件 / 没有人订阅 | `scenario_mod_gui_layers` `nobody_subscribed_same_vertices` |
| mod-client-events / 带修饰键的按键 / Ctrl 加 K | `scenario_mod_key_modifiers` `ctrl_plus_k` |
| mod-client-events / 带修饰键的按键 / 没按修饰键 | `scenario_mod_key_modifiers` `k_without_modifier` |
| mod-client-events / 带修饰键的按键 / 带修饰键的优先 | `scenario_mod_key_modifiers` `modifier_binding_wins` |
| mod-client-events / 带修饰键的按键 / 松开修饰键 | `scenario_mod_key_modifiers` `releasing_modifier_releases_key` |
| mod-client-events / 带修饰键的按键 / 改绑成组合 | `scenario_mod_key_modifiers` `rebind_to_combo` |
| mod-client-events / 带修饰键的按键 / 改绑成修饰键本身 | `scenario_mod_key_modifiers` `rebind_to_modifier_itself` |
| mod-client-events / 带修饰键的按键 / 保存读回 | `scenario_mod_key_modifiers` `save_and_read_back` |
| mod-client-events / 带修饰键的按键 / 旧设置文件 | `scenario_mod_key_modifiers` `old_options_file` |
| mod-client-events / 按键的冲突上下文 / 上下文不重叠不算重复 | `scenario_mod_key_modifiers` `separate_contexts_do_not_clash` |
| mod-client-events / 按键的冲突上下文 / 到处的和别的都重叠 | `scenario_mod_key_modifiers` `universal_context_clashes` |
| mod-client-events / 按键的冲突上下文 / 界面里对上按键 | `scenario_mod_key_modifiers` `matches_in_screen` |
| mod-client-events / 默认是鼠标键的按键 / 默认中键 | `scenario_mod_key_modifiers` `default_middle_button` |
| mod-client-events / 世界渲染阶段的事件 / 阶段的先后 | `scenario_mod_level_stage` `stages_in_order` |
| mod-client-events / 世界渲染阶段的事件 / 画一个方框 | `scenario_mod_level_stage` `box_edges` |
| mod-client-events / 世界渲染阶段的事件 / 没有人订阅 | `scenario_mod_level_stage` `no_subscriber_draws_nothing` |
| mod-client-events / 菜单页的截图自测 / 标题画面的按键页 | 端到端截图 |
| mod-client-events / 菜单页的截图自测 / 暂停时的页 | 端到端截图 |
| mod-screens / 打开和关闭模组界面 / 初始化拿到大小 | `scenario_mod_screens` `init_gets_size` |
| mod-screens / 打开和关闭模组界面 / Esc 回到上一个界面 | `scenario_mod_screens` `esc_returns_to_previous_screen` |
| mod-screens / 打开和关闭模组界面 / Esc 回到游戏 | `scenario_mod_screens` `esc_returns_to_game` |
| mod-screens / 打开和关闭模组界面 / 不让 Esc 关 | `scenario_mod_screens` `esc_can_be_refused` |
| mod-screens / 打开和关闭模组界面 / 大小变了 | `scenario_mod_screens` `resize_reinitializes` |
| mod-screens / 模组界面暂停游戏 / 默认暂停 | `scenario_mod_screens` `pauses_by_default` |
| mod-screens / 模组界面暂停游戏 / 不暂停 | `scenario_mod_screens` `can_leave_world_running` |
| mod-screens / 按钮、循环按钮和文字 / 点按钮 | `scenario_mod_screens` `left_click_presses_button` |
| mod-screens / 按钮、循环按钮和文字 / 右键不算 | `scenario_mod_screens` `right_click_does_nothing` |
| mod-screens / 按钮、循环按钮和文字 / 不可用的按钮 | `scenario_mod_screens` `inactive_button_does_nothing` |
| mod-screens / 按钮、循环按钮和文字 / 循环按钮往后 | `scenario_mod_screens` `cycle_forward` |
| mod-screens / 按钮、循环按钮和文字 / 循环按钮往前 | `scenario_mod_screens` `cycle_backward_with_shift` |
| mod-screens / 按钮、循环按钮和文字 / 滚轮换值 | `scenario_mod_screens` `cycle_by_wheel` |
| mod-screens / 按钮、循环按钮和文字 / 键盘操作 | `scenario_mod_screens` `tab_then_enter` |
| mod-screens / 界面自己画和处理输入 / 自己画的在控件上面 | `scenario_mod_screens` `own_drawing_is_above_widgets` |
| mod-screens / 界面自己画和处理输入 / 收到按键 | `scenario_mod_screens` `key_reaches_screen` |
| mod-screens / 界面自己画和处理输入 / 每刻 | `scenario_mod_screens` `ticks_every_client_tick` |
| mod-screens / 设置界面的登记和模组页 / 列出模组 | `scenario_mod_screens` `mods_page_lists_mods` |
| mod-screens / 设置界面的登记和模组页 / 打开再关掉 | `scenario_mod_screens` `config_screen_opens_and_returns` |
| mod-screens / 设置界面的登记和模组页 / 登记两次 | `scenario_mod_screens` `registering_config_twice_fails` |
| mod-screens / Mouse Tweaks 的设置界面 / 控件的位置和文字 | `scenario_mousetweaks_config_screen` `widget_positions_and_labels` |
| mod-screens / Mouse Tweaks 的设置界面 / 改了马上生效 | `scenario_mousetweaks_config_screen` `change_applies_at_once` |
| mod-screens / Mouse Tweaks 的设置界面 / 关掉时写文件 | `scenario_mousetweaks_config_screen` `closing_writes_file` |
| mod-screens / Mouse Tweaks 的设置界面 / 打开时重读文件 | `scenario_mousetweaks_config_screen` `opening_rereads_file` |

另有 6 个测试守需求正文里没有单独场景的话：

- `added_button_gets_click_before_menu`：mod-client-events / 界面初始化的事件 / 往暂停菜单上加按钮（盖住菜单自己的按钮时，点击先给加上去的）
- `mouse_button_numbers`：mod-client-events / 所有界面的鼠标事件 / 暂停菜单也收到（按键编号：2 中、3 右）
- `container_press_cancelled_skips_old_event`：mod-client-events / 所有界面的鼠标事件 / 容器界面里先后（新的被取消）
- `opens_from_event_handler`：mod-screens / 打开和关闭模组界面 / 需求正文：在客户端事件的处理器里打开（没有单独的场景）
- `tab_twice_then_space`：mod-screens / 按钮、循环按钮和文字 / 键盘操作：再按一次 Tab 到第二个控件，空格也算点（需求正文）
- `pause_menu_opens_mods_page`：mod-screens / 设置界面的登记和模组页 / 列出模组：暂停菜单也有“模组”按钮（需求正文）

## 通读改动

通读了实现部分的改动（测试只对了场景），找三类问题：会崩或卡死、会坏存档、展示时看得出来的。

- 崩、卡死：没有找到。界面命令每次最多来回 4 次就停；画线每帧最多 2 万条，坐标不是有限数的跳过；鼠标键和控件的下标都用 `get` 取。
- 存档：没有动存档格式。`run/options.json` 多一项 `mod_key_modifiers`，旧文件没有这一项时是空的。
- 展示时看得出来的：没有找到。标题画面和暂停菜单各多一个“模”按钮，原来那一行图标让出了位置；没有模组用新的层和层事件时，HUD 走原来的画法。

抽查了 Mouse Tweaks 设置界面移植后的控件先后、位置和写文件的八行。

## 截图

2026-12-25 03:01，合并 007473a 之后的代码编的 release，五个视图各跑一次，退出码都是 0，逐张看过：

- `--ui-test keys`、`--ui-test in:pause`：菜单页能截到，对应规格「菜单页的截图自测」的两个场景。暂停菜单多了“模”按钮。
- `--ui-test ui-play:config`、`--ui-test ui-play:world`：从“模组”页点进 Mouse Tweaks 设置界面，RMB Tweak 点成关、完成、再打开还是关；临时配置目录里 `MouseTweaks.cfg` 是 `RMBTweak=0`。
- `--ui-test ui-demo`：快捷栏上面的绿条、准星后面的字、世界里的红框、半透明蓝框和黄线都在。
