## ADDED Requirements

### Requirement: 发给一部分玩家

照 NeoForge `PacketDistributor.sendToPlayersNear`、`sendToPlayersTrackingChunk`。服务端 SHALL 能把一条消息发给离某处不超过一段距离的玩家，或者手里有某一列区块的玩家，都能除掉正在处理的那个玩家。正在处理一个玩家的事时（事件、消息）发给"正在处理的玩家"的，SHALL 只送到他那里。

#### Scenario: 离得近的

- **WHEN** 两个玩家连着服务器，一个离某处 5 格，一个离 100 格；服务端发给离那里 32 格以内的
- **THEN** 只有近的那个收到

#### Scenario: 除了自己

- **WHEN** 服务端处理其中一个玩家发来的消息时，发给手里有他脚下那一列的玩家，除掉他；两个人站在一起
- **THEN** 只有另一个收到
