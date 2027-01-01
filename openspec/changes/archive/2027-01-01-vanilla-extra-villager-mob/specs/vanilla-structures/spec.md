## MODIFIED Requirements

### Requirement: 结构里的生物

模板里带的实体，种类引擎有的 SHALL 在它所在的列第一次生成时生成一只，位置、朝向照模板转好的，不会因为玩家走远而消失；引擎没有的种类 SHALL 跳过并按种类计数。记在 `generated` 里的列再读时 SHALL NOT 再生成。

模板里写着的数据（年龄、村民的种类和职业这些）SHALL 照 `StructureTemplate.placeEntities` 载入，拼图的片带的再按原因 `STRUCTURE` 做一遍 `finalizeSpawn`，`/place template` 的不做。`/place` 的几个命令和世界生成 SHALL 一样。

#### Scenario: 放一次

- **WHEN** 测试数据包的一个模板里有一只猫和一个村民，第一次生成它所在的列，存盘再开
- **THEN** 第一次生成时这只猫和这个村民各排进待放的队列一次，再开以后不再排；客户端取走以后那里有一只猫；没装 `vanilla_extra` 时没有村民，计数里 `minecraft:villager` 不少于 1（视图 `structure:test` 里查）

#### Scenario: 照模板里写的

- **WHEN** 装着 `vanilla_extra`，放官方平原村庄的 `unemployed`、`nitwit`、`baby` 三个村民模板，不转、转 90°、沿两个方向翻
- **THEN** 分别是没有职业的大人、傻子、小村民（年龄同模板），都穿平原的衣服，朝向是模板里的跟着转、翻以后的，离开很远也不消失

#### Scenario: 模板里的僵尸村民、羊、猫

- **WHEN** 载入官方沙漠僵尸村庄的 `nitwit`、村庄的 `sheep_1`、`cat_black`
- **THEN** 僵尸村民穿沙漠的衣服、是傻子；羊在拼图的片里重新挑颜色，`/place template` 的照模板里写的；猫身上没有引擎不认的键（`HandItems`、`variant` 这些查不到）

#### Scenario: 生成出来的村庄里有村民

- **WHEN** 找到一个平原村庄，把它各列排着的生物放进世界
- **THEN** 有村民，都穿平原的衣服，没有一个有工作职业（床和工作站要它们自己去认），没有一只算进引擎没有的
