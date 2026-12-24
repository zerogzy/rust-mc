# 自查记录：mod-config-commands

## 场景对照表

两份规格的全部 77 个场景（mod-config 45、mod-commands 32）。每一格里的测试按规格里场景的先后列。文件简写：sc = `crates/sim/tests/scenario_mod_config.rs`，sm = `crates/sim/tests/scenario_mod_commands.rs`，cc = `crates/client/src/scenario_mod_config.rs`，cm = `crates/client/src/scenario_mod_commands.rs`，coc = `crates/client/src/scenario_carryon_config.rs`，cox = `crates/client/src/scenario_carryon_command.rs`，mt = `crates/client/src/scenario_mousetweaks_config.rs`；模组的是 `mods/<模组>/tests/scenario_mod_config.rs`。

**mod-config**

| 需求 | 场景数 | 测试 |
|---|---|---|
| 声明配置项 | 4 | sc `defaults_before_loading`、`default_out_of_range_fails`、`duplicate_entry_fails`、`dangling_comment_fails` |
| 配置文件名 | 3 | sc `default_file_names`、`custom_file_name`、`file_name_conflict_fails` |
| 生成默认的配置文件 | 3 | sc `default_file_content`、`one_sided_range`、`generated_file_is_stable` |
| 读配置文件 | 2 | sc `reads_changed_value`、`order_does_not_matter` |
| 改正不合法的值 | 6 | sc `out_of_range_is_clamped`、`wrong_type_becomes_default`、`bad_list_elements_are_removed`、`missing_added_and_unknown_removed`、`backup_before_correction`、`at_most_five_backups` |
| 读不懂的配置文件 | 2 | sc `unparsable_file_is_rebuilt`、`unwritable_dir_fails` |
| 自己格式的配置文件 | 1 | sc `config_dir_callback` |
| 客户端的配置目录 | 2 | cc `config_arg_changes_dir`、`config_arg_without_dir_fails` |
| AppleSkin 的配置 | 5 | appleskin `default_file`、`saturation_overlay_off`、`exhaustion_underlay_off`、`tooltip_only_with_shift`、`flash_max_alpha`；另有 5 个补充（`extra_*`），守着没有场景的 5 项 |
| Waddles 的配置 | 2 | waddles `default_file`、`darkosto_default_on` |
| Mouse Tweaks 的配置 | 4 | mt `default_file`、`wheel_tweak_off`、`wheel_direction_inverted`、`bad_value_uses_default_and_keeps_file`；另有 7 个补充（`extra_*`） |
| Carry On 的配置文件 | 2 | carryon `default_client_file`、`default_common_file` |
| Carry On 配置的效果 | 9 | coc `max_distance_limits_lifting`、`max_entity_width_limits_lifting`、`stackable_entities_off_keeps_chicken_in_hand`、`stack_limit_two_keeps_second_chicken_in_hand`、`block_slowness_multiplier_zero_ignores_contents`、`no_slowness_in_creative`、`hit_while_carrying_hurts_sheep`；carryon `render_arms_off`、`face_player_on` |

**mod-commands**

| 需求 | 场景数 | 测试 |
|---|---|---|
| 注册指令 | 3 | sm `runs_matching_function`、`separate_registrations_merge`、`later_function_replaces_earlier` |
| 参数类型 | 4 | sm `argument_values`、`player_selectors`、`unknown_player`、`selector_with_non_players` |
| 解析错误 | 5 | sm `unknown_subcommand`、`incomplete_command`、`not_an_integer`、`integer_out_of_range`、`trailing_characters_after_argument` |
| 权限等级 | 2 | sm `insufficient_level`、`sufficient_level` |
| 执行函数能做的事 | 2 | sm `function_issues_commands_and_feedback`、`function_returns_error` |
| 补全 | 2 | sm `suggests_subcommands`、`suggests_arguments` |
| 聊天栏接入 | 7 | cm `runs_and_shows_feedback`、`parse_error_shows_two_red_lines`、`builtin_command_wins`、`unknown_command_same_as_without_mods`、`help_lists_mod_commands_last`、`tab_completes_mod_commands`、`dead_player_does_not_run` |
| Carry On 的指令 | 7 | cox `clear_removes_carried_chest`、`clear_with_empty_hands_says_the_same`、`place_puts_chest_near_player`、`place_without_room_drops_items`、`targets_and_place_need_level_2`、`debug_shows_carried_block`、`debug_with_empty_hands_is_silent` |

