# 自己对照一遍

照冲刺的做法不派审查子代理。

## 和原版 26.3 逐个分支对

| 原版 | 这里 |
|---|---|
| `Main`：`--username` 没给是 `Player` 加随机数 | `Player`，见 design.md D1 |
| `Main`：`--uuid` 没给或写坏（警告），用名字算离线 UUID；带不带横线都认 | 一样 |
| `Main`：`--accessToken` 必须有 | 没有就是离线，见 D1 |
| `Main`：`--xuid`、`--clientId` 的值可有可无 | 一样，收下不管 |
| `Main`：`allowsUnrecognizedOptions` | 不认得的打印一行接着启动，和以前一样；账号参数先挑走，打印不到 |
| `Minecraft`：`profileFuture` 启动时查一次，不重试 | `User::online` 一样 |
| `getGameProfile`：等查完，查不到用传来的 UUID 和名字 | 一样；查到时名字也用传来的，见 D1 |
| `authenticateServer`：服务不可用、凭据无效 | 一样 |
| `authenticateServer`：没有权限、封禁、改名 | 微软账号才有，账号服务器一律回凭据无效 |
| `ServerLoginPacketListenerImpl.handleHello`：名字有 ASCII 以外的字就拒绝，单人也是 | 有意不同，用户同意：许中文等各种文字，见 D5 |
| `EntitySelectorParser.parseNameOrUUID`、`name=`：不加引号只认 ASCII | 有意不同：不加引号也认，见 D5 |
| 局域网开放后 `usesAuthentication` | 房主有账号才验证；原版离线的房主也要求验证，这是 open-to-lan 定的，没有变 |

## 场景和测试

`account` 的在 `crates/account/tests/scenario/launcher_account.rs`，`launch` 是 `crates/client/src/scenario_launch_account.rs`，`screens` 是 `crates/client/src/gui/menu/scenario_multiplayer_screens.rs`。

| 场景 | 测试 |
|---|---|
| 四个都给、两种写法 | `launch::all_four_arguments_in_both_spellings`；皮肤 `account::profile_at_once_and_skin_later` |
| 什么都不给 | `launch::no_arguments_is_the_offline_player` |
| 离线账号 | `launch::offline_account_keeps_name_and_uuid` |
| UUID 写坏了 | `launch::broken_uuid_falls_back_to_the_name` |
| 启动不了的写法 | `launch::mistakes_stop_the_start_and_name_the_argument` |
| 别的参数照旧 | `launch::other_arguments_are_left_alone` |
| 账号服务器连不上 | `account::unreachable_server_keeps_the_identity` |
| 进服务器 | `screens::launched_account_joins_an_online_server` |
| 令牌失效 | `screens::dead_token_is_turned_away`、`account::dead_token_is_refused_and_not_refreshed` |
| 离线的人 | `screens::offline_player_is_turned_away_from_an_online_server` |
| 对局域网开放 | `scenario_lan_guests::房主有账号时来客也要有`；接线在总验收 `account` 一轮 |
| 标题画面 | `launch::title_screen_is_the_same_with_and_without_an_account`，和截图 |
| 留着旧文件 | 总验收 `account` 一轮 |
| 中文名字、命令里的中文名字 | `protocol_session::chinese_name_joins`、`launch::chinese_name_plays_and_works_in_commands`；带账号的在总验收 `account` 一轮 |
| 名字不合法 | `protocol_session::invalid_name_is_rejected` |
| 默认能建中文名、站长只许英文 | 账号服务器 `site/players.rs` 的 `name_rules`、`default_rule_is_the_games_rule` |
| 登录后进世界、没登录进世界 | `launch::launched_player_enters_as_account`、`offline_player_keeps_identity` |

## 跑过的

- 变异检查，一次一处，都有测试败：账号参数留在剩下的里（7 条以上）、开放时不带验证（1 条）、登记时不带令牌（1 条）。
- 总验收 `account` 一轮头一次跑（`8cf0b81e3`）查出一处错：命令行直接开的世界（`--world`、`--ui-test`）比界面早建好，那时账号还没有，对局域网开放时不验证来客，没账号的人进得来；房主自己的皮肤也不发给来客。单测的验证器是手工传进去的，没测到这段接线。改成账号在 `App` 建好时就有，界面建好再交过去；守着它的是总验收这一项。
- 同一次的标题画面截图里按钮还没淡入，看不出右上角有没有。自动跑的标题画面改成不淡入，和玩家看到的淡入之后一样。
