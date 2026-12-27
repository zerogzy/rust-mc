## MODIFIED Requirements

### Requirement: 一个玩家一份存档

每个玩家的位置、模式、物品栏、血和饥饿、重生点、末影箱、模组附件 SHALL 写在世界目录的 `players/data/<uuid>.json`，一人一个文件。`world.json` SHALL NOT 有这些内容，只在 `singleplayer_uuid` 记房主是谁。存档 SHALL 写在场的每个人。

#### Scenario: 两个人各存各的

- **WHEN** 甲、乙在一个世界里，物品栏、末影箱、重生点都不同，存档后重新打开，乙再进来
- **THEN** 有两个玩家文件；两个人的位置、物品栏、末影箱、重生点各是自己存档时的样子

#### Scenario: 离开时就写

- **WHEN** 乙离开，世界没有存档
- **THEN** 乙的文件里是他离开时的样子

#### Scenario: 离开马上又进来

- **WHEN** 乙拿到一组石头后离开，立刻再进来
- **THEN** 乙手里还是那组石头

#### Scenario: 没来过的人

- **WHEN** 一个没有文件的人进来，世界的默认模式是生存
- **THEN** 他在世界出生点附近，生存模式，物品栏是空的
