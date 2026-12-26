## ADDED Requirements

### Requirement: 经验奖励

进度的 `rewards.experience` SHALL 在完成时照 `AdvancementRewards.grant` 给玩家这么多点经验。

#### Scenario: 给经验

- **WHEN** 进度 `t:a` 的奖励是 `{"experience":20}`，执行 `advancement grant @s only t:a`，再执行一次
- **THEN** 玩家多了 20 点经验（2 级），第二次不再给
