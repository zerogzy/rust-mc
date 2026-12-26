# multiplayer-screens

## Why

专用服务器、登录、协议都有了，但是游戏里没有入口：标题画面的「多人游戏」是灰的，连不了服务器，也不能把单人世界开放给局域网。

## What Changes

- 标题画面「多人游戏」打开服务器列表：状态查询（说明、人数、延迟、版本、图标）、局域网里找到的服务器、加入、直接连接、添加、编辑、删除、上下移动、刷新。
- 连接页（状态文字、取消）和断开页（标题、原因、返回）。
- 服务器列表存 `run/servers.json`，照原版另存直接连接过的 16 个隐藏条目。
- 世界选项页加「多人游戏」一节：局域网开关、端口、来客能不能用命令、强制游戏模式；开放后在局域网里广播。
- 地址不写协议时先试 QUIC、再试 WebSocket；写了协议的只试那一种。

## Capabilities

### New Capabilities

- `multiplayer-screens`: 客户端的多人游戏界面、服务器列表、连接过程和对局域网开放。

### Modified Capabilities

- `net-protocol`: 状态查询的回答带服务器图标。
- `dedicated-server`: 读 `server-icon.png`。

## Impact

- `crates/client`：`gui/menu` 加页，新模块 `multiplayer`（列表、状态查询、连接、局域网发现）。
- `crates/server`：`level_server.rs` 的服务端能另外打开网络监听；局域网广播。
- 不做：连上以后显示服务器发来的世界。客户端还没有全部改读副本（联机甲、乙在做），这一步放在收口变更里，见 design.md D5。
