## ADDED Requirements

### Requirement: 和别人一起玩

两个客户端在同一个服务器上时，每个人 SHALL 看得到对方站在哪里、对方挖掉和放上的方块、共同开着的容器里的东西；准星 SHALL 指得着够得到的别的玩家，打中了对方 MUST 掉血。旁观的、死了的玩家 MUST NOT 被指到。

#### Scenario: 一起玩一遍
- **WHEN** 跑 `net_acceptance quic` 和 `net_acceptance ws`
- **THEN** 每一项都是「过」，没有「还没做到」，退出码是 0

#### Scenario: 指着别的玩家
- **WHEN** 别的玩家站在 3 格以内、比后面的方块近，准星对着他
- **THEN** 指着的是他，左键打的是他，不挖后面的方块；他换成旁观模式以后，指着的是后面的方块
