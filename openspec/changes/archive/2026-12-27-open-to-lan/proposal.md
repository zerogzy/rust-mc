# open-to-lan

## Why

单人世界只有本机一个人能进。原版能在世界选项页里或者用 `publish` 命令对局域网开放，别人在多人游戏列表里就能看见。

## What Changes

- 世界选项页加原版「多人游戏」一节：局域网开关、端口、来客的命令权限、强制来客用默认模式。
- 命令 `publish`、`unpublish`，从"还没做"的名单里去掉。
- 开放时内嵌服务端多一个 QUIC 监听；关闭时断开来客，本地玩家继续玩。
- 开放时在局域网里广播，多人游戏列表的末尾列出收到的世界。

## Capabilities

### New Capabilities

- `open-to-lan`: 单人世界对局域网开放、关闭、广播，以及 `publish`、`unpublish`。

### Modified Capabilities

- `multiplayer-screens`: 列表里多出局域网的世界。

## Impact

- `crates/server`：`Server` 能再挂一个开了端口的监听，广播。
- `crates/game`：来客权限、强制模式的值，开放和关闭的接口；`crates/sim` 的两条命令。
- `crates/client`：世界选项页、多人游戏列表。
- 不做：来客在世界里走动、看见方块。`Game` 还只有一个玩家（联机乙的 multi-player 在做），来客现在走完登录就停在「已连上」页，和连专用服务器一样，由收口变更接上。来客权限和强制模式先存着值，等有了第二个玩家才看得出效果。
