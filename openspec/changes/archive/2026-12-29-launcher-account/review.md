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
- 变异检查，中文名字，三处各在一个 crate，都有测试败：规则不挡看不见的字、`name=` 照旧只认 ASCII、账号服务器默认退回 `official`。

## 画面

标题画面：release 客户端（`b28eb7b0a`）离线和有账号各一张，按钮一样，右上角没有东西。

会动的用 `--ui-test accept:` 的 `frames` 连着拍，每段隔 1～5 刻一张，内置光影（预设 上次）。`71704a969` 的本机编译和 CI 的 release 各拍过；release 那次的专用服务器关了抗锯齿，单人那次开着。先照原版写下该是什么样，再逐张看：

| 在哪 | 拍了什么（张数） | 该是什么样 |
|---|---|---|
| 单人，服务端在自己的线程上（52 张） | 第一人称的手 2；背后走 8、疾跑 8、横着走 8、潜行 6；正面走 8、挥手 6；物品栏小人 2；夜里走 4 | 每个部位颜色对得上，细胳膊；披风挂在肩上，走起来往后飘；腿和手摆，头在脖子上；手是皮肤的颜色 |
| 专用服务器，Alice 看小明（50 张） | 近处走 8、转身 8、远处疾跑 8；正面 2、潜行 4、挥手 6；拿剑站着 2、走 8；夜里走 4 | 名牌是「小明」，潜行时跟着降低；皮肤、披风、动作同上，朝着走的方向；看得见手里的剑 |

都对。看出来、不是这次改出来的，已经贴在留言板上：

- 走动时名牌缺笔画。只关 `real_taa.wgsl` 再拍，8 张都完整，是抗锯齿的问题；由修走查发现那边接着改。
- 午夜人身上的影子有噪点，偶尔一只胳膊全黑：内置光影的影子，月亮在正头顶。
- 看别人走路每 3 刻走的距离不匀：`fix/mob-walk-head` 在改。

没查到的：别的玩家身上的盔甲。拍的时候给的原版盔甲引擎里还没有这几样物品，由原版扩展模组那边查。

## 全量测试

- CI 的 release 编译和测试在 `71704a969` 上都过，本机那一半在 `4834d62ad` 上 434 条全过。两个提交之间只差本文件，之后只有 openspec 归档，照用户 2026-12-29 的新规定不重跑，只等要合的那个提交的 release 编译。
- `net_acceptance` 全部走一遍：`b28eb7b0a` 上 201 项，不对的 0 处。之后到 `4834d62ad` 只改了测试视图的连拍命令和本文件，没有重跑。
- 合进 `fix/mob-walk-head`（main `13e68e5d7`）后，`bdbc1773a`：没有冲突，两边都改了 `client` 和 `sim`，依赖 `sim` 的差不多是整个工作区，所以 CI 的 release 编译和测试、本机那一半（434 条全过）在它上面重跑。总验收只重跑 `account` 一轮，不对的 0 处；别的几轮没有重跑。
- 同一个提交的 CI release 又把上面那 102 张连拍拍了一遍（抗锯齿开着），逐张看过，和之前一样。看别人近处走路每 3 刻走的距离匀了（0.63～0.65 格，之前 0.43～0.86）；远处疾跑还不匀（0.56～1.4 格），贴在留言板上。
- 之后只合进 main 的三个文档提交（`73e469dfb`）、改本文件，没有重跑。
