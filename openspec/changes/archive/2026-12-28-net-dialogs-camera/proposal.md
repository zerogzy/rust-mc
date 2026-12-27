## Why

连着服务器时，命令打开的对话框不出来，旁观附身看到的还是自己的眼睛，定位栏是空的：这三样客户端直接读本机的 `Game`，联机时那一份是空的。服务端单独一条线程以后，单人也会这样。

## What Changes

- 对话框：服务端在配置阶段把 `dialog` 注册表和它的标签发给客户端，命令打开、关掉对话框用原版的 `show_dialog`、`clear_dialog`。
- 旁观附身：服务端用 `set_camera` 说从哪个实体看，客户端从那个实体的眼睛画。
- 定位栏：服务端按原版的规则发 `waypoint`（近的给方块、远一点给区块、很远只给方向），客户端照收到的画。别的玩家也在定位栏上，原来只有生物。
- 协议版本 26。

## Capabilities

### New Capabilities

- `net-view`：对话框、旁观附身、定位栏怎么告诉客户端。

### Modified Capabilities

无。

## Impact

- 新文件 `server/src/sync/{dialog,camera,waypoint}.rs`、`client/src/replica/{dialog,waypoint}.rs`、`game/src/waypoint.rs`；改 `sim/src/commands/{dialog,display,spectating}.rs`、`game/src/{walk,tick}.rs`、`protocol/src/{registry,server}.rs`、`client/src/{camera,dialogs,main}.rs`、`client/src/gui/bars.rs`。
- 不做：展示实体、后处理效果、闪电的天光（在 `net-display`）；对话框里发给服务器的自定义动作（服务器还没有收它的地方）。
