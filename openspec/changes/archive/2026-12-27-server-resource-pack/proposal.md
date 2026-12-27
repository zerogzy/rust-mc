# 服务器推资源包

## Why

公开的服务器常要玩家装自己的资源包（联机剩下的 第 30 条）。`resource-pack` 这几个键原来不认，客户端也没有接受、拒绝的地方。

## What Changes

- 服务端：认 `resource-pack`、`resource-pack-id`、`resource-pack-sha1`（旧键 `resource-pack-hash`）、`resource-pack-prompt`、`require-resource-pack`。配置阶段多一步：推包，等客户端给出最后的回答才让进。
- 客户端：确认页；后台下载，核对 SHA-1，存在 `run/downloads/`，留最近 20 个；换上以后才进世界，叠在玩家自己选的上面，离开服务器就去掉。服务器列表里每个服务器能设启用、停用、询问。
- 下载的请求头照原版：玩家名、UUID、游戏版本、包格式（用户 2026-12-27 定，玩家名和 UUID 也发）。
- 协议版本加一（配置阶段两个新包）。

和原版不同的：

- 只在配置阶段推，一个服务器一个包。游戏中途推、撤（原版只有插件和开发用的 `/serverpack` 用）没做。
- 下载的进度写在连接页上，不弹右上角的提示。
- 服务器的包让贴图烘焙不成时，只去掉它；原版把玩家自己选的也全去掉。

## Capabilities

### Modified Capabilities

- `dedicated-server`：加「要玩家装资源包」。
- `multiplayer-screens`：加「服务器的资源包」。

## Impact

`crates/protocol`、`crates/server`、`crates/client`、`crates/sim/src/text.rs`。`client` 直接依赖 `ureq`、`sha1`，两样工作区里都已经有。
