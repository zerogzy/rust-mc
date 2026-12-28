## ADDED Requirements

### Requirement: 只能看的格子

模组菜单的格子 SHALL 能设成只能看：放不进去，点了、Shift 点了 SHALL 都拿不走（`mayPlace`、`mayPickup`）。

#### Scenario: 点只能看的格子

- **WHEN** 只能看的格子里有东西，左键点它，再 Shift 点它
- **THEN** 东西还在那一格，鼠标上和背包里都没有多出来
