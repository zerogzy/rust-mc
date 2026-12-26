## ADDED Requirements

### Requirement: 账号验证

`online-mode=true` 并且 `rmc-account-server` 写了账号服务器的地址时，服务器 SHALL 向它验证每个从网络进来的玩家，用它给的 UUID 和名字查名单。账号服务器出问题时 MUST 拒绝登录，不能退回离线模式。

#### Scenario: 配置项

- **WHEN** 在空目录启动服务器
- **THEN** `server.properties` 里有 `online-mode=true`、`prevent-proxy-connections=false` 和空的 `rmc-account-server`；日志里有一行说没有配账号服务器、按离线模式跑

#### Scenario: 用账号登录

- **WHEN** 服务器配了账号服务器，账号服务器上有角色 Alice，她登录后分别从 QUIC、WebSocket 进来
- **THEN** 进了游戏，UUID 是账号服务器给的，`login` 包的 `online_mode` 是真，别人收到的玩家列表项里有她的 `textures` 属性

#### Scenario: 冒名

- **WHEN** 服务器配了账号服务器，有人不登录账号、用管理员的名字进来
- **THEN** 进不来

#### Scenario: 名单按账号认人

- **WHEN** 白名单里是账号 Alice 的 UUID；另一次把她封禁，再把角色改名成 Alicia 后登录
- **THEN** 前一次能进；后一次仍然被断开，原因是 `multiplayer.disconnect.banned.reason`

#### Scenario: 账号服务器关了

- **WHEN** 账号服务器在服务器启动前就关着，或者启动后才关，然后有人来登录
- **THEN** 服务器照常启动并警告一行，登录的人被断开，原因是 `multiplayer.disconnect.authservers_down`

#### Scenario: 防代理

- **WHEN** `prevent-proxy-connections=true`，账号服务器记下的登记 IP 和服务器看到的不同
- **THEN** 被断开，原因是 `multiplayer.disconnect.unverified_username`；IP 相同时能进
