## REMOVED Requirements

### Requirement: 动作的结果只告诉做的人

**Reason**: 场景拿串架举例，串架搬进了森罗烧烤，引擎里没有了。
**Migration**: 见「结果只发给点的人」。

## ADDED Requirements

### Requirement: 结果只发给点的人

动作办完要界面做的事（提示、声音、摆出来的配方影子），服务端 SHALL 只发给做动作的人，客户端 SHALL 照单人时一样显示。

#### Scenario: 原料不够的配方

- **WHEN** 甲、乙都连着服务器，甲身上没有原料，在合成书里点木板的配方
- **THEN** 甲看到和单人时一样的配方影子，乙什么也没收到
