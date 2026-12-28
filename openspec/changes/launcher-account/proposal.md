# 账号由启动器给

## Why

游戏的标题画面右上角有登录按钮，点开能填邮箱和密码。原版没有：登录、选角色、刷新令牌都是启动器的事，游戏只从命令行拿结果。用户 2026-12-29 定："还要加个功能，登录问题，你不能在游戏界面右上角加登录按钮，要按照原版的来，账号由启动器管理"。

## What Changes

- 客户端从命令行拿账号：`--username`、`--uuid`、`--accessToken` 照原版 26.3，另加 `--yggdrasilRoot` 写账号服务器的接口根地址。
- 去掉标题画面的账号按钮、账号页（登录、选角色、退出）。
- **BREAKING**：客户端不再读写 `run/account.json`，不刷新也不吊销令牌。已经在用的文件不动、不删。
- 没给账号参数时是离线身份 `Player`，和现在没登录时一样。
- 皮肤、进服务器时登记、对局域网开放时验证来客照旧，用的是传进来的账号。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `account-auth`：删掉「客户端登录」「账号页」，加上「启动器传来的账号」「用传来的账号联机」「游戏里没有登录」，「单人游戏的身份」改成看传来的账号。
- `game-directory`：删掉「启动器交账号」（写 `account.json` 的那种交法），游戏目录里不再有账号文件。

## Impact

- 代码：`crates/account`（`login.rs` 换成 `user.rs`）、`crates/client`（命令行、菜单、开世界、联机、账号试玩视图）、`crates/server/src/bin/net_acceptance.rs`。
- 启动器 PCL RUST 要改成传参数，约定贴在留言板上。v0.1.1 和更早的客户端会把不认得的参数打印出来，令牌会进日志，所以启动器只能对更新的版本传。
