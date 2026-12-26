# 世界选项照原版做全

## Why

用户 2026-12-26 定：指令都照原版，"允许命令"的开关放进「世界选项」。现在暂停菜单的「世界选项」只有昼夜快慢两条滑条，世界建好以后不能再改允不允许命令，默认模式、难度、游戏规则也只能用命令改。

## What Changes

- 「世界选项」照原版 26.3 `WorldOptionsScreen` 的「常规」一段做：默认游戏模式、个人游戏模式、允许命令、难度和锁、游戏规则、限制。改动先攒着，点"应用更改"才生效，"取消"丢掉。
- 「游戏规则」照 `InWorldGameRulesScreen`：按类别列出全部规则，能搜索，点"完成"把改了的交给世界。
- 「限制」照 `RestrictionsScreen`：列出四项聊天权限。
- 世界多一项"难度锁了没有"，随存档；锁了以后界面上不能再改难度。
- 关掉"允许命令"时，玩家回到默认游戏模式（`updateGameModeBasedOnPermission`）。
- 昼夜快慢的两条滑条留在同一页，放在「常规」下面，照旧马上生效。

不做：「多人游戏」一段（局域网、端口、客人的命令权限、强制游戏模式），归联机的会话；极限模式和演示模式的禁用提示，引擎没有这两种世界。

## Capabilities

### New Capabilities
- `world-options`：暂停菜单里的世界选项、游戏规则和限制三个界面，难度锁，以及这些改动怎么在权威一侧生效。

### Modified Capabilities

无。`commands-core` 的「允许作弊」没有变：这一项照旧随存档，执行时现看。

## Impact

- `sim`：`Level` 加 `difficulty_locked`，规则表加类别。
- `game`：新文件 `world_options.rs`，`Action` 加三种。
- `client`：`gui/menu` 加 `world_opts.rs`，`main.rs` 接线，视图 `commands:options`。
