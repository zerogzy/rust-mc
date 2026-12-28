## ADDED Requirements

### Requirement: 模组方块的站位和踩踏

模组方块 SHALL 能重写放在这里站不站得住（`canSurvive`），站不住 SHALL 放不下；SHALL 能在玩家踩着它的每一刻收到通知（`stepOn`），通知里能让玩家受自己登记的伤害类型的伤。没有重写的 SHALL 照它继承的原版类。

#### Scenario: 站不住放不下

- **WHEN** 模组方块说脚下只能是耕地，放在石头上，再放在耕地上
- **THEN** 石头上放不下，耕地上放下了

#### Scenario: 踩着受伤

- **WHEN** 模组方块在 `stepOn` 里让踩着的人受 1 点伤，玩家站上去
- **THEN** 玩家少了 1 点血
