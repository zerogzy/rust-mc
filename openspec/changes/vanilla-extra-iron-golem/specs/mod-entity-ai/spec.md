# mod-entity-ai 规格增量

## ADDED Requirements

### Requirement: 能打谁由实体类说

实体类 SHALL 能登记能不能打某种对方（照 `LivingEntity.canAttack`）。说不能的，挑目标、挨打还手、正在打的时候 SHALL 都不算它；没登记的照原来。

#### Scenario: 不打玩家的

- **WHEN** 一只登记了不打玩家的生物挨了生存模式玩家的打，旁边同种类、没登记的也挨了一下
- **THEN** 前一只不还手，后一只去打玩家
