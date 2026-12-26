# dedicated-server

## MODIFIED Requirements

### Requirement: 状态

服务器 SHALL 回答状态查询，内容来自配置和在线玩家。启动目录里有 `server-icon.png` 时 SHALL 把它带在状态里，要正好 64×64；不能用的 SHALL 在日志里警告，不影响启动。照原版 `MinecraftServer.loadStatusIcon`。

#### Scenario: 查到说明和人数

- **WHEN** `motd=测试服`、`max-players=5`，Alice 在线，另一个客户端查状态
- **THEN** 得到说明"测试服"、上限 5、在线 1、样本里有 Alice

#### Scenario: 藏起在线玩家

- **WHEN** `hide-online-players=true`，Alice 在线，查状态
- **THEN** 在线 1，样本是空的

#### Scenario: 关掉状态

- **WHEN** `enable-status=false`，查状态
- **THEN** 查询失败；登录不受影响

#### Scenario: 服务器图标

- **WHEN** 启动目录里有一张 64×64 的 `server-icon.png`，启动后查状态
- **THEN** 状态里的图标和文件的每个字节都一样，日志里没有说到它的警告

#### Scenario: 没有图标

- **WHEN** 启动目录里没有 `server-icon.png`，启动后查状态
- **THEN** 状态里没有图标，日志里没有说到它的警告

#### Scenario: 图标不能用

- **WHEN** `server-icon.png` 不是 PNG、是空的、截断在写宽高的地方，或者是 32×32、128×128、65×64、64×63 的 PNG，启动后查状态
- **THEN** 服务器照常启动，状态里没有图标，日志里有一行说到 `server-icon.png` 的警告

