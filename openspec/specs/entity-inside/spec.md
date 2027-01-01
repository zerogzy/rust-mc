# entity-inside Specification

## Purpose

模组按方块标签去掉实体碰撞，或按一个方块登记，在玩家和生物待在这些方块里时收到回调（照原版 `BlockBehaviour.entityInside`）；没有模组登记时方块照原版挡住身子。

## Requirements

### Requirement: 按标签去掉实体碰撞

模组用 `no_collision_blocks` 登记一个方块标签后，标签里的方块 SHALL 不挡玩家、生物、掉落物和弹丸，寻路 SHALL 当作空的；方块的形状表 SHALL 不变。没有模组登记时，树叶 SHALL 照 26.3 是整格的碰撞箱。

#### Scenario: 没有模组时树叶站得住人

- **WHEN** 不装模组，玩家从 (0.5, 70, 0.5) 落向 y = 66 的一片橡树树叶，走 60 刻
- **THEN** 玩家停在 y = 67，站在地上

#### Scenario: 没有模组时生物绕不进树叶

- **WHEN** 不装模组，查橡树树叶的实体碰撞箱
- **THEN** 是一个整格的箱子

#### Scenario: 标签不存在

- **WHEN** 模组登记 `minecraft:no_such_tag`
- **THEN** 建注册表报错，报错里有模组 id 和标签名

### Requirement: 实体在方块里的回调

登记过的方块，玩家（飞着的也算，旁观的不算）和生物每刻移动以后，SHALL 对身子碰着的每一格各调一次回调，参数里 SHALL 有方块状态、是不是这一刻的第一格、和这个实体。

#### Scenario: 每一格一次

- **WHEN** 玩家站在两格高的登记过的方块里走 1 刻
- **THEN** 回调调了 2 次，只有第一次的 `first` 是真
