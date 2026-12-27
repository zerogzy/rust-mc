## MODIFIED Requirements

### Requirement: 存档不变
系统 SHALL 照旧读写存档，格式和字段不变。玩家的饰品格归模组以后（能力 `player-extra-slots`），`player` 里原来的 `curios`、`hidden` 两项不再写。

#### Scenario: 旧存档
- **WHEN** 读一份改之前存下的世界，不推进就再存一次
- **THEN** 除了 `player` 里的 `curios`、`hidden`，`world.json` 的每个字段都和原来相同
