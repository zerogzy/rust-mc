## Why

联机时没有侧边栏、血条，完成进度不弹提示，看不到世界边界，也不会被它挡住：这几样客户端直接读本机的 `Game`，连着别的服务器时那一份是空的。

## What Changes

- 服务端把每个人该看到的记分板（显示着的记分项、它们的分数、队伍）、血条、边界、刚完成的进度发给他，变了才发，用原版的包。
- 客户端收进副本，侧边栏、血条、提示从副本读，单人和联机一样；边界写进影子的 `Level`，画面、碰撞、点方块照旧读那里。

## Capabilities

### New Capabilities

- `net-hud`：记分板、血条、进度提示、世界边界怎么告诉客户端。

### Modified Capabilities

无。

## Impact

- 新文件 `server/src/sync/{scoreboard,border,advancement}.rs`、`client/src/replica/hud.rs`；改 `sim/src/commands/{scoreboard,team}.rs`、`client/src/replica/level.rs`、`client/src/main.rs`。包早就登记了，协议版本不变。
- 不做：定位栏的路径点；进度界面（还没有这个界面），所以只发刚完成的、要弹提示的，不发整棵树。
