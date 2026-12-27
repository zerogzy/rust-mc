## ADDED Requirements

### Requirement: 联机时的刻速

专用服务器 SHALL 照「刻速」一条走：低于 20 时一刻变长，高于 20 或在冲刺时补跑世界，玩家仍是每秒 20 刻；冲刺结束时 `commands.tick.sprint.report` 写进日志，并照 `broadcast-console-to-ops` 和规则 `send_command_feedback` 告诉在线的管理员。服务器 SHALL 把刻速、冻结没有、还要走几刻告诉每个客户端，刚进来的也发；客户端 SHALL 照刻速放慢自己的一刻（不比 50 ms 短），冻结时世界的刻数停住，玩家照常能动。

#### Scenario: 服务器上刻速高于 20
- **WHEN** 专用服务器上执行 `tick rate 100`，走 20 刻
- **THEN** 世界多了 100 刻左右（90～110），玩家的刻数多了 20

#### Scenario: 服务器上冲刺
- **WHEN** 专用服务器冻结以后执行 `tick sprint 200`，等它结束
- **THEN** 世界多了 201 刻，仍是冻结的，日志里有一条 `commands.tick.sprint.report`，在线的管理员也收到，不是管理员的收不到

#### Scenario: 客户端跟着慢下来
- **WHEN** 服务器上执行 `tick rate 10`，联机的客户端过 1 秒
- **THEN** 客户端走了 10 刻左右（9～11）

#### Scenario: 冻结和走几刻
- **WHEN** 服务器冻结以后过一阵，再执行 `tick step 5`
- **THEN** 客户端手里的世界刻数先停住，再正好多 5，和服务器相同；其间玩家能走动

#### Scenario: 冻结以后才进来
- **WHEN** 服务器已经冻结、刻速是 10，这时进来一个人
- **THEN** 他的客户端知道冻结了、刻速是 10，世界刻数和服务器相同
