# net-commands：命令、聊天和补全走包

## Why

`embedded-server` 立好了服务端对象和副本，但聊天栏还直接调 `Game::command`，补全直接问本地的命令引擎。联机时客户端手里没有 `Game`，这两处都用不了。专用服务器已经收 `ServerboundChatCommand`，但不发命令树，也不回答补全。

这是 `第六波范围.md`「联机甲」第 2 步里命令那一批，规划会话分给账号站做。

## What Changes

- 聊天栏发出去的一行变成 `ServerboundChatCommand` 或 `ServerboundChat`，服务端执行；反馈、`say`、`tellraw` 走 `ClientboundSystemChat`，标题走 `ClientboundSetTitleText` 等，客户端收到才显示。
- 服务端照原版把玩家能用的命令发成 `ClientboundCommands`，权限变了重发。客户端照这棵树补全；只有服务端知道的候选用 `ServerboundCommandSuggestion` 去问。
- 单人和专用服务器用同一份读包、写包的代码（`crates/server/src/chat.rs`）。
- `Component` 能带颜色，协议版本加一。
- 单人也发玩家列表，补全里的玩家名从它来。

玩家看得到的变化有两处，都是改成原版的样子：单人聊天显示 `<玩家名> 内容`，原来写死成 `<你>`；发给专用服务器的命令里有不允许的字符会被断开。

## Capabilities

### New Capabilities

- `net-commands`：命令、聊天、反馈、标题、命令树和补全怎么走包。

## Impact

- `crates/protocol`：`Component` 加一种；协议版本 4。
- `crates/sim`：新文件 `commands/share.rs`，命令树变成能发出去的样子，再从它补全。
- `crates/game`：`command.rs` 分出不翻译的一步。
- `crates/server`：新文件 `chat.rs`、`sync/commands.rs`；`dedicated.rs`、`dedicated/commands.rs` 改用它。
- `crates/client`：新文件 `replica/{chat,commands}.rs`、`component.rs`；`commands.rs`、`chat_commands.rs`、`camera.rs`、`gui/chat.rs`、`main.rs` 改接线。
- 存档不变，没有新依赖。
