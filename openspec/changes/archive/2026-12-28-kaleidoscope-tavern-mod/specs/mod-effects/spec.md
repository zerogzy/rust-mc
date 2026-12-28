## ADDED Requirements

### Requirement: 效果带属性修饰符

`MobEffectProps::attribute_modifier` SHALL 给效果登记属性修饰符（照 26.3 `MobEffect.addAttributeModifier`）：有这个效果时玩家的属性加上数值乘（等级 + 1），效果没了 SHALL 去掉；换等级时按新等级算。

#### Scenario: 加上和去掉

- **WHEN** 给玩家加一个让方块交互距离加 3 的效果，再等它过去
- **THEN** 有效果时多够 3 格，没了以后和原来一样
