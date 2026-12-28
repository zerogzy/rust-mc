## ADDED Requirements

### Requirement: 身子在方块里

模组 SHALL 能按标签登记身子碰着时每刻做什么而不去掉方块的碰撞（`BlockBehaviour.entityInside`），方块 SHALL 能让身子在里面时走得慢（`makeStuckInBlock`）。

#### Scenario: 花椒叶

- **WHEN** 玩家站在花椒叶里 45 刻
- **THEN** 玩家受过伤