聊天栏的测试从 `commands::say` 和 `commands::hints` 开始；`App` 把它们接到聊天栏和输入框的那几行由端到端视图 `config-commands` 走。

## 自查时改掉的

- 搬着东西能不能打，原来在这一刻开头就算好，同一刻里刚搬起来还会接着挖。改成用的时候再看。
- AppleSkin 提示框画的时候多查了一次"按没按 Shift"，而且固定当没按，"按着 Shift 才显示"时会画不出来。去掉了：提示框每帧重新收集，加的时候已经查过。
- Mouse Tweaks 的 `WheelScrollDirection` 取 2、3 时没有按"另一边在上面"对调（界面接口没有格子的位置）。补充测试查出来的；接口加了 `ContainerScreen::slot_y`，照 `Main.otherInventoryIsAbove` 的字节码写。
- `/carryon place` 把箱子放在了玩家自己站的那一格（截图里看出来的，死亡放下早就这样）。原件 `getDeathPlacementPos` 还要 `canSurvive`、`isUnobstructed`，照着补上；「放下」场景加了“不和玩家重叠”，测试加了一条断言。
- 规格里 `/carryon debug` 写成 5 行，字节码只有取到模型替换、自定义条件时才各多一行，普通箱子是 3 行。规格改了。

## 和 jar 字节码抽查的

- Carry On：`CommandCarryOn`（指令树、权限、文字、计数、什么时候去掉缓慢）、`PlacementHandler.placeCarried` 和 `dropAsItem`、`CarryConfig` 的 `@Property` 注解；`forbiddenTiles` 159 个、`forbiddenEntities` 51 个逐个比过。
- AppleSkin `ModConfig`、Waddles `ConfigurationHandler$General`、Mouse Tweaks `Config`、`WheelScrollDirection`、`Main.otherInventoryIsAbove`：名字、默认值、注释、枚举编号。

## 提交

功能提交是全部写完后一起拆的：提交说明里的单项测试是在拆之前的整棵代码上跑的，拆开后每个提交单独跑过 `cargo check --workspace --tests`，都通过。

## 端到端视图 `config-commands`（任务 8.2）

release 客户端 `--offscreen --preset 上次 --config <临时目录>`，7 次都退出码 0，截图逐张看过：

- `hint`：输入 `/carryon ` 后列出 clear、debug、place。
- `place`、`clear`：聊天栏是 `Placed 1 Item!`、`Cleared 1 Item!`；日志里放下的箱子有 3 个圆石，清掉的没有了。
- AppleSkin 关掉 `showSaturationHudOverlay`、`showFoodExhaustionHudUnderlay`：鸡腿上的金色外框没了。
- Waddles 打开 `darkostoDefault`：五只企鹅都换成 darkosto 贴图。
- 目录里生成了 5 个文件：`appleskin-client.toml`、`carryon-client.toml`、`carryon-common.toml`、`MouseTweaks.cfg`、`waddles-local.toml`。

`place` 修好以后重拍：箱子在 (-1, 64, 0)，不再和玩家重叠。

## 全量测试和展示清单（任务 8.3、8.4）

合进 `45b0493`（mod-item-actions）以后，在 `afcca50` 上跑：

- CI：运行 51572016027，release 编译和不读本机文件的测试都通过。
- 本机：`tools/ci/test.ps1 -Local` 全部通过；`cargo build --release --workspace` 通过。
- 展示清单 16 个视图都一次通过（退出码 0、有截图），截图逐张看过，没有不对的。画面里悬浮的草块和灰块别的分支也有，和本变更无关。
- 没有新增要读本机文件的测试，清单不用改。
- 这个提交以后只改了文档（本节、归档）。

## 有意和原件不一样的

- `/carryon place` 没有空位时，原件掉一个装着内容的方块物品，这里掉方块和里面的东西各自的掉落物（引擎的物品装不了方块实体的数据）。
- 引擎现在的死亡放下也走同一个函数，没有空位时以前东西直接丢了，现在掉出来。
