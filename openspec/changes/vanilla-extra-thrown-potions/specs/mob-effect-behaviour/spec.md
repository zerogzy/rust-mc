## ADDED Requirements

### Requirement: 死的时候起作用的效果

装上 `vanilla_extra` 时，带着这些效果的生物或玩家被杀 SHALL 照 26.3 各自的 `onMobRemoved`：编织在周围一格内放 2 到 3 个蜘蛛网（要能替换、下面托得住；不是玩家的要规则 `mob_griefing` 开着），渗浆冒两只大小 2 的史莱姆（周围 2 格的史莱姆已经到 `max_entity_cramming` 时少冒），蓄风炸一次风爆。不是被杀、只是消失的 SHALL NOT 起作用。

#### Scenario: 编织

- **WHEN** 有编织的牛在平地上被打死
- **THEN** 周围一格内多出 2 到 3 个蜘蛛网

#### Scenario: 规则关着不放网

- **WHEN** `mob_griefing` 关着，有编织的牛被打死
- **THEN** 没有蜘蛛网

#### Scenario: 渗浆

- **WHEN** 有渗浆的牛被打死
- **THEN** 多出两只大小 2 的史莱姆

#### Scenario: 消失的不算

- **WHEN** 有渗浆的牛被 `/tp` 送走，另一头因为离玩家太远消失
- **THEN** 都没有史莱姆

### Requirement: 编织在网里走得快

有编织的生物和玩家在蜘蛛网里，速度 SHALL 乘 0.5、0.25、0.5（横、竖、横），没有的照旧乘 0.25、0.05、0.25。

#### Scenario: 走过蜘蛛网

- **WHEN** 有编织和没有编织的玩家各在蜘蛛网里往前走 20 刻
- **THEN** 有编织的走得更远，每刻的速度是另一个的两倍
