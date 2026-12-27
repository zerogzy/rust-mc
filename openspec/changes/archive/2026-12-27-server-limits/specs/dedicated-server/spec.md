## MODIFIED Requirements

### Requirement: 加入、离开和聊天

玩家进出时服务器 SHALL 告诉其他人；聊天 SHALL 转给所有人。说得太快的照 `server-limits` 的刷屏限制处理。

#### Scenario: 加入的广播

- **WHEN** Alice 在线，Bob 登录
- **THEN** Alice 收到 Bob 的玩家列表项和系统消息 `multiplayer.player.joined`（参数 Bob）

#### Scenario: 离开的广播

- **WHEN** Alice、Bob 在线，Bob 断开
- **THEN** Alice 收到去掉 Bob 的 `player_info_remove` 和系统消息 `multiplayer.player.left`（参数 Bob）

#### Scenario: 聊天

- **WHEN** Alice（QUIC）发聊天"你好"
- **THEN** Alice 和 Bob（WebSocket）都收到系统消息 `chat.type.text`，参数是 Alice 和"你好"

#### Scenario: 坏网络上的聊天不丢不乱

- **WHEN** 服务器关了聊天的刷屏限制（`chat-spam-threshold-seconds=0`），经过 100 毫秒延迟、5% 丢包的中继，Alice 连发 20 句编了号的聊天
- **THEN** Bob 按次序收到全部 20 句
