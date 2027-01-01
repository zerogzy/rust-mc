# mod-entity-ai 增量

## ADDED Requirements

### Requirement: 打死一只时问打的那一方

实体类 SHALL 能登记 `killed_entity`，照 26.3 `Entity.killedEntity`：它打死别的生物时、掉东西之前调，返回假时死的那只不掉东西。回调里 SHALL 能把死的那只变成别的生物，并选要不要带上装备。

#### Scenario: 打死就变

- **WHEN** 测试模组的生物打死一只，回调把死的变成另一种、不带装备，返回假；另一次返回真、什么都不做
- **THEN** 前一次原地是满血的另一种，手上是空的，没有掉东西，死的那只没了；后一次照常死、照常掉
