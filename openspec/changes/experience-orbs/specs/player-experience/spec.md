# Spec Delta

## ADDED Requirements

### Requirement: 玩家死亡掉经验

玩家死的那一刻 SHALL 在他的位置掉经验球，一共 等级 × 7、最多 100 点（`Player.getBaseExperienceReward`），不管是谁打死的、规则 `mob_drops` 开不开。`keep_inventory` 开着或者是旁观时 SHALL 不掉。

#### Scenario: 按等级掉

- **WHEN** 10 级的生存玩家摔死；换成 30 级再来一次
- **THEN** 死的位置的经验球加起来先是 70 点，再是 100 点；重生后等级是 0

#### Scenario: 不掉

- **WHEN** `keep_inventory` 开着，10 级的玩家摔死；换成 0 级、`keep_inventory` 关着
- **THEN** 两次都没有经验球
