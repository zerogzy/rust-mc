## ADDED Requirements

### Requirement: 立着和贴墙的方块物品

模组 SHALL 能让一件物品对应两种方块（26.3 `StandingAndWallBlockItem`、`HangingSignItem`）：点墙面放贴墙的那种，别的地方放立着的或吊着的。

#### Scenario: 贴墙

- **WHEN** 拿模组的告示牌点方块的侧面，再点顶面
- **THEN** 分别放下贴墙的和立着的

### Requirement: 物品的攻击伤害和攻击速度

模组物品 SHALL 能带攻击伤害和攻击速度的加值（26.3 `ItemAttributeModifiers` 主手的两条），拿在主手里 SHALL 起作用，打中一下 SHALL 磨损 1。

#### Scenario: 拿刀打

- **WHEN** 拿着加 2.5 点攻击伤害的物品打一头牛
- **THEN** 牛掉的血是空手的 1 点加上 2.5 点，物品磨损 1
