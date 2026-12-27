# 进服务器的世界（remote-world）

## Why

客户端连上服务器以后停在「已连上」页，看不到服务器的世界。联机的收口（用户 2026-12-27 04:02：四个小时内完成）要两个客户端在同一台专用服务器的世界里。

## What Changes

- 登录完就进服务器的世界：区块、时间、天气、聊天、命令都用服务器发来的，这边不生成地形、不存档，也不画远景。
- 自己走路，每刻把位置和朝向报给服务器；服务器照收，把人挪走了（进来、传送、重生）就告诉客户端。
- 服务器关了、连接断了，回到菜单，断开页上写着原因；暂停菜单的按钮变成「断开连接」，打开菜单时世界不停。
- 「已连上」页只在等区块表的那一下出现，文字换成原版的「加载地形中……」。

不在这里：挖、放、打（`prediction-blocks`），容器（`net-inventory`），血量和重生（`player-state`），看见别人（`player-sync`），走得合不合理的检查和平滑（`prediction-move`，它合回时换掉这里最简单的上报）。它们从 `Interact::outbox` 取动作，往影子 `Game` 里写收到的状态。

## Capabilities

### New Capabilities

- `remote-world`：在客户端里进、待在、离开服务器的世界。

### Modified Capabilities

- `multiplayer-screens`：登录完进世界，不再停在「已连上」页。

## Impact

`world`（只收不生成的 `ChunkStore`）、`game`（`shadow_tick`、`Walk`、`Interact::outbox`）、`server`（`sync/position.rs`）、`client`（`replica/position.rs`、`Controller`、进出世界）。单人的走法不变。
