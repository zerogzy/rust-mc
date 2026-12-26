## ADDED Requirements

### Requirement: 经验的准则

准则 `xp`、`level` SHALL 照 `ServerPlayer.doTick` 跟着玩家的经验总数和等级变。

#### Scenario: 跟着变

- **WHEN** 建 `xp` 的 `x`、`level` 的 `l`，执行 `experience add @s 17`，过一刻
- **THEN** 玩家的 `x` 是 17，`l` 是 2
