## ADDED Requirements

### Requirement: 格子自己看放不放得进

模组菜单的格子 SHALL 能照放进来的东西和容器里现有的东西定放不放得进（`Slot.mayPlace`）；鼠标放和 Shift 搬 SHALL 都照它。

#### Scenario: 分两类的架子

- **WHEN** 打开高级厨具架，拿石头点第一格；再拿打火石点第一格和第六格
- **THEN** 石头哪也放不进，打火石放不进第一格，放得进第六格
