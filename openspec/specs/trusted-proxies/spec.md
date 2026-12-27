# trusted-proxies Specification

## Purpose

规定专用服务器放在反向代理或 CDN 后面时怎么认玩家的真实地址：只信写在 `rmc-trusted-proxies` 里的上游，从它们的请求头里取，别处来的请求头一律不认，免得有人伪造地址躲开封禁。

## Requirements

### Requirement: 信任的代理

`server.properties` 的 `rmc-trusted-proxies` SHALL 是逗号隔开的 IP 或 IP 段，默认是空的。WebSocket 连接直接来自其中一个时，客户端的 IP SHALL 从 `rmc-real-ip-header`（默认 `X-Forwarded-For`）写的请求头里取；来自别处的 SHALL 不看请求头。封禁 IP、日志里的 IP 都 SHALL 用这样得到的 IP。有一段写错时整项 SHALL 当作空的，写一条警告。

#### Scenario: 封禁的是客户端

- **WHEN** `rmc-trusted-proxies=127.0.0.1`，`203.0.113.7` 被封禁，两条连接从 127.0.0.1 来，请求头分别写着 `203.0.113.7` 和 `203.0.113.8`
- **THEN** 前一个进不来，原因是 IP 被封禁；后一个进得来

#### Scenario: 没有信任谁

- **WHEN** 没有写 `rmc-trusted-proxies`，`203.0.113.7` 被封禁，连接从 127.0.0.1 来，请求头写着 `203.0.113.7`
- **THEN** 进得来，服务器看到的 IP 是 127.0.0.1

#### Scenario: 写错

- **WHEN** `rmc-trusted-proxies=10.0.0.0/8,abc`
- **THEN** 服务器照常起来，一个代理都不信任，日志里有一条警告，含 `rmc-trusted-proxies`
