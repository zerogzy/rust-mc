# 管画面的五条命令

## Why

用户 2026-12-26 要求三天内把原版指令全部移植完。`bossbar`、`stopwatch`、`waypoint`、`dialog`、`posteffect` 现在只解析得过，执行到就报错；引擎也没有血条、定位栏、对话框和数据包写的后处理效果。

## What Changes

- `/bossbar` 照 26.3 `BossBarCommands`：`add`、`remove`、`list`、`set`、`get`；屏幕上方画血条；`execute store … bossbar` 接上。
- `/stopwatch` 照 `StopwatchCommand`：`create`、`query`、`restart`、`remove`；`execute if|unless stopwatch` 接上。
- `/waypoint` 照 `WaypointCommand`：`list`、`modify`；快捷栏上面画定位栏。
- `/dialog` 照 `DialogCommand`：`show`、`clear`；五种对话框的界面、输入和动作，读原版和数据包的 `dialog/`。
- `/posteffect` 照 `PostEffectCommand`：`add`、`clear`、`list`、`remove`；读 `post_effect/*.json` 画原版的几种效果。

## Capabilities

### New Capabilities
- `commands-display`：上面五条命令，和它们的状态怎么存、画面怎么画。

### Modified Capabilities

无。

## Impact

- `sim`：`commands/{bossbar,stopwatch,waypoint,dialog}.rs` 和 `commands/cmd/` 下同名的命令文件；`Commands` 的存档加几项；数据包多读 `dialog/`。
- `game`：宿主接口加"给玩家看对话框""玩家的后处理效果"。
- `gfx`：后处理里加一条照 JSON 跑的计算通道和原版的七种着色器。
- `client`：血条、定位栏、对话框界面，视图 `commands:display`、`commands:dialog`、`commands:posteffect`。
- 联机：状态都在权威一侧的 `Commands` 里，复制归联机的变更。
