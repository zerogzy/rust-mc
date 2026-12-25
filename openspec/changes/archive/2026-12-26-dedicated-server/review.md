# 自查

照 `docs/冲刺.md` 当天的做法：不派审查子代理，主代理自查一次。

## 场景对照表

`net-protocol`「状态查询」在 `crates/protocol/tests/scenario_protocol_status.rs`，其余在 `crates/server/tests/scenario_dedicated_server.rs`。

| 需求 | 场景 → 测试 |
|---|---|
| 状态查询 | 查到状态 `query_gets_the_status`；不回答 `no_status_closes_the_connection`；只答一次 `second_status_request_disconnects`；登录以后不认 `status_request_after_hello_disconnects`；包往返 `status_packets_round_trip` |
| 配置文件 | 首次启动生成 `first_start_fills_in_properties`、`defaults_in_an_empty_directory`；读已有的值 `reads_existing_properties`；坏值用默认 `bad_values_fall_back_to_defaults`；不认识的键保留 `unknown_keys_are_kept` |
| 名单文件 | 首次启动生成 `first_start_creates_empty_lists`；读原版写出的文件 `reads_vanilla_lists`；改了就存 `changes_are_saved_at_once`；过期的封禁不算 `expired_ban_does_not_count`；坏文件 `broken_list_does_not_stop_the_server` |
| 登录检查 | 被封禁 `banned_player_is_refused`；限时封禁 `temporary_ban_tells_when_it_expires`；不在白名单 `not_whitelisted_is_refused`；管理员不用在白名单 `op_does_not_need_the_whitelist`；IP 被封禁 `banned_ip_is_refused`；次序 `player_ban_comes_first`；满员 `full_server_refuses`；绕过满员 `op_bypasses_the_player_limit`；同名后来者 `same_name_kicks_the_earlier_one` |
| 两种线路 | 各连一个 `quic_and_websocket_share_one_server`；坏网络 `login_works_on_a_bad_network`；关掉一种 `websocket_can_be_turned_off`；身份不变 `identity_survives_a_restart` |
| 加入、离开和聊天 | `joining_is_broadcast`；`leaving_is_broadcast`；`chat_reaches_everyone`；`chat_on_a_bad_network_is_complete_and_in_order` |
| 超时 | 不答保活 `unanswered_keep_alive_times_out`；线路断了 `dead_line_counts_as_leaving`；空闲太久 `idle_player_is_kicked`；不设时限 `no_idle_limit_never_kicks` |
| 状态 | `status_shows_motd_and_players`；`status_can_hide_players`；`status_can_be_turned_off` |
| 控制台和关闭 | `stop_shuts_down_cleanly`；`unknown_command_is_reported`；`closed_input_does_not_stop_the_program`；`program_starts_and_stops` |

## 看过的

- **谁写的**：场景测试、`properties.rs`、`lists.rs` 是子代理写的；`players`、`dedicated`、`console`、`status` 是主代理写的。主代理没有改过场景测试。
- **原有测试改了一处**：`scenario_protocol_config.rs` 的辅助函数 `text()` 补了一支 `Component::Compound`（不补编译不过），断言没动。
- **变异检查**：白名单查在封禁前面 → `player_ban_comes_first`；离开时不发 `player_info_remove` → `leaving_is_broadcast`、`dead_line_counts_as_leaving`、`unanswered_keep_alive_times_out`；不理 `hide-online-players` → `status_can_hide_players`。三处一起改的，守着的测试互不相同；其余 33 条照样通过。改回后全过。
- **稳定性**：场景测试两两并行跑了三轮，六次都是 38 条全过，没留下 `server.exe`。`idle_player_is_kicked` 的时限只有 1 秒，机器卡住 0.8 秒以上可能误踢 Bob，偶发失败先查它。
- **规格写错、照源码改正的**：`white-list` 默认是 `true`。
- **有意和原版不同的**：过期的封禁先去掉再查（原版 `contains` 不去，会先认成封禁再取不到条目）；坏名单留备份；`gamemode` 之类认不出时多记一行警告。
- **私钥**：`rmc-identity.pem` 里有私钥。Linux 上只给自己读；Windows 上跟目录的权限走。日志只写指纹。
- **日志注入**：玩家发来的字进日志前把控制字符换成空格；聊天里有控制字符或 `§` 的照原版踢掉。
- **没跑的**：clippy（本机没装）；Linux 上只有 CI 跑测试，没有手工起过服务器。
- **本机最后一次测试跑错过一次**：先从 worktree 外面用 `--manifest-path` 跑，没用上 `rust-toolchain.toml`，编译失败；换到 worktree 里重跑才算数。
- **一次性脚本**：几处替换用了带唯一性断言的 python，没有用 Edit；每次都看过 `git diff`。
