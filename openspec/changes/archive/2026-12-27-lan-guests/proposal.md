# 局域网来客进房主的世界（lan-guests）

## Why

单人世界「对局域网开放」以后，朋友连得上、走得完登录，但没有进 `Game`：看不到世界，动作不办，命令一律回「未知的命令」。专用服务器已经能进人，单人这边差的是把来客放进房主的 `Game`、按人发区块、收移动。

## What Changes

- 来客进来时照专用服务器的 `session::join` 进 `Game`：读他自己的玩家文件，新来的在世界出生点；发 `login`。离开时存他的文件。
- 单人的一刻里收来客的移动、办动作和命令，把他的枪、飞行物的表现也发出去；区块、方块实体按来客自己的视野发，房主的内存连接只收自己周围的。
- 区块在每个人周围加载。
- 开放着的时候房主开菜单不停世界（照 `Minecraft.isPaused`：`!singleplayerServer.isPublished()`）；房主等地形、等重生时，来客那边照走。
- 来客的命令权限照「来客的命令权限」：开着 2 级，关着 0 级，改了当场生效；「强制用默认模式」对没有 2 级权限的来客生效。
- `kick` 踢得到来客，踢不掉房主。
- 总验收加 `lan` 一轮：房主开单人世界、开放，另一个客户端连进来，走完两个人的项目。

不做：来客换到别的维度（本项目只有主世界）；服务端线程（`server-thread`）。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `open-to-lan`：加「来客进房主的世界」「开放时世界不停」「来客的命令和模式」。
- `net-acceptance`：加「局域网一轮」。

## Impact

`server`（`lan.rs`、`level_server.rs`，新文件 `guests.rs`）、`game`（`step.rs`、`world_options.rs`）、`client`（`camera.rs`、`replica/mod.rs`、`main.rs`、`uiwire.rs`）、`server/src/bin/net_acceptance.rs`。没有新依赖，协议不变。没有来客时单人的一刻和现在一样。
