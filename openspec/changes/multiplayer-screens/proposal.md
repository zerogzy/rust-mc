# multiplayer-screens

## Why

专用服务器、登录、协议都有了，但是游戏里没有入口：标题画面的「多人游戏」是灰的，连不了服务器。

## What Changes

- 标题画面「多人游戏」打开服务器列表：状态查询（说明、人数、延迟、版本、图标）、加入、直接连接、添加、编辑、删除、上下移动、刷新。
- 连接页（状态文字、取消）和断开页（标题、原因、返回）。
- 服务器列表存 `run/servers.json`，照原版另存直接连接过的 16 个隐藏条目。
- 地址不写协议时先试 QUIC、再试 WebSocket；写了协议的只试那一种。

## Capabilities

### New Capabilities

- `multiplayer-screens`: 客户端的多人游戏界面、服务器列表、连接过程。

### Modified Capabilities

- `net-protocol`: 状态查询的回答带服务器图标。
- `dedicated-server`: 读 `server-icon.png`。

## Impact

- `crates/client`：`gui/menu` 加页，新模块 `multiplayer`（列表、状态查询、连接）。
- `crates/server`：专用服务器读图标。
- 不做：对局域网开放和局域网里的服务器。世界选项页正由 world-options 重写，两边一起改会冲突，等它合回后放进变更 `open-to-lan`，和 `publish`、`unpublish` 命令共用一套开关。
- 不做：连上以后显示服务器发来的世界。客户端还没有全部改读副本（联机甲、乙在做），这一步放在收口变更里，见 design.md D5。
