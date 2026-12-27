## Why

客户端启动时会装 `run/mods/` 里的模组 jar，专用服务器只装内置的模组。两边的方块表不一样，`net-id-tables` 的比对就不让进：装了 jar 的客户端进不了任何专用服务器。

## What Changes

- 专用服务器启动时装 `<目录>/mods` 里的 jar，走和客户端同一个函数，没有移植版的由兼容桥跑 Java。
- 装载的步骤从客户端的 `hooks.rs` 搬到新 crate `modload`，两端共用。
- `net_acceptance` 加 `mods`、`mods-ws` 两轮：服务器和两个客户端装着同样的 jar，走完全部项目。

不做：把服务器缺的、版本不同的 jar 自动发给客户端；多人各自坐 Java 模组的椅子（桥只记一个坐着的人）。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `dedicated-server`：加「装模组 jar」。
- `net-acceptance`：加「装着模组的两轮」。

## Impact

新 crate `modload`（只依赖工作区里的）；`client/src/hooks.rs`、`server/src/main.rs`、`net_acceptance`。`server` 库不依赖它，只有程序用。单人不变。
