# 换服务器和信任代理（server-transfer）

## Why

`transfer` 命令把包发出去了，客户端收到没有反应。套了 CDN 的服务器看到的都是 CDN 的 IP，按 IP 封禁会封到 CDN；传输层已经会从请求头里取真实 IP，专用服务器却没有地方填信任谁。

## What Changes

- 客户端收到 `transfer` 就离开这个服务器，连到新的那个；连接页、断开页和平常一样。
- 转过来的客户端在握手时说明自己是转过来的；`accepts-transfers=false`（默认）的服务器不让进，说明原因。
- `server.properties` 加 `rmc-trusted-proxies`、`rmc-real-ip-header`。

不做：配置阶段的 `transfer`、`cookie_request` / `store_cookie`（现在没有东西用到）。

## Capabilities

### New Capabilities

- `server-transfer`：客户端照服务器说的换到另一个服务器，和服务器收不收转来的人。
- `trusted-proxies`：专用服务器放在代理、CDN 后面时怎么认客户端的 IP。

### Modified Capabilities

- `net-acceptance`：四轮里各加一项，真的服务器和客户端走一遍换服务器。

## Impact

`protocol`（`ServerOptions`、登录）、`client`（`multiplayer`、`replica`、`main.rs`）、`server`（`properties.rs`、`dedicated.rs`）。转服的意图放在传输层握手自带的数据里，包格式和协议版本不变。没有新依赖。
