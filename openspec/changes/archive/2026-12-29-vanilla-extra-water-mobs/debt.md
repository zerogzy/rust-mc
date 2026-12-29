# 没做的

- 鱼桶（`cod_bucket` 等四种）：没有物品，右键鱼不会装进桶，发射器也倒不出来。字段 `FromBucket` 已经存，桶来的不消失。
- 水里寻路不走斜角，卡住了只按时间重找，不照 `WaterBoundPathNavigation` 的算法。
- 花色奇怪的热带鱼：原版一群到顶不看个数（`isMaxGroupSizeReached`），这里照普通的 8 条。
- 鱿鱼死的时候照别的生物那样侧倒，原版的 `setupRotations` 不倒。
- 飘浮效果对岸上的鱿鱼：引擎没有这种效果。
- 经验：引擎的生物都不掉。
