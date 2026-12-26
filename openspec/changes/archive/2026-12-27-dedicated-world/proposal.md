# 专用服务器接上世界（dedicated-world）

## Why

专用服务器能登录、聊天、管人，但是没有世界：不生成、不存档，大多数命令报"服务器还没有接上世界"。联机的收口（用户 2026-12-26："把联机引擎全部完成"）要一台服务器带着世界跑，让几个客户端进来。

## What Changes

- 打开、保存、关闭世界的代码从 `client` 搬进 `server`，单人和专用服务器用同一份。单人的存档格式和行为不变。
- 专用服务器启动时打开 `level-name` 的世界，没有就照 `server.properties` 新建；每刻推进世界，关服和定时存档。
- 玩家进来时读他的 `players/data/<uuid>.json`，放到他上次的位置，发给他周围的区块；离开时马上存。
- `op` 过的玩家在世界里有命令权限；游戏命令在专用服务器上真的执行。

不在这里：局域网来客进世界（和画面一起在 `remote-world`）；客户端画出远程世界、把移动和挖放发上来（`remote-world`，等联机甲的 `prediction`）；命令选择器认得在场的每个人（另做 `commands-players`）；专用服务器装模组 jar 里的 Java 模组。

## Capabilities

### New Capabilities

（没有）

### Modified Capabilities

- `dedicated-server`：加「带着世界」「玩家在世界里」两条需求。
- `commands-admin`：控制台的命令作用在世界上，不再说"等世界接进来"。
- `net-commands`：专用服务器发的命令树不再去掉要用到世界的命令。

## Impact

- 搬动 `client/src/save.rs`、`save/`、`session.rs` 到 `crates/server/src/world/`；`client` 里引用它们的地方跟着改路径。搬动单独一个提交。
- `server` 库不依赖具体模组：模组的事件总线由 `server` 程序建好传进来（design.md D3）。
