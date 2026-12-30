## ADDED Requirements

### Requirement: 附了魔的弓

弓上的力量、冲击、火矢、无限 SHALL 照 26.3 `AbstractArrow`、`ProjectileWeaponItem` 起作用。箭 SHALL 记住射它的弓，射出去以后换了手里的东西不影响。

#### Scenario: 力量

- **WHEN** 用力量 V 的弓拉满，射中没有护甲的牛
- **THEN** 箭自己的基础伤害还是 2，射中时加上力量的 3 再乘速度，等于按 5 算

#### Scenario: 冲击

- **WHEN** 用冲击 II 的弓射中牛
- **THEN** 牛沿箭飞的方向多退一段，速度和 26.3 的公式一样

#### Scenario: 火矢

- **WHEN** 用火矢的弓射中牛
- **THEN** 箭带着火飞，牛着火 5 秒；箭穿过水以后不点火

#### Scenario: 无限

- **WHEN** 生存玩家用无限的弓、身上有 1 支箭，射一次
- **THEN** 箭还是 1 支，射出去的那支捡不起来；身上一支都没有时拉不开弓
