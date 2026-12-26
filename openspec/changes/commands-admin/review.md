# 自查

按 `docs/冲刺.md` 的放宽，主代理自查一次（2026-12-26），不派审查子代理。

## 场景对照

测试名前没写 crate 的都在 `server` 的 `scenario` 程序 `commands_admin::` 里，按规格里场景的次序。

| 需求 | 测试 |
|---|---|
| 在哪里注册 | `sim` 的 `commands_admin::{single_player_has_only_kick, levels_on_a_dedicated_server}`，`ordinary_player_cannot_ban`、`admin_player_can_ban`、`level_three_cannot_stop` |
| ban | `banning_an_online_player`、`ban_without_a_reason`、`banning_twice_fails`、`ban_takes_a_selector`、`ban_refuses_entity_selectors` |
| ban-ip | `ban_ip_by_address`、`ban_ip_by_player`、`ban_ip_needs_an_address_or_a_player`、`banning_an_ip_twice_fails` |
| banlist | `empty_banlist`、`banlist_shows_players_then_ips`、`banlist_rejects_other_arguments` |
| pardon、pardon-ip | `pardoned_player_can_log_in`、`pardoning_an_unbanned_player_fails`、`pardoning_an_ip`、`pardoning_an_ip_can_fail` |
| op、deop | `op_takes_effect_at_once`、`op_twice_fails`、`deop_takes_effect_at_once`、`deop_of_a_non_admin_fails` |
| kick | `kick_with_a_reason`、`kick_without_a_reason`、`kicking_someone_offline_fails`、`sim` 的 `nobody_to_kick_in_single_player`、`kick_does_not_guess_positions` |
| whitelist | `whitelist_on_and_off`、`whitelist_add_and_remove`、`whitelist_reload_reads_the_file`、`enforced_whitelist_kicks`（另有 `…_after_other_commands`）、`unenforced_whitelist_does_not_kick` |
| 存盘 | `save_all_writes_the_lists`、`save_all_reports_failure`、`auto_save_can_be_turned_off_and_on` |
| stop | `admin_player_stops_the_server`、`stop_takes_no_arguments` |
| setidletimeout | `idle_timeout_can_be_set_and_cleared`、`cleared_idle_timeout_does_not_kick`、`idle_timeout_cannot_be_negative` |
| transfer | `transferring_one_player`、`transferring_oneself`、`transferring_everyone`、`console_must_name_whom_to_transfer` |
| 告诉其他管理员 | `console_commands_are_told_to_admins`、`player_commands_are_told_to_other_admins`、`console_notices_can_be_turned_off` |
| 按名字找玩家 | `known_names_come_from_the_cache`、`unknown_names_are_asked_from_the_account_server`、`names_missing_from_the_account_server_are_errors` |
| 控制台 | `leading_slash_is_optional`、`world_commands_wait_for_the_world`、`console_errors_point_at_the_mistake` |

- `server` 的场景测试由子代理照规格写。`sim` 的 3 条是主代理自己写的，没有照"场景测试由子代理写"做。
- 子代理写测试时指出 `stop` 的反馈会被断开连接丢掉，改了实现（玩家发的隔 250 毫秒再停）。

- 合 main 时去掉了两样重复的：`Text::Nested`（用 `ftb-essentials-mod` 的 `TranslatableWith`）、`transfer` 包（用 `net-packets-2` 的）。
- 测试：`cargo test -p sim -p server -p protocol` 在合了 `net-packets-2` 的代码上 1614 条通过，没有忽略的。

## 变异检查

临时加了一个环境变量开关，编一次，每次只开一处，跑 `server` 的 `commands_admin::` 54 条，跑完还原。每一处都有测试失败：

| 改坏的 | 失败的测试 |
|---|---|
| 档案参数不拦能选到非玩家的选择器（`args.rs`） | `ban_refuses_entity_selectors` |
| 关了 `broadcast-console-to-ops` 仍通知（`sim` 的 `server.rs`） | `console_notices_can_be_turned_off` |
| 通知也发给执行者自己（同上） | `player_commands_are_told_to_other_admins` 等 11 条 |
| 要看位置的条件当成都符合（`selector/online.rs`） | `kick_does_not_guess_positions` |
| 不看 `enforce-whitelist` 就踢（`cmd/admin.rs`） | `unenforced_whitelist_does_not_kick`、`whitelist_on_and_off` |
| 玩家发的 `stop` 不等，马上停（`dedicated/commands.rs`） | `admin_player_stops_the_server` |
| 等级变了不告诉本人（同上） | `op_takes_effect_at_once`、`deop_takes_effect_at_once` |
| 不看名字缓存（同上） | `known_names_come_from_the_cache` 等 11 条 |
| `setidletimeout` 只写配置，不改正在用的时限（同上） | `cleared_idle_timeout_does_not_kick` |
| 要世界的命令照样执行（同上） | `world_commands_wait_for_the_world` |

## 和原版逐条核对

15 条命令对着 `server/commands/` 里的源码看过语法、权限等级、判断的先后、反馈的键和参数、返回值，没有发现不一致；有意的差别在 `debt.md`。
