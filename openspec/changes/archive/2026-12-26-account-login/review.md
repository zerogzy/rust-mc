# 自查

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| account-auth / 找到账号服务器 | 直接写接口地址、从首页找、不是账号服务器 | `scenario_account_auth::{discover_from_api_root, discover_from_homepage, discover_not_an_account_server}` |
| account-auth / 登录和令牌 | 一个角色、几个角色、密码不对、吊销、不泄密、坏的响应 | `{login_with_one_role, login_with_two_roles_then_select, login_with_wrong_password, revoke_tokens, secrets_never_printed, broken_responses_are_unavailable}` |
| account-auth / 登记和查询会话 | 登记后查得到、令牌无效、按名字查 | `{joined_session_is_found, join_with_revoked_token_is_rejected, look_up_three_names}` |
| account-auth / 材质属性 | 签名对、签名不对、域名白名单、坏数据 | `{signed_textures, bad_or_missing_signature, texture_domain_whitelist, malformed_textures}` |
| net-transport / 会话密钥 | 两端相同、中间人两边不同 | `scenario_net_session::{both_ends_have_the_same_session, man_in_the_middle_changes_the_session}` |
| net-transport / WebSocket 的端到端加密 | 线上看不到内容、改一个字节、重放 | `{content_is_not_visible_on_the_wire, changed_byte_closes_the_connection, replayed_frame_closes_the_connection}` |
| net-protocol / 登录时验证账号 | 八个场景 | `scenario_protocol_login_auth::{verified_login, not_registered, account_server_down, client_without_account, relayed_login, wrong_challenge, stuck_query, memory_is_not_verified}` |
| net-protocol / 档案的属性 | 往返、超过上限 | `{properties_round_trip, properties_over_the_limit}` |
| dedicated-server / 账号验证 | 配置项、用账号登录、冒名、名单按账号认人、账号服务器关了、防代理 | `scenario_dedicated_server_accounts::{account_properties_have_defaults, account_player_gets_in_with_the_servers_profile, impostors_do_not_get_in, lists_go_by_account, account_server_down_before_start, account_server_down_after_start, proxy_connections_are_refused}` |

- 场景测试由四个子代理照规格写，主代理没有改它们的断言。子代理读代码时发现启动时没有连账号服务器（design.md D5 写了），补了实现。
- 改了断言的只有一处：`properties.rs` 单元测试里键的个数 33 → 35，规格这次明确加了两项。
- 手拼握手的两个现有测试文件跟着带公钥、加密，坏帧在加密之前拼好，所以测的仍然是帧的内容。
- 没有会话密钥的连接（以后加新传输时忘了给）直接拒绝，不当成零。
- 账号服务器给的名字先过一遍合法性检查才用；档案超过 16 条属性等由编码报错。
- 中途借了另一个 worktree 的 target 编译，cargo 拿错了对方的 `net`（`lessons-summary.md` 早有这条，没照做）。之后回到一个目录、清掉四个 crate 的产物，全部重跑；下面的结果是重跑的。

## 变异检查

变异文件用 Edit 改好，脚本换上去、打印差异、跑 `scenario_protocol_login_auth`、再换回来。

| 去掉的 | 失败的测试 |
|---|---|
| 登记字符串里的会话密钥（`auth.rs`） | `relayed_login` |
| 挑战比对（`server.rs`） | `wrong_challenge` |
| 账号服务器连不上时拒绝（改成按离线身份放行） | `account_server_down` |

每次都只有这一个失败，其余 9 个照过；三次换回来以后 `git status` 干净。
