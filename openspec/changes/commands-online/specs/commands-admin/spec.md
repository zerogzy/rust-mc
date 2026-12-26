## MODIFIED Requirements

### Requirement: kick 命令

`kick <玩家> [原因]` SHALL 断开选中的在线玩家，返回踢了几个。选择器的条件照 `commands-core`「命令够得着每个在线的玩家」。

#### Scenario: 带原因

- **WHEN** Alice、Bob 在线，控制台执行 `kick Alice 休息一下`
- **THEN** 她被断开，原因是"休息一下"；Bob 还在线

#### Scenario: 不写原因

- **WHEN** Alice 在线，控制台执行 `kick alice`
- **THEN** 她被断开，原因是 `multiplayer.disconnect.kicked`

#### Scenario: 不在线

- **WHEN** 管理员 Bob 发 `kick Alice`，她不在线
- **THEN** 他收到 `argument.entity.notfound.player`

#### Scenario: 单人游戏

- **WHEN** 单人游戏里以 3 级执行 `kick @s`
- **THEN** 报 `commands.kick.singleplayer.failed`

#### Scenario: 要看位置的条件

- **WHEN** Alice、Bob 在线，相隔 100 格，管理员 Bob 发 `kick @a[distance=1..]`
- **THEN** Alice 被断开，Bob 还在线
