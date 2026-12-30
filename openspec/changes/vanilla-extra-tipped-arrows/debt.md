# 没做的

- 世界数据包里的合成配方（不管哪一类）引擎还不读，只读官方 jar 和模组 jar 的。
- 配方书、JEI 里药箭那条列的是没有药水的瓶子和箭；原版会轮流显示各种药水（`SlotDisplay.WithAnyPotion`）。
- 骷髅副手拿着药箭时，原版射那支（`Monster.getProjectile`）；这里总射普通的箭。要用命令才摆得出来。
- 发射器射的箭起过名字时，原版死亡消息里写那个名字；这里写"箭"。
- 被药箭的瞬间伤害收尾的玩家，原版死亡消息是 `death.attack.magic.player`，带射箭的人；引擎的 `Player::die` 对所有伤害种类都没有 `.player` 这一种。
- `pvp` 关着时原版的箭穿过玩家（`AbstractArrow.canHitEntity`），这里弹开，早就这样。
- `custom_color` 的最高 8 位写成半透明时，原版的粒子跟着半透明；这里只分看得见、看不见。
