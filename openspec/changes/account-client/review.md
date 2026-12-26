# 自查

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| account-auth / 客户端登录 | 登录并记住、选角色、登录失败、令牌要刷新、令牌被吊销、账号服务器连不上、退出、旧请求回来晚了、文件坏了 | `account` 的 `scenario_account_login::{sign_in_is_remembered, choose_the_second_role, failed_sign_in_says_why_and_writes_nothing, stale_token_is_refreshed, revoked_token_signs_out_but_keeps_the_name, unreachable_server_keeps_the_login, sign_out_clears_everything, late_answer_after_cancel_is_dropped, broken_file_means_signed_out}` |
| account-auth / 账号页 | 用键盘登录、密码不露出来、明文地址 | `client` 的 `scenario_account_screen::{sign_in_with_keyboard, password_stays_hidden, plain_http_address_warns}`，另有 `choose_and_sign_out_with_mouse` |
| account-auth / 单人游戏的身份 | 登录后进世界、没登录进世界 | `scenario_account_screen::{signed_in_player_enters_as_account, offline_player_keeps_identity}`；开世界时的接线由 `account:*` 视图核对 |
| player-skin / 取得皮肤 | 下载并缓存、默认皮肤、旧格式、坏贴图、签名 | `account` 的 `scenario_player_skin::{downloaded_then_read_from_cache, default_skin_matches_vanilla, legacy_skin_is_upgraded, bad_textures_fall_back_to_default, broken_cache_file_is_removed, forbidden_domain_is_never_requested, others_need_a_valid_signature}` |
| player-skin / 画出皮肤 | 细手臂、披风的动作、什么时候不画披风、贴图满了、光影包开着 | `client` 的 `scenario_player_skin::{slim_arms_are_three_wide, cape_hangs_when_standing, cape_leans_when_sprinting, cape_lifts_when_falling, cape_does_not_trail_after_teleport, cape_hidden_by_option_and_spectator, elytra_replaces_cape, full_sheet_replaces_least_recent, changed_skin_is_uploaded_and_used, players_do_not_share_textures, preview_keeps_cape_angles}`；光影包抄的那一份看截图（BSL） |

- 场景测试由两个子代理照规格写，主代理没有改它们的断言。子代理对照规格发现的几处都改了实现：缺 `serverName` 仍算已登录、重开后连不上账号服务器时自己的皮肤出不来、一张贴图坏了没有照原版整套用默认的、签名不同共用一份缓存、换账号时旧令牌可能没吊销、查不到档案时丢掉存着的皮肤、披风前倾在不滑翔时差 1%、贴图满了一次清掉几张、补全里自己的名字没按前缀筛选。
- 改了的老断言只有一处：`setup_anim_drawn_arm_follows` 的对照数据按 64×64 的皮肤写，乘 64/1024 换算到大图上再逐位比（design.md D3 改了贴图大小），由子代理改。
- 看截图发现物品栏小人的披风横着翘起来：小人挪到原点、披风没跟着挪。改了 `preview.rs`，补了 `preview_keeps_cape_angles`。
- 合 main 时 `crates/client/Cargo.toml` 两边都加了 `protocol`，git 不报冲突、cargo 不认；修在合并提交里。
- 令牌：只在 `run/account.json`（不进 git），类型是 `Secret`，打印不出来；密码不写文件。自动测试用临时目录里的，不碰用户的。
- 多处小改用带"正好出现一次"断言的脚本替换写的，每次看了差异或编译、测试确认。

## 变异检查

每次用脚本换掉一处、打印差异、跑守着它的测试程序、再换回来；最后 `git status` 干净。

| 改坏的 | 失败的测试（同一程序里别的都过） |
|---|---|
| 取消以后才回来的登录结果不去吊销令牌（`login.rs`） | `late_answer_after_cancel_is_dropped` |
| 重开时不读存着的公钥、域名白名单（`login.rs`） | `unreachable_server_keeps_the_login`、`broken_file_means_signed_out` |
| 密码框显示原文（`edit.rs`） | `password_stays_hidden` |
| 贴图满了时正在用的也换掉（`skins.rs`） | `full_sheet_replaces_least_recent` |
| 物品栏小人的披风不跟着转（`preview.rs`） | `preview_keeps_cape_angles` |
| 换了玩家，命令引擎还用默认的名字（`game/src/command.rs`） | `signed_in_player_enters_as_account` |
