# commands-admin

## Why

用户 2026-12-26 要求把原版 26.3 的命令做全（`docs/冲刺.md`「续期」）。原版只给专用服务器的管理命令还有 15 条没做，专用服务器的控制台现在只认 `stop`，封禁、白名单、管理员只能停服后手改文件。

## What Changes

- 新命令，语法、权限、语言键、返回值照原版：`ban`、`ban-ip`、`banlist`、`pardon`、`pardon-ip`、`op`、`deop`、`kick`、`whitelist`、`save-all`、`save-off`、`save-on`、`stop`、`setidletimeout`、`transfer`。从 `UNDONE` 删掉。
- 除 `kick` 外都照原版只在专用服务器注册，单人游戏里没有这些命令；单人里 `kick` 报"不能在单人游戏里踢人"（`commands.kick.singleplayer.failed`）。
- 专用服务器的控制台和玩家发的命令都走命令引擎。世界还没接进专用服务器，用得了的只有这 15 条加 `help`、`list`；别的命令回一行"要等世界接进来"。
- 管理命令成功时告诉其他在线的管理员（`chat.type.admin`），照 `broadcast-console-to-ops` 和两条游戏规则。
- 按名字找玩家照原版：`usercache.json` 缓存，找不到时问账号服务器；没有账号服务器时算离线 UUID。
- `op-permission-level`、`enforce-whitelist`、`broadcast-console-to-ops`、`accepts-transfers` 以外的管理类配置开始起作用；`whitelist on/off`、`setidletimeout` 写回 `server.properties`。
- 协议加 `transfer` 一个包。
- 不做：`publish`、`unpublish`（联机丙的 `open-to-lan`）；客户端收到 `transfer` 后换服务器（`multiplayer-screens` 那条线）；命令补全的包。

## Capabilities

### New Capabilities

- `commands-admin`: 专用服务器的管理命令，和它们用到的玩家查找、管理员通知。

### Modified Capabilities

无。`dedicated-server` 的「控制台和关闭」照旧成立。

## Impact

- `crates/sim/src/commands/`：新文件 `server.rs`（`ServerHost`）、`online.rs`（选在线的玩家）、`cmd/admin.rs`；`Host::server`；`Ty::Profiles`；`Source::console`；`exec.rs` 加告诉管理员的反馈；`hooks/command.rs` 的 `Text` 多一种"参数里还有语言键"。
- `crates/server`：新文件 `commands.rs`（接命令引擎）、`name_cache.rs`、`words.rs`（控制台显示的中文）；`dedicated.rs`、`lists.rs`、`players.rs`。
- `crates/protocol`：`ClientboundTransfer`。
- 不设 `commands:*` 试玩视图：这些命令只在专用服务器有，客户端画面上能看到的只有单人里 `kick` 的一行报错，由场景测试守着。
