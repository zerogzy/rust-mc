## MODIFIED Requirements

### Requirement: 连接服务器

加入服务器 SHALL 打开连接页，显示进行到哪一步，能取消。地址没写协议时 SHALL 先试 QUIC 再试 WebSocket。失败和断开 SHALL 显示原因。

#### Scenario: 走完登录
- **WHEN** 加入一个开着的服务器
- **THEN** 连接页走到加载地形，随后进到服务器的世界里，服务器的在线名单里有这个玩家

#### Scenario: 只开了 WebSocket
- **WHEN** 地址没写协议，服务器只听 WebSocket
- **THEN** 换到 WebSocket 连上

#### Scenario: 取消
- **WHEN** 连接过程中按取消
- **THEN** 回到列表页，服务器那边没有留下这个玩家

#### Scenario: 被拒绝
- **WHEN** 服务器开着白名单，玩家不在名单里
- **THEN** 断开页显示服务器给的原因

#### Scenario: 服务器关闭
- **WHEN** 连上以后服务器关闭
- **THEN** 断开页显示服务器关闭的原因

#### Scenario: 证书变了
- **WHEN** 连过的服务器换了证书再连
- **THEN** 不连，断开页写出新旧两个指纹；按「忘掉旧指纹」以后再连能连上

