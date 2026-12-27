## MODIFIED Requirements

### Requirement: 关于生物的规则起作用

下面的规则 SHALL 照原版 26.3 起作用：`spawn_mobs` 是 `false` 时不自然生成生物；`spawn_monsters` 是 `false` 时不自然生成怪物分类的生物；`mob_drops` 是 `false` 时生物死了不掉东西；`mob_griefing` 是 `false` 时生物不改方块（羊不吃掉草；模组的动物也照这条，农夫琐事2 的见 `farmers-dislikes`），并且生物引起的爆炸不炸掉方块。

#### Scenario: 不生成生物
- **WHEN** `spawn_mobs` 是 `false`，玩家走进一片新的区块并过 800 刻
- **THEN** 没有自然生成的生物；规则是默认值时有

#### Scenario: 不生成怪物
- **WHEN** `spawn_monsters` 是 `false`，装着一个怪物分类的模组生物，它的生成条件都满足，过 800 刻
- **THEN** 没有生成这种生物，动物照常生成

#### Scenario: 生物不掉东西
- **WHEN** `mob_drops` 是 `false`，杀死一头牛
- **THEN** 地上没有掉落物；规则是默认值时有

#### Scenario: 羊不吃掉草
- **WHEN** `mob_griefing` 是 `false`，一只羊在草方块上待 6000 刻
- **THEN** 脚下周围的草方块没有变成泥土；规则是默认值时有变成泥土的

#### Scenario: 生物的爆炸不炸方块
- **WHEN** `mob_griefing` 是 `false`，一次来源是生物的爆炸在石头中间炸开
- **THEN** 没有方块被炸掉

