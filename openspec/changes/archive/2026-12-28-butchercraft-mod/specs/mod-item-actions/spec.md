## ADDED Requirements

### Requirement: 用的时候不出声、每刻做点事

物品 SHALL 能登记成用的时候手不动、没有吃的声音和碎屑（照 26.3 `Consumable` 的 `ItemUseAnimation.NONE`、不带声音、`hasConsumeParticles(false)`）。行为 SHALL 能定义 `on_use_tick`（照 26.3 `Item.onUseTick`）：按着用的时候每刻调一次，松手或用完就不再调。

#### Scenario: 搓肥皂

- **WHEN** 按着屠宰工艺的肥皂搓到用完
- **THEN** 每刻冒泡，一直没有吃东西的声音和碎屑
